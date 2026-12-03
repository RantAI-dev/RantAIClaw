//! The marker for a provider that has no key to send.
//!
//! A missing key is the operator's to configure, not a server fault, but the
//! retry wrapper and the gateway only ever see the failure as text: without
//! this type they would read the message and have to match its wording to
//! tell "the operator must fix the configuration" from "the server failed".
//! The factory keeps this type in the error it returns instead, the same way
//! it keeps a local refusal and a rejected credential.

use std::fmt;

use super::provider_auth::without_userinfo_and_query;

/// The code a surface reports for this failure.
pub const PROVIDER_KEY_MISSING: &str = "provider_key_missing";

/// A provider was asked to send a request with no key configured.
///
/// It carries the provider id and the setting the operator fills in, and
/// nothing else: naming the setting is the fix, and a key value must never
/// travel with either.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProviderKeyMissing {
    /// The provider id as configured; a URL id loses its userinfo and query,
    /// the same as the rejected-credential sentence.
    provider: String,
    /// The environment variable that supplies the provider's key, e.g.
    /// `OPENAI_API_KEY`. `None` when the factory's candidate table has no
    /// variable for the id (e.g. a `custom:<url>` endpoint): the sentence
    /// then names no setting, and never a generic fallback as one.
    setting: Option<String>,
}

impl ProviderKeyMissing {
    pub(crate) fn new(provider: &str, setting: &str) -> Self {
        Self {
            provider: without_userinfo_and_query(provider),
            setting: Some(setting.to_string()),
        }
    }

    pub(crate) fn new_without_setting(provider: &str) -> Self {
        Self {
            provider: without_userinfo_and_query(provider),
            setting: None,
        }
    }

    /// What happened, without the code: the sentence an operator reads.
    pub(crate) fn sentence(&self) -> String {
        match &self.setting {
            Some(setting) => format!(
                "provider {}: API key not set; set {setting} or store a key in config",
                self.provider
            ),
            None => format!(
                "provider {}: API key not set; store a key in config",
                self.provider
            ),
        }
    }
}

/// The text names the code too: a turn that streams its failure carries one
/// string and no separate code field, so the code travels in the text.
impl fmt::Display for ProviderKeyMissing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{PROVIDER_KEY_MISSING}: {}", self.sentence())
    }
}

impl std::error::Error for ProviderKeyMissing {}

/// The missing-key failure `error`, or any error it wraps, carries.
pub(crate) fn provider_key_missing(error: &anyhow::Error) -> Option<&ProviderKeyMissing> {
    error
        .chain()
        .find_map(|cause| cause.downcast_ref::<ProviderKeyMissing>())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_names_the_code_the_provider_and_the_setting() {
        let error = ProviderKeyMissing::new("openai", "OPENAI_API_KEY");

        assert_eq!(
            error.to_string(),
            "provider_key_missing: provider openai: API key not set; set OPENAI_API_KEY or store a key in config"
        );
        assert_eq!(
            error.sentence(),
            "provider openai: API key not set; set OPENAI_API_KEY or store a key in config"
        );
    }

    #[test]
    fn a_provider_without_a_variable_names_no_setting() {
        let error = ProviderKeyMissing::new_without_setting("custom:https://example.com/v1");

        assert_eq!(
            error.sentence(),
            "provider custom:https://example.com/v1: API key not set; store a key in config"
        );
    }

    #[test]
    fn the_text_keeps_the_code_prefix_without_a_setting() {
        let error = ProviderKeyMissing::new_without_setting("custom:https://example.com/v1");

        assert_eq!(
            error.to_string(),
            "provider_key_missing: provider custom:https://example.com/v1: API key not set; store a key in config"
        );
    }

    #[test]
    fn the_failure_is_found_through_added_context() {
        let error = anyhow::Error::new(ProviderKeyMissing::new("openai", "OPENAI_API_KEY"))
            .context("turn failed");

        assert_eq!(
            provider_key_missing(&error).map(|e| e.setting.clone()),
            Some(Some("OPENAI_API_KEY".to_string()))
        );
        assert!(provider_key_missing(&anyhow::anyhow!("something else")).is_none());
    }

    #[test]
    fn a_url_id_loses_its_userinfo_and_query() {
        for (id, shown) in [
            (
                "custom:https://user:hunter2@api.example.com/v1",
                "custom:https://api.example.com/v1",
            ),
            (
                "custom:https://api.example.com/v1?api_key=hunter2",
                "custom:https://api.example.com/v1",
            ),
            ("openai", "openai"),
        ] {
            let text = ProviderKeyMissing::new(id, "OPENAI_API_KEY").sentence();
            assert!(text.contains(shown), "{id}: {text}");
            assert!(!text.contains("hunter2"), "{id}: {text}");
        }
    }
}
