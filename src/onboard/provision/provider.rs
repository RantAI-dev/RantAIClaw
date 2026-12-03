//! Provider provisioner — implements [`TuiProvisioner`] for in-TUI LLM provider + API key + model setup.
//!
//! Mirrors the legacy flow in [`crate::onboard::wizard::setup_provider`]:
//!   1. Choose provider tier
//!   2. Choose specific provider
//!   3. Prompt for API key (validation via probe against /v1/models)
//!   4. Fetch and select model
//!   5. Write config
//!
//! Config writes: `config.api_key`, `config.default_provider`, `config.default_model`, `config.api_url`

use super::traits::{ProvisionEvent, ProvisionIo, ProvisionOutcome, Severity, TuiProvisioner};
use crate::config::Config;
use crate::onboard::provision::io::{recv_selection, recv_text, send};
use crate::onboard::provision::validate::http::probe_get;
use crate::profile::Profile;
use anyhow::{anyhow, Result};
use async_trait::async_trait;

pub const PROVIDER_NAME: &str = "provider";
pub const PROVIDER_DESC: &str = "AI provider, API key, and default model";

#[derive(Debug, Clone)]
pub struct ProviderProvisioner;

impl ProviderProvisioner {
    pub fn new() -> Self {
        Self
    }
}

impl Default for ProviderProvisioner {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl TuiProvisioner for ProviderProvisioner {
    fn name(&self) -> &'static str {
        PROVIDER_NAME
    }

    fn description(&self) -> &'static str {
        PROVIDER_DESC
    }

    async fn run(
        &self,
        config: &mut Config,
        _profile: &Profile,
        io: ProvisionIo,
    ) -> Result<ProvisionOutcome> {
        let ProvisionIo {
            events,
            mut responses,
        } = io;

        send(
            &events,
            ProvisionEvent::Message {
                severity: Severity::Info,
                text: "Let's configure your AI provider.".into(),
            },
        )
        .await?;

        // ── Tier selection ─────────────────────────────────────────
        // One table shared with the CLI wizard. This used to be a
        // hand-copy that drifted eleven providers behind.
        let tiers: Vec<String> = crate::onboard::wizard::PROVIDER_SETUP_TIERS
            .iter()
            .map(|t| t.label.to_string())
            .collect();

        send(
            &events,
            ProvisionEvent::Message {
                severity: Severity::Info,
                text: "Step 1/4 — provider tier".into(),
            },
        )
        .await?;

        send(
            &events,
            ProvisionEvent::Choose {
                id: "tier".into(),
                label: "Select provider category".into(),
                options: tiers.clone(),
                multi: false,
                filterable: false,
            },
        )
        .await?;

        let tier_sel = recv_selection(&mut responses).await?;
        let Some(&tier_idx) = tier_sel.first() else {
            return Ok(ProvisionOutcome::Aborted(
                "no provider tier was selected".to_string(),
            ));
        };

        // ── Provider selection ─────────────────────────────────────
        let providers: Vec<(&str, &str)> = crate::onboard::wizard::PROVIDER_SETUP_TIERS
            .get(tier_idx)
            .map(|t| t.providers.to_vec())
            .unwrap_or_default();

        if providers.is_empty() {
            // Custom provider
            send(
                &events,
                ProvisionEvent::Message {
                    severity: Severity::Info,
                    text: "Custom provider setup".into(),
                },
            )
            .await?;

            send(
                &events,
                ProvisionEvent::Prompt {
                    id: "custom_url".into(),
                    label: "API base URL (e.g. http://localhost:1234)".into(),
                    default: Some("http://localhost:1234".into()),
                    secret: false,
                },
            )
            .await?;

            let base_url = recv_text(&mut responses).await?;
            let base_url = base_url.trim().trim_end_matches('/').to_string();
            if base_url.is_empty() {
                send(
                    &events,
                    ProvisionEvent::Failed {
                        error: "Custom provider requires a base URL.".into(),
                    },
                )
                .await?;
                return Ok(ProvisionOutcome::Aborted(
                    "Custom provider requires a base URL.".into(),
                ));
            }

            send(
                &events,
                ProvisionEvent::Prompt {
                    id: "custom_key".into(),
                    label: "API key (Enter to skip)".into(),
                    default: None,
                    secret: true,
                },
            )
            .await?;

            let api_key = recv_text(&mut responses).await?;

            // A removed login typed as the key is a placeholder, not a key. This
            // branch has no validation step to catch it, so it aborts here
            // before anything is saved.
            if let Some(sentence) =
                crate::providers::removed_login::removed_credential_refusal(&api_key)
            {
                send(
                    &events,
                    ProvisionEvent::Failed {
                        error: sentence.to_string(),
                    },
                )
                .await?;
                return Ok(ProvisionOutcome::Aborted(sentence.to_string()));
            }

            // The endpoint's cached models, under the same key `/model` reads
            // (`custom:<base url>`). When there are some, they are offered as a
            // Choose with a typed-name row last; with none, the name is typed.
            let endpoint_key = format!("custom:{base_url}");
            // The active model is offered only on the endpoint the config already
            // names, the same rule the main step uses for its provider.
            let active_model = if config.default_provider.as_deref() == Some(endpoint_key.as_str())
            {
                config.default_model.clone().unwrap_or_default()
            } else {
                String::new()
            };
            let cached = crate::onboard::wizard::provider_model_list(
                &config.workspace_dir,
                &endpoint_key,
                &active_model,
            );
            // With no catalog to choose from, the name is typed. The gate is the
            // catalog alone: the active model is not a catalog entry, so it must
            // not turn an empty cache into a one-row picker.
            let catalog_is_empty = crate::onboard::wizard::provider_model_catalog(
                &config.workspace_dir,
                &endpoint_key,
            )
            .models
            .is_empty();
            let typed_name_row = "type a model name";
            let model = if catalog_is_empty {
                send(
                    &events,
                    ProvisionEvent::Prompt {
                        id: "custom_model".into(),
                        label: "Model name (e.g. llama3, gpt-4o)".into(),
                        default: Some("default".into()),
                        secret: false,
                    },
                )
                .await?;
                recv_text(&mut responses).await?
            } else {
                let mut options = cached.clone();
                options.push(typed_name_row.to_string());
                send(
                    &events,
                    ProvisionEvent::Choose {
                        id: "custom_model".into(),
                        label: "Select the endpoint's model".into(),
                        options,
                        multi: false,
                        filterable: true,
                    },
                )
                .await?;
                let picked = recv_selection(&mut responses).await?;
                let Some(&idx) = picked.first() else {
                    return Ok(ProvisionOutcome::Aborted(
                        "no model was selected".to_string(),
                    ));
                };
                if idx < cached.len() {
                    cached[idx].clone()
                } else {
                    send(
                        &events,
                        ProvisionEvent::Prompt {
                            id: "custom_model".into(),
                            label: "Model name (e.g. llama3, gpt-4o)".into(),
                            default: Some("default".into()),
                            secret: false,
                        },
                    )
                    .await?;
                    recv_text(&mut responses).await?
                }
            };
            let model = if model.trim().is_empty() {
                "default".to_string()
            } else {
                model
            };

            config.default_provider = Some(format!("custom:{base_url}"));
            config.api_url = Some(base_url.clone());
            if !api_key.trim().is_empty() {
                config.api_key = Some(api_key);
            }
            config.default_model = Some(model);

            send(
                &events,
                ProvisionEvent::Done {
                    summary: format!("Custom provider configured: custom:{}", base_url),
                },
            )
            .await?;
            return Ok(ProvisionOutcome::Configured);
        }

        send(
            &events,
            ProvisionEvent::Message {
                severity: Severity::Info,
                text: "Step 2/4 — specific provider".into(),
            },
        )
        .await?;

        let provider_labels: Vec<String> = providers
            .iter()
            .map(|(_, label)| label.to_string())
            .collect();

        send(
            &events,
            ProvisionEvent::Choose {
                id: "provider".into(),
                label: "Select AI provider".into(),
                options: provider_labels.clone(),
                multi: false,
                filterable: false,
            },
        )
        .await?;

        let provider_sel = recv_selection(&mut responses).await?;
        let Some(&provider_idx) = provider_sel.first() else {
            return Ok(ProvisionOutcome::Aborted(
                "no provider was selected".to_string(),
            ));
        };
        let (provider_name, _provider_label) = providers
            .get(provider_idx)
            .copied()
            .ok_or_else(|| anyhow!("invalid provider selection"))?;

        // ── API key ────────────────────────────────────────────────
        send(
            &events,
            ProvisionEvent::Message {
                severity: Severity::Info,
                text: format!("Selected: {provider_name}"),
            },
        )
        .await?;

        let needs_key = !matches!(provider_name, "ollama" | "llamacpp");

        let mut api_key = String::new();
        let mut provider_api_url: Option<String> = None;

        if needs_key {
            send(
                &events,
                ProvisionEvent::Message {
                    severity: Severity::Info,
                    text: "Step 3/4 — API key".into(),
                },
            )
            .await?;

            let prompt_label: String = if provider_name == "gemini" {
                "Gemini API key (Enter to skip if using CLI auth)".into()
            } else {
                "API key".into()
            };

            // Retry loop. As of v0.6.53-alpha, hitting 401/403 no longer
            // silently advances to the next step — the user gets a
            // three-way choice (Re-enter / Continue anyway / Abort).
            // Default is "re-enter", because the most common cause is a
            // typo or copy-paste truncation.
            //
            // The loop also handles transient validation network errors
            // separately: those go straight through with a warning (we
            // don't want to block setup just because the validation
            // endpoint is temporarily unreachable).
            loop {
                send(
                    &events,
                    ProvisionEvent::Prompt {
                        id: "api_key".into(),
                        label: prompt_label.clone(),
                        default: None,
                        secret: true,
                    },
                )
                .await?;

                api_key = recv_text(&mut responses).await?;

                if api_key.trim().is_empty() {
                    // Empty key: skip validation only when this provider can
                    // actually construct without one. The factory is the same
                    // oracle boot uses — including the per-provider env-var
                    // fallback (OPENAI_API_KEY etc.) — so what passes here is
                    // exactly what will start later. Keyless-capable flows
                    // (ollama, exported env key) sail through, and so do the
                    // providers whose key is read when a request is sent
                    // (gemini, openai, anthropic): the build succeeds with no
                    // key yet. A provider that cannot build without a key
                    // must not be saved silently: that config used to abort
                    // every later launch — including `rantaiclaw setup`,
                    // the repair path — before the TUI existed.
                    if crate::providers::create_provider(provider_name, None).is_ok() {
                        // A keyless build here cannot tell a working key
                        // from none. Ask for the credential itself: the
                        // config key or the env key. Without one, warn
                        // naming the variable that fixes it — saving stays
                        // allowed, because a key needs no restart.
                        if (matches!(
                            provider_name,
                            "gemini" | "google" | "google-gemini" | "openai" | "anthropic"
                        ) || provider_name.starts_with("anthropic-custom:"))
                            && !crate::providers::has_usable_credential(provider_name, None)
                        {
                            let setting = match provider_name {
                                "gemini" | "google" | "google-gemini" => "GEMINI_API_KEY",
                                "openai" => "OPENAI_API_KEY",
                                _ => "ANTHROPIC_API_KEY",
                            };
                            send(
                                &events,
                                ProvisionEvent::Message {
                                    severity: Severity::Warn,
                                    text: format!(
                                        "The `{provider_name}` provider has no API key yet. \
                                         The agent will start, but every turn fails until you \
                                         set {setting}. \
                                         No restart is needed after that."
                                    ),
                                },
                            )
                            .await?;
                        }
                        break;
                    }
                    send(
                        &events,
                        ProvisionEvent::Message {
                            severity: Severity::Warn,
                            text: format!(
                                "{provider_name} cannot start without an API key — \
                                 saving it keyless would break the next launch."
                            ),
                        },
                    )
                    .await?;
                    send(
                        &events,
                        ProvisionEvent::Choose {
                            id: "empty_key_retry".into(),
                            label: "What would you like to do?".into(),
                            options: vec![
                                "Re-enter the API key".into(),
                                "Abort setup (nothing will be saved)".into(),
                            ],
                            multi: false,
                            filterable: false,
                        },
                    )
                    .await?;
                    let choice = recv_selection(&mut responses).await?;
                    match choice.first().copied() {
                        Some(1) | None => {
                            send(
                                &events,
                                ProvisionEvent::Failed {
                                    error: format!(
                                        "{provider_name} requires an API key; setup aborted."
                                    ),
                                },
                            )
                            .await?;
                            return Ok(ProvisionOutcome::Aborted(format!(
                                "{provider_name} requires an API key."
                            )));
                        }
                        // Some(0) = re-enter; an unknown index re-prompts
                        // too, the safest reading of a malformed selection.
                        _ => continue,
                    }
                }

                // A Claude subscription setup-token is refused by this build:
                // it is not an API key, and the agent can never use it. It is
                // NOT sent to the validation endpoint — a subscription
                // credential must not reach any host, not even the one that
                // issued it — and the operator is told what to enter instead.
                // A removed login typed as the key (`qwen-oauth`) is refused the
                // same way: it is a placeholder, and the probe would otherwise
                // let it through unless the host answered 401 or 403.
                if let Some(sentence) =
                    crate::providers::setup_token_refusal(provider_name, Some(api_key.trim()))
                        .or_else(|| {
                            crate::providers::removed_login::removed_credential_refusal(&api_key)
                        })
                {
                    send(
                        &events,
                        ProvisionEvent::Message {
                            severity: Severity::Warn,
                            text: format!("{sentence} It was not sent anywhere."),
                        },
                    )
                    .await?;
                    send(
                        &events,
                        ProvisionEvent::Choose {
                            id: "api_key_retry".into(),
                            label: "What would you like to do?".into(),
                            options: vec!["Re-enter the API key".into(), "Abort setup".into()],
                            multi: false,
                            filterable: false,
                        },
                    )
                    .await?;
                    let choice = recv_selection(&mut responses).await?;
                    match choice.first().copied() {
                        // Abort setup — or a selection this flow does not know,
                        // which is treated as an abort rather than as consent
                        // to store a credential the build refuses.
                        Some(1) | None => {
                            send(
                                &events,
                                ProvisionEvent::Failed {
                                    error: format!(
                                        "{provider_name} needs an API key; setup aborted."
                                    ),
                                },
                            )
                            .await?;
                            return Ok(ProvisionOutcome::Aborted(format!(
                                "{provider_name} needs an API key."
                            )));
                        }
                        // Re-enter: the loop asks for the key again. An unknown
                        // index re-prompts too, the safest reading of a
                        // malformed selection.
                        Some(_) => continue,
                    }
                }

                send(
                    &events,
                    ProvisionEvent::Message {
                        severity: Severity::Info,
                        text: "Validating API key…".into(),
                    },
                )
                .await?;

                // Ask `doctor` where this provider's `/models` lives. It is the
                // same question that check answers, and it resolves
                // region-varying families from the constants `create_provider`
                // builds the client with.
                //
                // This replaced a local table of bare hostnames. That table had
                // drifted badly — two of its entries named domains that do not
                // exist (`api.zPUmlw.com` for Z.AI, `api.moonshot.io` for
                // Moonshot International), and several others disagreed with
                // the host the client actually talks to. Since this probe sends
                // the user's freshly-entered API key as a bearer token, a wrong
                // hostname here is not a broken check — it is a credential
                // handed to whoever controls that name.
                let Some(validation_url) =
                    crate::doctor::checks::provider::resolve_endpoint(provider_name, None)
                else {
                    // No known endpoint: accept the key unvalidated rather than
                    // send it somewhere guessed. Setup continues; `doctor`
                    // reports the same gap later.
                    send(
                        &events,
                        ProvisionEvent::Message {
                            severity: Severity::Info,
                            text: format!(
                                "No validation endpoint known for {provider_name} — saving the key unchecked."
                            ),
                        },
                    )
                    .await?;
                    break;
                };

                // Anthropic rejects Bearer for a real API key — build the probe
                // headers through the shared helper so setup agrees with doctor
                // and a valid `sk-ant-api…` key is not reported rejected.
                let probe_headers =
                    crate::doctor::checks::provider::probe_auth_headers(provider_name, &api_key);
                let header_refs: Vec<(&str, &str)> = probe_headers
                    .iter()
                    .map(|(name, value)| (name.as_str(), value.as_str()))
                    .collect();
                let probe = probe_get(&validation_url, &header_refs).await;

                match probe {
                    Ok(result) if result.status == 401 || result.status == 403 => {
                        send(
                            &events,
                            ProvisionEvent::Message {
                                severity: Severity::Warn,
                                text: format!(
                                    "API key rejected ({}). Re-enter the key, continue with it anyway, or abort setup.",
                                    result.status
                                ),
                            },
                        )
                        .await?;
                        send(
                            &events,
                            ProvisionEvent::Choose {
                                id: "api_key_retry".into(),
                                label: "What would you like to do?".into(),
                                options: vec![
                                    "Re-enter the API key".into(),
                                    "Continue anyway (proceed with this key)".into(),
                                    "Abort setup".into(),
                                ],
                                multi: false,
                                filterable: false,
                            },
                        )
                        .await?;
                        let choice = recv_selection(&mut responses).await?;
                        #[allow(
                            clippy::match_same_arms,
                            reason = "Some(0) and Some(_) both re-prompt but document different cases: empty key vs unknown index"
                        )]
                        match choice.first().copied() {
                            Some(1) => break, // keep the rejected key
                            Some(2) | None => {
                                anyhow::bail!("setup aborted by user after invalid API key");
                            }
                            // Some(0) or unknown index — fall through and re-prompt.
                            Some(_) => {}
                        }
                    }
                    Err(e) => {
                        send(&events, ProvisionEvent::Message {
                            severity: Severity::Warn,
                            text: format!("Could not validate key (network error): {e}. Continuing anyway…"),
                        }).await?;
                        break;
                    }
                    Ok(_) => {
                        send(
                            &events,
                            ProvisionEvent::Message {
                                severity: Severity::Success,
                                text: "API key validated successfully.".into(),
                            },
                        )
                        .await?;
                        break;
                    }
                }
            }
        } else {
            // Ollama / llamacpp — no key needed typically
            if provider_name == "ollama" {
                send(
                    &events,
                    ProvisionEvent::Prompt {
                        id: "ollama_url".into(),
                        label: "Ollama endpoint URL (Enter for default http://localhost:11434)"
                            .into(),
                        default: Some("http://localhost:11434".into()),
                        secret: false,
                    },
                )
                .await?;
                let url = recv_text(&mut responses).await?;
                let url = url.trim().trim_end_matches('/').to_string();
                if !url.is_empty() && url != "http://localhost:11434" {
                    provider_api_url = Some(url);
                }
            }
        }

        // ── Model selection ─────────────────────────────────────────
        send(
            &events,
            ProvisionEvent::Message {
                severity: Severity::Info,
                text: "Step 4/4 — default model".into(),
            },
        )
        .await?;

        // The same list the `/model` picker offers: the provider's whole
        // catalog (cache, else curated) plus the active model when the catalog
        // lacks it. No cap: the setup Choose filters by typing, so the full
        // list is usable (`ProvisionEvent::Choose { filterable }`).
        let active_model = if config.default_provider.as_deref() == Some(provider_name) {
            config.default_model.clone().unwrap_or_default()
        } else {
            String::new()
        };
        let model_list = crate::onboard::wizard::provider_model_list(
            &config.workspace_dir,
            provider_name,
            &active_model,
        );
        let source =
            crate::onboard::wizard::provider_model_catalog(&config.workspace_dir, provider_name)
                .source;
        let curated = crate::onboard::wizard::curated_models_for_provider(provider_name);
        let describe = |id: &str| {
            curated
                .iter()
                .find(|(curated_id, _)| curated_id == id)
                .map(|(_, description)| description.clone())
        };
        let (model_ids, model_labels): (Vec<String>, Vec<String>) = if model_list.is_empty() {
            // No cache and no curated list — fall back to a single
            // "default" option so the user still has something to pick.
            let fallback = crate::onboard::wizard::default_model_for_provider(provider_name);
            (
                vec![fallback.clone()],
                vec![format!("{fallback} (default)")],
            )
        } else {
            model_list
                .into_iter()
                .map(|id| {
                    let label = match describe(&id) {
                        Some(desc) => format!("{id}  —  {desc}"),
                        None if id == active_model => format!("{id}  (active)"),
                        None => format!("{id}  ({source})"),
                    };
                    (id, label)
                })
                .unzip()
        };

        send(
            &events,
            ProvisionEvent::Choose {
                id: "model".into(),
                label: "Select default model".into(),
                options: model_labels,
                multi: false,
                filterable: true,
            },
        )
        .await?;

        // An empty selection means no model was chosen (a filter with no hits).
        // Abort rather than write a model the operator never saw. An index
        // outside the list is an error for the same reason, not a silent default.
        let model_sel = recv_selection(&mut responses).await?;
        let Some(&model_idx) = model_sel.first() else {
            return Ok(ProvisionOutcome::Aborted(
                "no model was selected".to_string(),
            ));
        };
        let model = model_ids
            .get(model_idx)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("model choice {model_idx} is not in the list"))?;

        // ── Write config ────────────────────────────────────────────
        config.default_provider = Some(provider_name.to_string());
        config.api_key = if api_key.trim().is_empty() {
            None
        } else {
            Some(api_key)
        };
        config.default_model = Some(model);
        if let Some(url) = provider_api_url {
            config.api_url = Some(url);
        }

        send(
            &events,
            ProvisionEvent::Done {
                summary: format!(
                    "Provider configured: {} with model {}",
                    config.default_provider.as_deref().unwrap_or("?"),
                    config.default_model.as_deref().unwrap_or("?")
                ),
            },
        )
        .await?;

        Ok(ProvisionOutcome::Configured)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::onboard::provision::test_support::{drive, scratch_profile, Answer};

    // Save an env var's previous value and restore it on drop, so a
    // panicking assert doesn't leak state into the next test. Only
    // meaningful while `test_env::ENV_LOCK` is held.
    use crate::test_env::EnvGuard as VarGuard;

    // Tier 0 picker index, and provider rows derived from the shared table —
    // a hardcoded row index silently repoints these tests at a different
    // provider whenever the table gains or reorders an entry.
    const PICK_TIER_RECOMMENDED: usize = 0;
    /// The tier with no providers is the custom-endpoint branch.
    fn custom_tier() -> usize {
        crate::onboard::wizard::PROVIDER_SETUP_TIERS
            .iter()
            .position(|t| t.providers.is_empty())
            .expect("the shared table has a custom-endpoint tier")
    }

    fn pick_provider(id: &str) -> usize {
        crate::onboard::wizard::PROVIDER_SETUP_TIERS[PICK_TIER_RECOMMENDED]
            .providers
            .iter()
            .position(|(pid, _)| *pid == id)
            .unwrap_or_else(|| panic!("{id} missing from tier 0 of the shared table"))
    }

    /// An empty key for a rig provider saves with one warning, exactly
    /// like Gemini: the provider builds without a key and checks it when
    /// a request is sent, so no restart is needed once the key is set.
    /// Silently saving it with no warning would leave a config whose
    /// every turn fails with nothing pointing at the fix.
    #[tokio::test]
    async fn openai_with_no_key_saves_with_one_warning() {
        let _env = crate::test_env::ENV_LOCK.lock().await;
        let _scrub = crate::test_env::CredentialEnvScrub::new();

        let tmp = tempfile::tempdir().expect("temp dir");
        let profile = scratch_profile(tmp.path());
        let mut config = Config::default();

        let t = drive(
            &ProviderProvisioner::new(),
            &mut config,
            &profile,
            vec![
                Answer::Pick(PICK_TIER_RECOMMENDED),
                Answer::Pick(pick_provider("openai")),
                Answer::Text(""),
                Answer::Pick(0), // default model
            ],
        )
        .await;

        assert!(t.configured(), "saving stays allowed, got {:?}", t.outcome);
        assert_eq!(config.default_provider.as_deref(), Some("openai"));
        assert!(config.api_key.is_none(), "no key must be written");
        let warnings = warnings(&t);
        assert_eq!(warnings.len(), 1, "exactly one warning: {warnings:?}");
        assert!(warnings[0].contains("every turn fails"));
        assert!(warnings[0].contains("`openai`"));
        assert!(warnings[0].contains("OPENAI_API_KEY"));
        assert!(warnings[0].contains("No restart"));
    }

    /// With an exported `OPENAI_API_KEY` an empty prompt answer asks for
    /// no extra keystroke: the usable credential is already there.
    #[tokio::test]
    async fn openai_with_an_exported_key_saves_without_a_warning() {
        let _env = crate::test_env::ENV_LOCK.lock().await;
        let _scrub = crate::test_env::CredentialEnvScrub::new();
        let _key = VarGuard::set("OPENAI_API_KEY", "sk-example-key");

        let tmp = tempfile::tempdir().expect("temp dir");
        let profile = scratch_profile(tmp.path());
        let mut config = Config::default();

        let t = drive(
            &ProviderProvisioner::new(),
            &mut config,
            &profile,
            vec![
                Answer::Pick(PICK_TIER_RECOMMENDED),
                Answer::Pick(pick_provider("openai")),
                Answer::Text(""),
                Answer::Pick(0), // default model
            ],
        )
        .await;

        assert!(t.configured(), "got {:?}", t.outcome);
        assert!(warnings(&t).is_empty(), "got {:?}", warnings(&t));
    }

    /// `anthropic` behaves the same way, and names its own variable.
    #[tokio::test]
    async fn anthropic_with_no_key_saves_with_one_warning() {
        let _env = crate::test_env::ENV_LOCK.lock().await;
        let _scrub = crate::test_env::CredentialEnvScrub::new();

        let tmp = tempfile::tempdir().expect("temp dir");
        let profile = scratch_profile(tmp.path());
        let mut config = Config::default();

        let t = drive(
            &ProviderProvisioner::new(),
            &mut config,
            &profile,
            vec![
                Answer::Pick(PICK_TIER_RECOMMENDED),
                Answer::Pick(pick_provider("anthropic")),
                Answer::Text(""),
                Answer::Pick(0), // default model
            ],
        )
        .await;

        assert!(t.configured(), "saving stays allowed, got {:?}", t.outcome);
        assert_eq!(config.default_provider.as_deref(), Some("anthropic"));
        let warnings = warnings(&t);
        assert_eq!(warnings.len(), 1, "exactly one warning: {warnings:?}");
        assert!(warnings[0].contains("ANTHROPIC_API_KEY"));
    }

    /// Every `Warn` message the run sent, in order.
    fn warnings(t: &crate::onboard::provision::test_support::Transcript) -> Vec<String> {
        t.events
            .iter()
            .filter_map(|e| match e {
                super::ProvisionEvent::Message {
                    severity: super::Severity::Warn,
                    text,
                } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    async fn gemini_setup_with_empty_key(
    ) -> (Config, crate::onboard::provision::test_support::Transcript) {
        let tmp = tempfile::tempdir().expect("temp dir");
        let profile = scratch_profile(tmp.path());
        let mut config = Config::default();
        let t = drive(
            &ProviderProvisioner::new(),
            &mut config,
            &profile,
            vec![
                Answer::Pick(PICK_TIER_RECOMMENDED),
                Answer::Pick(pick_provider("gemini")),
                Answer::Text(""),
                Answer::Pick(0), // default model
            ],
        )
        .await;
        (config, t)
    }

    /// A keyless Gemini builds, so the factory check passes it. Every turn
    /// would fail; the operator hears that once, and saving stays allowed
    /// because a key needs no restart.
    #[tokio::test]
    async fn gemini_with_no_key_saves_with_one_warning() {
        let _env = crate::test_env::ENV_LOCK.lock().await;
        let _scrub = crate::test_env::CredentialEnvScrub::new();

        let (config, t) = gemini_setup_with_empty_key().await;

        assert!(t.configured(), "saving stays allowed, got {:?}", t.outcome);
        assert_eq!(config.default_provider.as_deref(), Some("gemini"));
        let warnings = warnings(&t);
        assert_eq!(warnings.len(), 1, "exactly one warning: {warnings:?}");
        assert!(warnings[0].contains("every turn fails"));
        assert!(warnings[0].contains("`gemini`"));
        assert!(warnings[0].contains("GEMINI_API_KEY"));
        assert!(warnings[0].contains("No restart"));
    }

    #[tokio::test]
    async fn gemini_with_an_exported_key_saves_without_a_warning() {
        let _env = crate::test_env::ENV_LOCK.lock().await;
        let _scrub = crate::test_env::CredentialEnvScrub::new();
        let _key = VarGuard::set("GEMINI_API_KEY", "AIzaSy-example-key");

        let (_config, t) = gemini_setup_with_empty_key().await;

        assert!(t.configured(), "got {:?}", t.outcome);
        assert!(warnings(&t).is_empty(), "got {:?}", warnings(&t));
    }

    /// The capability split: openrouter constructs keyless
    /// (`factory_openrouter` pins it), so an empty key sails through
    /// exactly as before the gate.
    #[tokio::test]
    async fn empty_key_for_keyless_capable_provider_saves() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let profile = scratch_profile(tmp.path());
        let mut config = Config::default();

        let t = drive(
            &ProviderProvisioner::new(),
            &mut config,
            &profile,
            vec![
                Answer::Pick(PICK_TIER_RECOMMENDED),
                Answer::Pick(pick_provider("openrouter")),
                Answer::Text(""),
                Answer::Pick(0), // default model
            ],
        )
        .await;

        assert!(
            t.configured(),
            "openrouter with an empty key must configure, got {:?}",
            t.outcome
        );
        assert_eq!(config.default_provider.as_deref(), Some("openrouter"));
        assert!(config.api_key.is_none());
    }

    /// The provisioner still ends a configured run with its `Done` summary as
    /// the final event. The headless runner holds that event and prints it only
    /// after the caller's post-check, so the summary text is pinned here.
    #[tokio::test]
    async fn configured_run_ends_with_done_summary() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let profile = scratch_profile(tmp.path());
        let mut config = Config::default();

        let t = drive(
            &ProviderProvisioner::new(),
            &mut config,
            &profile,
            vec![
                Answer::Pick(PICK_TIER_RECOMMENDED),
                Answer::Pick(pick_provider("openrouter")),
                Answer::Text(""),
                Answer::Pick(0), // default model
            ],
        )
        .await;

        assert!(t.configured(), "flow must configure, got {:?}", t.outcome);
        let expected = format!(
            "Provider configured: openrouter with model {}",
            config.default_model.as_deref().unwrap_or("?")
        );
        match t.events.last() {
            Some(super::ProvisionEvent::Done { summary }) => assert_eq!(summary, &expected),
            other => panic!("the final event must be Done, got {other:?}"),
        }
        assert_eq!(
            t.events
                .iter()
                .filter(|e| matches!(e, super::ProvisionEvent::Done { .. }))
                .count(),
            1,
            "a configured run emits exactly one Done"
        );
    }

    /// The model step must offer what `models refresh` cached — the
    /// curated-only regression showed ~10 openrouter rows while /model
    /// offered 400 from the same cache on the same box.
    #[tokio::test]
    async fn model_step_offers_cached_models_not_just_curated() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let profile = scratch_profile(tmp.path());
        let mut config = Config::default();
        config.workspace_dir = tmp.path().to_path_buf();

        let cache_only = "openrouter/some-model-only-the-live-catalog-has";
        assert!(
            !crate::onboard::wizard::curated_models_for_provider("openrouter")
                .iter()
                .any(|(id, _)| id == cache_only),
            "fixture must not collide with the curated list"
        );
        crate::onboard::wizard::cache_live_models_for_provider(
            tmp.path(),
            "openrouter",
            &[cache_only.to_string()],
        )
        .expect("write cache");

        let t = drive(
            &ProviderProvisioner::new(),
            &mut config,
            &profile,
            vec![
                Answer::Pick(PICK_TIER_RECOMMENDED),
                Answer::Pick(pick_provider("openrouter")),
                Answer::Text(""), // keyless — openrouter builds without a key
                Answer::Pick(0),  // the only model row is the cached one
            ],
        )
        .await;

        assert!(
            t.events.iter().any(|e| matches!(
                e,
                super::ProvisionEvent::Choose { id, options, .. }
                    if id == "model" && options.iter().any(|o| o.contains(cache_only))
            )),
            "the model Choose must surface what `models refresh` wrote"
        );
        assert!(t.configured(), "flow must configure, got {:?}", t.outcome);
        assert_eq!(config.default_model.as_deref(), Some(cache_only));
    }

    /// The setup model step offers the same list as `/model`: the whole cache
    /// (no 120-row cap) plus the active model. Here the active model is the
    /// default the step would otherwise drop.
    #[tokio::test]
    async fn model_step_offers_the_whole_cache_without_a_cap() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let profile = scratch_profile(tmp.path());
        let mut config = Config::default();
        config.workspace_dir = tmp.path().to_path_buf();

        let models: Vec<String> = (0..150)
            .map(|i| format!("openrouter/cached-{i:03}"))
            .collect();
        crate::onboard::wizard::cache_live_models_for_provider(tmp.path(), "openrouter", &models)
            .expect("write cache");

        let t = drive(
            &ProviderProvisioner::new(),
            &mut config,
            &profile,
            vec![
                Answer::Pick(PICK_TIER_RECOMMENDED),
                Answer::Pick(pick_provider("openrouter")),
                Answer::Text(""), // keyless — openrouter builds without a key
                Answer::Pick(0),
            ],
        )
        .await;

        let count = t
            .events
            .iter()
            .find_map(|e| match e {
                super::ProvisionEvent::Choose { id, options, .. } if id == "model" => {
                    Some(options.len())
                }
                _ => None,
            })
            .expect("the model Choose is emitted");
        assert_eq!(count, 150, "the whole cache is offered, not the first 120");
    }

    /// A model choose answered with no selection (a filter with no hits, sent
    /// as an empty answer) must not write a model. It used to take catalog row
    /// 0, a model the operator never saw.
    #[tokio::test]
    async fn empty_model_selection_writes_no_model() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let profile = scratch_profile(tmp.path());
        let mut config = Config::default();
        config.workspace_dir = tmp.path().to_path_buf();

        let models: Vec<String> = (0..3).map(|i| format!("openrouter/cached-{i}")).collect();
        crate::onboard::wizard::cache_live_models_for_provider(tmp.path(), "openrouter", &models)
            .expect("write cache");

        let t = drive(
            &ProviderProvisioner::new(),
            &mut config,
            &profile,
            vec![
                Answer::Pick(PICK_TIER_RECOMMENDED),
                Answer::Pick(pick_provider("openrouter")),
                Answer::Text(""),
                Answer::Empty,
            ],
        )
        .await;

        assert!(
            !t.configured(),
            "an empty model selection must not complete setup: {:?}",
            t.outcome
        );
        assert_eq!(
            config.default_model, None,
            "no model is written for an empty selection"
        );
    }

    /// The custom endpoint's model step, re-run on the endpoint the config
    /// already names, offers the cache plus the active model when the cache
    /// lacks it, and the typed-name row stays last. Matches the main step.
    #[tokio::test]
    async fn custom_endpoint_model_step_offers_the_active_model_when_absent_from_cache() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let profile = scratch_profile(tmp.path());
        let mut config = Config::default();
        config.workspace_dir = tmp.path().to_path_buf();

        let base = "http://localhost:1234";
        let endpoint = format!("custom:{base}");
        crate::onboard::wizard::cache_live_models_for_provider(
            tmp.path(),
            &endpoint,
            &["llama-a".to_string(), "llama-b".to_string()],
        )
        .expect("write cache");
        config.default_provider = Some(endpoint.clone());
        config.default_model = Some("my-active".to_string());

        let t = drive(
            &ProviderProvisioner::new(),
            &mut config,
            &profile,
            vec![
                Answer::Pick(custom_tier()),
                Answer::Text(base),
                Answer::Text(""),
                Answer::Pick(0),
            ],
        )
        .await;

        let offered = t
            .events
            .iter()
            .find_map(|e| match e {
                super::ProvisionEvent::Choose { id, options, .. } if id == "custom_model" => {
                    Some(options.clone())
                }
                _ => None,
            })
            .expect("the custom endpoint's model Choose is emitted");
        assert_eq!(
            offered.len(),
            4,
            "2 cached + active + typed-name row: {offered:?}"
        );
        assert!(
            offered.iter().any(|o| o.contains("my-active")),
            "{offered:?}"
        );
        assert!(
            offered.last().is_some_and(|o| o.contains("type")),
            "{offered:?}"
        );
    }

    /// A `custom:` provider's model step offers the endpoint's cached models
    /// (the same cache the picker reads) and still accepts a typed name.
    #[tokio::test]
    async fn custom_endpoint_model_step_offers_its_cache_and_a_typed_name() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let profile = scratch_profile(tmp.path());
        let mut config = Config::default();
        config.workspace_dir = tmp.path().to_path_buf();

        let base = "http://localhost:1234";
        crate::onboard::wizard::cache_live_models_for_provider(
            tmp.path(),
            &format!("custom:{base}"),
            &[
                "llama-a".to_string(),
                "llama-b".to_string(),
                "llama-c".to_string(),
            ],
        )
        .expect("write cache");

        // The custom step offers the cache as a Choose, with a typed-name row
        // last. Picking that row (index == cached count) asks for the name.
        let typed_row = 3; // three cached models, then the typed-name row
        let t = drive(
            &ProviderProvisioner::new(),
            &mut config,
            &profile,
            vec![
                Answer::Pick(custom_tier()),
                Answer::Text(base),
                Answer::Text(""), // key — none
                Answer::Pick(typed_row),
                Answer::Text("typed-x"), // the typed name
            ],
        )
        .await;

        let offered = t
            .events
            .iter()
            .find_map(|e| match e {
                super::ProvisionEvent::Choose { id, options, .. } if id == "custom_model" => {
                    Some(options.clone())
                }
                _ => None,
            })
            .expect("the custom endpoint's cache is offered as a model Choose");
        assert!(offered.iter().any(|o| o.contains("llama-a")), "{offered:?}");
        assert!(offered.iter().any(|o| o.contains("llama-c")), "{offered:?}");
        assert!(
            offered.last().is_some_and(|o| o.contains("type")),
            "the last row takes a typed name: {offered:?}"
        );
        assert!(t.configured(), "flow must configure, got {:?}", t.outcome);
        assert_eq!(config.default_model.as_deref(), Some("typed-x"));
    }

    /// A Claude subscription setup-token is refused: it is not an API key, and
    /// this build never sends one. The provisioner must not put it on the
    /// wire — not to Anthropic, and not to a host the operator configured —
    /// and the operator must be told what to enter instead.
    ///
    /// The proxy points at a closed port, so a regression sends the token
    /// nowhere: the request fails at the proxy, and the test fails on what the
    /// operator was told.
    #[tokio::test]
    async fn a_setup_token_is_refused_and_never_sent() {
        let _env = crate::test_env::ENV_LOCK.lock().await;
        let _key = VarGuard::unset("ANTHROPIC_API_KEY");
        let _http_proxy = VarGuard::set("HTTP_PROXY", "http://127.0.0.1:1");
        let _https_proxy = VarGuard::set("HTTPS_PROXY", "http://127.0.0.1:1");

        let tmp = tempfile::tempdir().expect("temp dir");
        let profile = scratch_profile(tmp.path());
        let mut config = Config::default();

        let t = drive(
            &ProviderProvisioner::new(),
            &mut config,
            &profile,
            vec![
                Answer::Pick(PICK_TIER_RECOMMENDED),
                Answer::Pick(pick_provider("anthropic")),
                Answer::Text("sk-ant-oat01-provision-marker"),
                Answer::Pick(1), // Abort setup
            ],
        )
        .await;

        assert!(
            t.aborted(),
            "a refused key must abort the setup, got {:?}",
            t.outcome
        );
        assert!(
            t.messages().iter().any(|m| m.contains("ANTHROPIC_API_KEY")),
            "the operator must be told what to enter: {:?}",
            t.messages()
        );
        assert!(
            config.api_key.is_none(),
            "the refused key must not be written: {:?}",
            config.api_key
        );
    }

    /// A removed login typed as the key (`qwen-oauth`, `minimax-oauth`) is a
    /// placeholder, not a key. It is refused with the replacement, never
    /// validated or saved, and re-entering a normal key goes through.
    #[tokio::test]
    async fn a_removed_login_credential_is_refused_and_a_normal_key_goes_through() {
        let _env = crate::test_env::ENV_LOCK.lock().await;
        let _key = VarGuard::unset("ANTHROPIC_API_KEY");
        let _http_proxy = VarGuard::set("HTTP_PROXY", "http://127.0.0.1:1");
        let _https_proxy = VarGuard::set("HTTPS_PROXY", "http://127.0.0.1:1");
        let refusal = crate::providers::removed_login::removed_credential_refusal("qwen-oauth")
            .expect("the fixture value is a removed login credential");

        let tmp = tempfile::tempdir().expect("temp dir");
        let profile = scratch_profile(tmp.path());

        let mut aborted_config = Config::default();
        let t = drive(
            &ProviderProvisioner::new(),
            &mut aborted_config,
            &profile,
            vec![
                Answer::Pick(PICK_TIER_RECOMMENDED),
                Answer::Pick(pick_provider("anthropic")),
                Answer::Text("qwen-oauth"),
                Answer::Pick(1), // Abort setup
            ],
        )
        .await;
        assert!(t.aborted(), "got {:?}", t.outcome);
        assert!(
            t.messages().iter().any(|m| m.contains(refusal)),
            "the operator must be told the replacement: {:?}",
            t.messages()
        );
        assert!(
            aborted_config.api_key.is_none(),
            "the placeholder must not be written: {:?}",
            aborted_config.api_key
        );

        let mut config = Config::default();
        let t = drive(
            &ProviderProvisioner::new(),
            &mut config,
            &profile,
            vec![
                Answer::Pick(PICK_TIER_RECOMMENDED),
                Answer::Pick(pick_provider("anthropic")),
                Answer::Text("qwen-oauth"),
                Answer::Pick(0), // Re-enter
                Answer::Text("sk-ant-api-provision-key"),
                Answer::Pick(0), // default model
            ],
        )
        .await;
        assert!(t.configured(), "got {:?}", t.outcome);
        assert_eq!(config.api_key.as_deref(), Some("sk-ant-api-provision-key"));
    }

    /// The custom-endpoint branch has no validation step, so the same refusal
    /// aborts there: the placeholder is not saved.
    #[tokio::test]
    async fn a_removed_login_credential_is_refused_for_a_custom_endpoint() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let profile = scratch_profile(tmp.path());
        let mut config = Config::default();
        let refusal = crate::providers::removed_login::removed_credential_refusal("minimax-oauth")
            .expect("the fixture value is a removed login credential");

        let t = drive(
            &ProviderProvisioner::new(),
            &mut config,
            &profile,
            vec![
                Answer::Pick(custom_tier()),
                Answer::Text("http://localhost:1234"),
                Answer::Text("minimax-oauth"),
            ],
        )
        .await;

        assert!(t.aborted(), "got {:?}", t.outcome);
        assert!(
            t.events.iter().any(|e| matches!(
                e,
                super::ProvisionEvent::Failed { error } if error.contains(refusal)
            )),
            "the failure must carry the replacement: {:?}",
            t.events
        );
        assert!(config.api_key.is_none(), "{:?}", config.api_key);
        assert_eq!(
            config.default_provider,
            Config::default().default_provider,
            "nothing may be saved"
        );
        assert!(config.api_url.is_none(), "{:?}", config.api_url);
    }

    /// The gate consults the same oracle boot uses — including the
    /// per-provider env-var fallback. An exported OPENAI_API_KEY means an
    /// empty config key is a working setup, so no prompt appears.
    #[tokio::test]
    async fn exported_env_key_lets_empty_config_key_through() {
        let _env = crate::test_env::ENV_LOCK.lock().await;
        let _key = VarGuard::set("OPENAI_API_KEY", "sk-test-env-key");

        let tmp = tempfile::tempdir().expect("temp dir");
        let profile = scratch_profile(tmp.path());
        let mut config = Config::default();

        let t = drive(
            &ProviderProvisioner::new(),
            &mut config,
            &profile,
            vec![
                Answer::Pick(PICK_TIER_RECOMMENDED),
                Answer::Pick(pick_provider("openai")),
                Answer::Text(""),
                Answer::Pick(0), // default model
            ],
        )
        .await;

        assert!(
            t.configured(),
            "an exported env key must let the empty config key through, got {:?}",
            t.outcome
        );
        assert_eq!(config.default_provider.as_deref(), Some("openai"));
        assert!(config.api_key.is_none());
    }
}
