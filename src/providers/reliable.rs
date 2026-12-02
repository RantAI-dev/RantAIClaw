use super::local_refusal::is_local_refusal;
use super::provider_auth::{without_userinfo_and_query, ProviderAuthError};
use super::provider_key_missing::provider_key_missing;
use super::traits::{
    ChatMessage, ChatRequest, ChatResponse, StreamChunk, StreamOptions, StreamResult,
};
use super::Provider;
use async_trait::async_trait;
use futures_util::{stream, StreamExt};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

// ── Error Classification ─────────────────────────────────────────────────
// Errors are split into retryable (transient server/network failures) and
// non-retryable (permanent client errors). This distinction drives whether
// the retry loop continues, falls back to the next provider, or aborts
// immediately — avoiding wasted latency on errors that cannot self-heal.

/// Check if an error is non-retryable (client errors that won't resolve with retries).
fn is_non_retryable(err: &anyhow::Error) -> bool {
    if is_context_window_exceeded(err) {
        return true;
    }

    // A refusal decided locally, before anything is sent, cannot change on a
    // retry: a credential is not set, or the request names a route the
    // configuration cannot serve. A retry can only wait out a backoff that
    // ends in the same sentence. The refusal is a type, so it is recognised
    // here and not by its wording.
    if is_local_refusal(err) {
        return true;
    }

    // A provider with no key configured has nothing a retry can supply either.
    if provider_key_missing(err).is_some() {
        return true;
    }

    // 4xx errors are generally non-retryable (bad request, auth failure, etc.),
    // except 429 (rate-limit — transient) and 408 (timeout — worth retrying).
    if let Some(code) = upstream_status(err) {
        return (400..500).contains(&code) && code != 429 && code != 408;
    }
    let msg = err.to_string();

    // Heuristic: detect auth/model failures by keyword when no HTTP status
    // is available (e.g. gRPC or custom transport errors).
    let msg_lower = msg.to_lowercase();
    let auth_failure_hints = [
        "invalid api key",
        "incorrect api key",
        "missing api key",
        "api key not set",
        "authentication failed",
        "auth failed",
        "unauthorized",
        "forbidden",
        "permission denied",
        "access denied",
        "invalid token",
    ];

    if auth_failure_hints
        .iter()
        .any(|hint| msg_lower.contains(hint))
    {
        return true;
    }

    msg_lower.contains("model")
        && (msg_lower.contains("not found")
            || msg_lower.contains("unknown")
            || msg_lower.contains("unsupported")
            || msg_lower.contains("does not exist")
            || msg_lower.contains("invalid"))
}

/// The HTTP status an upstream failure carries: the typed one when the error
/// is a `reqwest` error that has one, otherwise the first 4xx number in the
/// error text, because some providers embed the code in the message instead of
/// returning a typed HTTP error.
fn upstream_status(err: &anyhow::Error) -> Option<u16> {
    if let Some(reqwest_err) = err.downcast_ref::<reqwest::Error>() {
        if let Some(status) = reqwest_err.status() {
            return Some(status.as_u16());
        }
    }
    let msg = err.to_string();
    for word in msg.split(|c: char| !c.is_ascii_digit()) {
        if let Ok(code) = word.parse::<u16>() {
            if (400..500).contains(&code) {
                return Some(code);
            }
        }
    }
    None
}

fn is_context_window_exceeded(err: &anyhow::Error) -> bool {
    let lower = err.to_string().to_lowercase();
    let hints = [
        "exceeds the context window",
        "context window of this model",
        "maximum context length",
        "context length exceeded",
        "too many tokens",
        "token limit exceeded",
        "prompt is too long",
        "input is too long",
    ];

    hints.iter().any(|hint| lower.contains(hint))
}

/// Check if an error is a rate-limit (429) error.
fn is_rate_limited(err: &anyhow::Error) -> bool {
    if let Some(reqwest_err) = err.downcast_ref::<reqwest::Error>() {
        if let Some(status) = reqwest_err.status() {
            return status.as_u16() == 429;
        }
    }
    let msg = err.to_string();
    msg.contains("429")
        && (msg.contains("Too Many") || msg.contains("rate") || msg.contains("limit"))
}

/// Check if a 429 is a business/quota-plan error that retries cannot fix.
///
/// Examples:
/// - plan does not include requested model
/// - insufficient balance / package not active
/// - known provider business codes (e.g. Z.AI: 1311, 1113)
fn is_non_retryable_rate_limit(err: &anyhow::Error) -> bool {
    if !is_rate_limited(err) {
        return false;
    }

    let msg = err.to_string();
    let lower = msg.to_lowercase();

    let business_hints = [
        "plan does not include",
        "doesn't include",
        "not include",
        "insufficient balance",
        "insufficient_balance",
        "insufficient quota",
        "insufficient_quota",
        "quota exhausted",
        "out of credits",
        "no available package",
        "package not active",
        "purchase package",
        "model not available for your plan",
    ];

    if business_hints.iter().any(|hint| lower.contains(hint)) {
        return true;
    }

    // Known provider business codes observed for 429 where retry is futile.
    for token in lower.split(|c: char| !c.is_ascii_digit()) {
        if let Ok(code) = token.parse::<u16>() {
            if matches!(code, 1113 | 1311) {
                return true;
            }
        }
    }

    false
}

/// Try to extract a Retry-After value (in milliseconds) from an error message.
/// Looks for patterns like `Retry-After: 5` or `retry_after: 2.5` in the error string.
fn parse_retry_after_ms(err: &anyhow::Error) -> Option<u64> {
    let msg = err.to_string();
    let lower = msg.to_lowercase();

    // Look for "retry-after: <number>" or "retry_after: <number>"
    for prefix in &[
        "retry-after:",
        "retry_after:",
        "retry-after ",
        "retry_after ",
    ] {
        if let Some(pos) = lower.find(prefix) {
            let after = &msg[pos + prefix.len()..];
            let num_str: String = after
                .trim()
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            if let Ok(secs) = num_str.parse::<f64>() {
                if secs.is_finite() && secs >= 0.0 {
                    let millis = Duration::from_secs_f64(secs).as_millis();
                    if let Ok(value) = u64::try_from(millis) {
                        return Some(value);
                    }
                }
            }
        }
    }
    None
}

fn failure_reason(rate_limited: bool, non_retryable: bool) -> &'static str {
    if rate_limited && non_retryable {
        "rate_limited_non_retryable"
    } else if rate_limited {
        "rate_limited"
    } else if non_retryable {
        "non_retryable"
    } else {
        "retryable"
    }
}

fn compact_error_detail(err: &anyhow::Error) -> String {
    super::sanitize_api_error(&err.to_string())
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn push_failure(
    failures: &mut Vec<String>,
    provider_name: &str,
    model: &str,
    attempt: u32,
    max_attempts: u32,
    reason: &str,
    error_detail: &str,
) {
    // The name is a `custom:` URL the operator typed, so userinfo and query
    // come out before it reaches the attempt log or the aggregate error.
    let provider = without_userinfo_and_query(provider_name);
    failures.push(format!(
        "provider={provider} model={model} attempt {attempt}/{max_attempts}: {reason}; error={error_detail}"
    ));
}

/// Keep the FIRST configure-time failure the chain produced: a local
/// refusal, or a provider that has no key configured.
///
/// Both are decided before anything is sent: a credential is not set, or the
/// request names a route the configuration cannot serve. No retry, no
/// fallback and no model change can change either, so the turn must fail
/// with the error the provider wrote — not with this wrapper's aggregate,
/// which buries it under every other attempt. The typed cause stays in the
/// chain, so a caller can still recognise which of the two it was by type.
///
/// An ordinary failure leaves the slot empty, and the aggregate stays the
/// top-level error it always was.
fn keep_first_refusal(slot: &mut Option<(anyhow::Error, String)>, error: anyhow::Error) {
    if slot.is_some() {
        return;
    }
    let detail = match super::local_refusal::local_refusal_text(&error) {
        Some(text) => text.to_string(),
        None => match provider_key_missing(&error) {
            // The coded `Display`, not the bare sentence: the top-level text
            // is what a streaming surface forwards verbatim, and the code
            // travels in the text there.
            Some(missing) => missing.to_string(),
            None => return,
        },
    };
    *slot = Some((error, detail));
}

/// Keep the FIRST authentication failure the chain produced: a provider that
/// answered 401 or 403 to the credential it was sent.
///
/// The operator has to fix the credential outside the server, so when the chain
/// runs out of providers this is the answer, not the aggregate that buries it
/// under every other attempt. A local refusal is never one: its sentence may
/// mention a status, but nothing was sent.
fn keep_first_auth_failure(
    slot: &mut Option<ProviderAuthError>,
    provider_name: &str,
    error: &anyhow::Error,
) {
    if slot.is_some() || is_local_refusal(error) {
        return;
    }
    if let Some(status @ (401 | 403)) = upstream_status(error) {
        *slot = Some(ProviderAuthError::new(provider_name, status));
    }
}

/// What a chain that ran out of providers fails with.
fn exhausted(failures: &[String], auth_failure: Option<ProviderAuthError>) -> anyhow::Error {
    match auth_failure {
        Some(auth) => {
            tracing::warn!(
                attempts = %failures.join(" | "),
                "providers exhausted; a provider rejected the credential"
            );
            auth.into()
        }
        None => anyhow::anyhow!(
            "All providers/models failed. Attempts:\n{}",
            failures.join("\n")
        ),
    }
}

// ── Resilient Provider Wrapper ────────────────────────────────────────────
// Three-level failover strategy: model chain → provider chain → retry loop.
//   Outer loop:  iterate model fallback chain (original model first, then
//                configured alternatives).
//   Middle loop: iterate registered providers in priority order.
//   Inner loop:  retry the same (provider, model) pair with exponential
//                backoff, rotating API keys on rate-limit errors.
// Loop invariant: `failures` accumulates every failed attempt so the final
// error message gives operators a complete diagnostic trail.

/// Told `(primary, answered)` when a fallback produced the reply. See
/// [`ReliableProvider::with_failover_announce`].
pub type FailoverCallback = Arc<dyn Fn(&str, &str) + Send + Sync>;

/// Provider wrapper with retry, fallback, auth rotation, and model failover.
pub struct ReliableProvider {
    providers: Vec<(String, Box<dyn Provider>)>,
    max_retries: u32,
    base_backoff_ms: u64,
    /// Per-model fallback chains: model_name → [fallback_model_1, fallback_model_2, ...]
    model_fallbacks: HashMap<String, Vec<String>>,
    /// Told `(primary, answered)` when a provider other than the first in the
    /// chain produced the reply. `None` means nobody is listening.
    failover_announce: Option<FailoverCallback>,
}

impl ReliableProvider {
    pub fn new(
        providers: Vec<(String, Box<dyn Provider>)>,
        max_retries: u32,
        base_backoff_ms: u64,
    ) -> Self {
        Self {
            providers,
            max_retries,
            base_backoff_ms: base_backoff_ms.max(50),
            model_fallbacks: HashMap::new(),
            failover_announce: None,
        }
    }

    /// Set per-model fallback chains.
    pub fn with_model_fallbacks(mut self, fallbacks: HashMap<String, Vec<String>>) -> Self {
        self.model_fallbacks = fallbacks;
        self
    }

    /// Announce, through `announce`, a reply that came from a provider other
    /// than the first in the chain. Retries and model failovers on the primary
    /// are not announced: the primary still answered.
    pub fn with_failover_announce(mut self, announce: FailoverCallback) -> Self {
        self.failover_announce = Some(announce);
        self
    }

    /// Fire the failover announcement for a reply from the entry at
    /// `answered_index`, when that entry is not the primary (`providers[0]`).
    fn announce_if_failover(&self, answered_index: usize, answered: &str) {
        let Some(announce) = self.failover_announce.as_ref() else {
            return;
        };
        if answered_index == 0 {
            return;
        }
        if let Some((primary, _)) = self.providers.first() {
            // The ids can be `custom:` endpoints with userinfo or a query;
            // the notice is printed, so strip them as the logs do.
            let primary = without_userinfo_and_query(primary);
            let answered = without_userinfo_and_query(answered);
            announce(&primary, &answered);
        }
    }

    /// Build the list of models to try: [original, fallback1, fallback2, ...]
    fn model_chain<'a>(&'a self, model: &'a str) -> Vec<&'a str> {
        let mut chain = vec![model];
        if let Some(fallbacks) = self.model_fallbacks.get(model) {
            chain.extend(fallbacks.iter().map(|s| s.as_str()));
        }
        chain
    }

    /// Compute backoff duration, respecting Retry-After if present.
    fn compute_backoff(&self, base: u64, err: &anyhow::Error) -> u64 {
        if let Some(retry_after) = parse_retry_after_ms(err) {
            // Use Retry-After but cap at 30s to avoid indefinite waits
            retry_after.min(30_000).max(base)
        } else {
            base
        }
    }
}

#[async_trait]
impl Provider for ReliableProvider {
    /// The first provider in the chain that has a concrete type to show.
    ///
    /// The chain holds the providers the factory built; a test that wants
    /// one of them reaches it through here.
    #[cfg(test)]
    fn test_as_any(&self) -> Option<&dyn std::any::Any> {
        self.providers
            .iter()
            .find_map(|(_, provider)| provider.test_as_any())
    }

    async fn warmup(&self) -> anyhow::Result<()> {
        for (name, provider) in &self.providers {
            tracing::info!(
                provider = %without_userinfo_and_query(name),
                "Warming up provider connection pool"
            );
            if provider.warmup().await.is_err() {
                tracing::warn!(provider = %without_userinfo_and_query(name), "Warmup failed (non-fatal)");
            }
        }
        Ok(())
    }

    async fn chat_with_system(
        &self,
        system_prompt: Option<&str>,
        message: &str,
        model: &str,
        temperature: f64,
    ) -> anyhow::Result<String> {
        let models = self.model_chain(model);
        let mut failures = Vec::new();
        // The first local refusal the chain produced, kept aside so the turn
        // fails with it instead of with the aggregate below.
        let mut refusal: Option<(anyhow::Error, String)> = None;
        // The first provider that rejected the credential, kept for the same
        // reason when no refusal settled the turn.
        let mut auth_failure: Option<ProviderAuthError> = None;

        // Outer: model fallback chain. Middle: provider priority. Inner: retries.
        // Each iteration: attempt one (provider, model) call. On success, return
        // immediately. On non-retryable error, break to next provider. On
        // retryable error, sleep with exponential backoff and retry.
        for current_model in &models {
            for (provider_index, (provider_name, provider)) in self.providers.iter().enumerate() {
                let mut backoff_ms = self.base_backoff_ms;

                for attempt in 0..=self.max_retries {
                    match provider
                        .chat_with_system(system_prompt, message, current_model, temperature)
                        .await
                    {
                        Ok(resp) => {
                            if attempt > 0 || *current_model != model {
                                tracing::info!(
                                    provider = %without_userinfo_and_query(provider_name),
                                    model = *current_model,
                                    attempt,
                                    original_model = model,
                                    "Provider recovered (failover/retry)"
                                );
                            }
                            self.announce_if_failover(provider_index, provider_name);
                            return Ok(resp);
                        }
                        Err(e) => {
                            let non_retryable_rate_limit = is_non_retryable_rate_limit(&e);
                            let non_retryable = is_non_retryable(&e) || non_retryable_rate_limit;
                            let rate_limited = is_rate_limited(&e);
                            let failure_reason = failure_reason(rate_limited, non_retryable);
                            let error_detail = compact_error_detail(&e);
                            // Read before the error is moved into the refusal
                            // slot below.
                            let context_window_exceeded = is_context_window_exceeded(&e);

                            push_failure(
                                &mut failures,
                                provider_name,
                                current_model,
                                attempt + 1,
                                self.max_retries + 1,
                                failure_reason,
                                &error_detail,
                            );

                            if non_retryable {
                                tracing::warn!(
                                    provider = %without_userinfo_and_query(provider_name),
                                    model = *current_model,
                                    error = %error_detail,
                                    "Non-retryable error, moving on"
                                );

                                if context_window_exceeded {
                                    anyhow::bail!(
                                        "Request exceeds model context window; retries and fallbacks were skipped. Attempts:\n{}",
                                        failures.join("\n")
                                    );
                                }

                                keep_first_auth_failure(&mut auth_failure, provider_name, &e);
                                keep_first_refusal(&mut refusal, e);
                                break;
                            }

                            if attempt < self.max_retries {
                                let wait = self.compute_backoff(backoff_ms, &e);
                                tracing::warn!(
                                    provider = %without_userinfo_and_query(provider_name),
                                    model = *current_model,
                                    attempt = attempt + 1,
                                    backoff_ms = wait,
                                    reason = failure_reason,
                                    error = %error_detail,
                                    "Provider call failed, retrying"
                                );
                                tokio::time::sleep(Duration::from_millis(wait)).await;
                                backoff_ms = (backoff_ms.saturating_mul(2)).min(10_000);
                            }
                        }
                    }
                }

                tracing::warn!(
                    provider = %without_userinfo_and_query(provider_name),
                    model = *current_model,
                    "Exhausted retries, trying next provider/model"
                );
            }

            if *current_model != model {
                tracing::warn!(
                    original_model = model,
                    fallback_model = *current_model,
                    "Model fallback exhausted all providers, trying next fallback model"
                );
            }
        }

        // A local refusal is the answer, not the aggregate: the sentence the
        // provider wrote names what to configure, and the aggregate would bury
        // it under every other attempt. The typed cause stays in the chain.
        if let Some((cause, detail)) = refusal {
            return Err(cause.context(detail));
        }

        Err(exhausted(&failures, auth_failure))
    }

    async fn chat_with_history(
        &self,
        messages: &[ChatMessage],
        model: &str,
        temperature: f64,
    ) -> anyhow::Result<String> {
        let models = self.model_chain(model);
        let mut failures = Vec::new();
        // The first local refusal the chain produced, kept aside so the turn
        // fails with it instead of with the aggregate below.
        let mut refusal: Option<(anyhow::Error, String)> = None;
        // The first provider that rejected the credential, kept for the same
        // reason when no refusal settled the turn.
        let mut auth_failure: Option<ProviderAuthError> = None;

        for current_model in &models {
            for (provider_index, (provider_name, provider)) in self.providers.iter().enumerate() {
                let mut backoff_ms = self.base_backoff_ms;

                for attempt in 0..=self.max_retries {
                    match provider
                        .chat_with_history(messages, current_model, temperature)
                        .await
                    {
                        Ok(resp) => {
                            if attempt > 0 || *current_model != model {
                                tracing::info!(
                                    provider = %without_userinfo_and_query(provider_name),
                                    model = *current_model,
                                    attempt,
                                    original_model = model,
                                    "Provider recovered (failover/retry)"
                                );
                            }
                            self.announce_if_failover(provider_index, provider_name);
                            return Ok(resp);
                        }
                        Err(e) => {
                            let non_retryable_rate_limit = is_non_retryable_rate_limit(&e);
                            let non_retryable = is_non_retryable(&e) || non_retryable_rate_limit;
                            let rate_limited = is_rate_limited(&e);
                            let failure_reason = failure_reason(rate_limited, non_retryable);
                            let error_detail = compact_error_detail(&e);
                            // Read before the error is moved into the refusal
                            // slot below.
                            let context_window_exceeded = is_context_window_exceeded(&e);

                            push_failure(
                                &mut failures,
                                provider_name,
                                current_model,
                                attempt + 1,
                                self.max_retries + 1,
                                failure_reason,
                                &error_detail,
                            );

                            if non_retryable {
                                tracing::warn!(
                                    provider = %without_userinfo_and_query(provider_name),
                                    model = *current_model,
                                    error = %error_detail,
                                    "Non-retryable error, moving on"
                                );

                                if context_window_exceeded {
                                    anyhow::bail!(
                                        "Request exceeds model context window; retries and fallbacks were skipped. Attempts:\n{}",
                                        failures.join("\n")
                                    );
                                }

                                keep_first_auth_failure(&mut auth_failure, provider_name, &e);
                                keep_first_refusal(&mut refusal, e);
                                break;
                            }

                            if attempt < self.max_retries {
                                let wait = self.compute_backoff(backoff_ms, &e);
                                tracing::warn!(
                                    provider = %without_userinfo_and_query(provider_name),
                                    model = *current_model,
                                    attempt = attempt + 1,
                                    backoff_ms = wait,
                                    reason = failure_reason,
                                    error = %error_detail,
                                    "Provider call failed, retrying"
                                );
                                tokio::time::sleep(Duration::from_millis(wait)).await;
                                backoff_ms = (backoff_ms.saturating_mul(2)).min(10_000);
                            }
                        }
                    }
                }

                tracing::warn!(
                    provider = %without_userinfo_and_query(provider_name),
                    model = *current_model,
                    "Exhausted retries, trying next provider/model"
                );
            }
        }

        // A local refusal is the answer, not the aggregate: the sentence the
        // provider wrote names what to configure, and the aggregate would bury
        // it under every other attempt. The typed cause stays in the chain.
        if let Some((cause, detail)) = refusal {
            return Err(cause.context(detail));
        }

        Err(exhausted(&failures, auth_failure))
    }

    async fn chat(
        &self,
        request: ChatRequest<'_>,
        model: &str,
        temperature: f64,
    ) -> anyhow::Result<ChatResponse> {
        let models = self.model_chain(model);
        let mut failures = Vec::new();
        // The first local refusal the chain produced, kept aside so the turn
        // fails with it instead of with the aggregate below.
        let mut refusal: Option<(anyhow::Error, String)> = None;
        // The first provider that rejected the credential, kept for the same
        // reason when no refusal settled the turn.
        let mut auth_failure: Option<ProviderAuthError> = None;

        for current_model in &models {
            for (provider_index, (provider_name, provider)) in self.providers.iter().enumerate() {
                let mut backoff_ms = self.base_backoff_ms;

                for attempt in 0..=self.max_retries {
                    let req = ChatRequest {
                        messages: request.messages,
                        tools: request.tools,
                    };
                    match provider.chat(req, current_model, temperature).await {
                        Ok(resp) => {
                            if attempt > 0 || *current_model != model {
                                tracing::info!(
                                    provider = %without_userinfo_and_query(provider_name),
                                    model = *current_model,
                                    attempt,
                                    original_model = model,
                                    "Provider recovered (failover/retry)"
                                );
                            }
                            self.announce_if_failover(provider_index, provider_name);
                            return Ok(resp);
                        }
                        Err(e) => {
                            let non_retryable_rate_limit = is_non_retryable_rate_limit(&e);
                            let non_retryable = is_non_retryable(&e) || non_retryable_rate_limit;
                            let rate_limited = is_rate_limited(&e);
                            let failure_reason = failure_reason(rate_limited, non_retryable);
                            let error_detail = compact_error_detail(&e);
                            // Read before the error is moved into the refusal
                            // slot below.
                            let context_window_exceeded = is_context_window_exceeded(&e);

                            push_failure(
                                &mut failures,
                                provider_name,
                                current_model,
                                attempt + 1,
                                self.max_retries + 1,
                                failure_reason,
                                &error_detail,
                            );

                            if non_retryable {
                                tracing::warn!(
                                    provider = %without_userinfo_and_query(provider_name),
                                    model = *current_model,
                                    error = %error_detail,
                                    "Non-retryable error, moving on"
                                );

                                if context_window_exceeded {
                                    anyhow::bail!(
                                        "Request exceeds model context window; retries and fallbacks were skipped. Attempts:\n{}",
                                        failures.join("\n")
                                    );
                                }

                                keep_first_auth_failure(&mut auth_failure, provider_name, &e);
                                keep_first_refusal(&mut refusal, e);
                                break;
                            }

                            if attempt < self.max_retries {
                                let wait = self.compute_backoff(backoff_ms, &e);
                                tracing::warn!(
                                    provider = %without_userinfo_and_query(provider_name),
                                    model = *current_model,
                                    attempt = attempt + 1,
                                    backoff_ms = wait,
                                    reason = failure_reason,
                                    error = %error_detail,
                                    "Provider call failed, retrying"
                                );
                                tokio::time::sleep(Duration::from_millis(wait)).await;
                                backoff_ms = (backoff_ms.saturating_mul(2)).min(10_000);
                            }
                        }
                    }
                }

                tracing::warn!(
                    provider = %without_userinfo_and_query(provider_name),
                    model = *current_model,
                    "Exhausted retries, trying next provider/model"
                );
            }
        }

        // A local refusal is the answer, not the aggregate: the sentence the
        // provider wrote names what to configure, and the aggregate would bury
        // it under every other attempt. The typed cause stays in the chain.
        if let Some((cause, detail)) = refusal {
            return Err(cause.context(detail));
        }

        Err(exhausted(&failures, auth_failure))
    }

    fn supports_native_tools(&self) -> bool {
        self.providers
            .first()
            .map(|(_, p)| p.supports_native_tools())
            .unwrap_or(false)
    }

    /// Streaming pass-through. The trait default for `chat_stream` calls
    /// `chat()` and emits one big chunk — which kills real streaming for
    /// the TUI. Delegate to the first provider's own `chat_stream` so SSE
    /// deltas reach the caller token-by-token. Retry/fallback is skipped
    /// here to keep streaming linear; if the streaming call fails, we fall
    /// back to the non-streaming `chat()` (which has full retry/fallback).
    /// If the primary already streamed partial deltas before failing, the
    /// fallback's full text is NOT re-emitted on `text_tx` — the caller has
    /// already displayed those deltas, and re-sending the whole response
    /// would duplicate it. The returned `ChatResponse` always carries the
    /// complete text either way.
    async fn chat_stream(
        &self,
        request: ChatRequest<'_>,
        model: &str,
        temperature: f64,
        text_tx: tokio::sync::mpsc::Sender<String>,
    ) -> anyhow::Result<ChatResponse> {
        let emitted = Arc::new(AtomicBool::new(false));
        if let Some((_, provider)) = self.providers.first() {
            if provider.supports_streaming() {
                // Relay the primary's deltas through an intermediate channel so
                // we can observe whether anything was actually forwarded before
                // deciding whether to re-emit on fallback below.
                let (relay_tx, mut relay_rx) = tokio::sync::mpsc::channel::<String>(64);
                let real_tx = text_tx.clone();
                let emitted_c = emitted.clone();
                let pump = tokio::spawn(async move {
                    while let Some(s) = relay_rx.recv().await {
                        emitted_c.store(true, Ordering::SeqCst);
                        if real_tx.send(s).await.is_err() {
                            break;
                        }
                    }
                });
                let req = ChatRequest {
                    messages: request.messages,
                    tools: request.tools,
                };
                let result = provider
                    .chat_stream(req, model, temperature, relay_tx)
                    .await;
                // `relay_tx` was moved into the call above, so it's fully
                // dropped once `chat_stream` returns; that ends the pump's
                // `recv()` loop and lets `pump.await` complete.
                let _ = pump.await;
                match result {
                    Ok(resp) => return Ok(resp),
                    Err(e) => {
                        tracing::warn!(
                            error = %e,
                            "chat_stream failed, falling back to non-streaming chat"
                        );
                    }
                }
            }
        }
        // Fallback: non-streaming chat with full retry/fallback machinery.
        let req = ChatRequest {
            messages: request.messages,
            tools: request.tools,
        };
        let response = self.chat(req, model, temperature).await?;
        if !emitted.load(Ordering::SeqCst) {
            if let Some(text) = response.text.as_deref() {
                if !text.is_empty() {
                    let _ = text_tx.send(text.to_string()).await;
                }
            }
        }
        Ok(response)
    }

    fn supports_vision(&self) -> bool {
        // Report the PRIMARY (first) provider's capability — the member that
        // serves the request in the common case, since failover only engages on
        // a primary error. An earlier `all()` wrongly refused images for a mixed
        // pool (a vision primary + a text-only fallback) even while the primary
        // was up; `any()` wrongly claimed vision when only a fallback had it.
        // Mirrors `supports_native_tools` (and `chat_stream`), which key off the
        // primary. (Skipping non-vision members per-request during an image
        // failover would additionally cover the narrow primary-down case, but
        // that's a larger cross-method change.)
        self.providers
            .first()
            .map(|(_, provider)| provider.supports_vision())
            .unwrap_or(false)
    }

    async fn chat_with_tools(
        &self,
        messages: &[ChatMessage],
        tools: &[serde_json::Value],
        model: &str,
        temperature: f64,
    ) -> anyhow::Result<ChatResponse> {
        let models = self.model_chain(model);
        let mut failures = Vec::new();
        // The first local refusal the chain produced, kept aside so the turn
        // fails with it instead of with the aggregate below.
        let mut refusal: Option<(anyhow::Error, String)> = None;
        // The first provider that rejected the credential, kept for the same
        // reason when no refusal settled the turn.
        let mut auth_failure: Option<ProviderAuthError> = None;

        for current_model in &models {
            for (provider_index, (provider_name, provider)) in self.providers.iter().enumerate() {
                let mut backoff_ms = self.base_backoff_ms;

                for attempt in 0..=self.max_retries {
                    match provider
                        .chat_with_tools(messages, tools, current_model, temperature)
                        .await
                    {
                        Ok(resp) => {
                            if attempt > 0 || *current_model != model {
                                tracing::info!(
                                    provider = %without_userinfo_and_query(provider_name),
                                    model = *current_model,
                                    attempt,
                                    original_model = model,
                                    "Provider recovered (failover/retry)"
                                );
                            }
                            self.announce_if_failover(provider_index, provider_name);
                            return Ok(resp);
                        }
                        Err(e) => {
                            let non_retryable_rate_limit = is_non_retryable_rate_limit(&e);
                            let non_retryable = is_non_retryable(&e) || non_retryable_rate_limit;
                            let rate_limited = is_rate_limited(&e);
                            let failure_reason = failure_reason(rate_limited, non_retryable);
                            let error_detail = compact_error_detail(&e);
                            // Read before the error is moved into the refusal
                            // slot below.
                            let context_window_exceeded = is_context_window_exceeded(&e);

                            push_failure(
                                &mut failures,
                                provider_name,
                                current_model,
                                attempt + 1,
                                self.max_retries + 1,
                                failure_reason,
                                &error_detail,
                            );

                            if non_retryable {
                                tracing::warn!(
                                    provider = %without_userinfo_and_query(provider_name),
                                    model = *current_model,
                                    error = %error_detail,
                                    "Non-retryable error, moving on"
                                );

                                if context_window_exceeded {
                                    anyhow::bail!(
                                        "Request exceeds model context window; retries and fallbacks were skipped. Attempts:\n{}",
                                        failures.join("\n")
                                    );
                                }

                                keep_first_auth_failure(&mut auth_failure, provider_name, &e);
                                keep_first_refusal(&mut refusal, e);
                                break;
                            }

                            if attempt < self.max_retries {
                                let wait = self.compute_backoff(backoff_ms, &e);
                                tracing::warn!(
                                    provider = %without_userinfo_and_query(provider_name),
                                    model = *current_model,
                                    attempt = attempt + 1,
                                    backoff_ms = wait,
                                    reason = failure_reason,
                                    error = %error_detail,
                                    "Provider call failed, retrying"
                                );
                                tokio::time::sleep(Duration::from_millis(wait)).await;
                                backoff_ms = (backoff_ms.saturating_mul(2)).min(10_000);
                            }
                        }
                    }
                }

                tracing::warn!(
                    provider = %without_userinfo_and_query(provider_name),
                    model = *current_model,
                    "Exhausted retries, trying next provider/model"
                );
            }
        }

        // A local refusal is the answer, not the aggregate: the sentence the
        // provider wrote names what to configure, and the aggregate would bury
        // it under every other attempt. The typed cause stays in the chain.
        if let Some((cause, detail)) = refusal {
            return Err(cause.context(detail));
        }

        Err(exhausted(&failures, auth_failure))
    }

    fn supports_streaming(&self) -> bool {
        self.providers.iter().any(|(_, p)| p.supports_streaming())
    }

    fn stream_chat_with_system(
        &self,
        system_prompt: Option<&str>,
        message: &str,
        model: &str,
        temperature: f64,
        options: StreamOptions,
    ) -> stream::BoxStream<'static, StreamResult<StreamChunk>> {
        // Try each provider/model combination for streaming
        // For streaming, we use the first provider that supports it and has streaming enabled
        for (provider_name, provider) in &self.providers {
            if !provider.supports_streaming() || !options.enabled {
                continue;
            }

            // Clone provider data for the stream
            let provider_clone = provider_name.clone();

            // Try the first model in the chain for streaming
            let current_model = match self.model_chain(model).first() {
                Some(m) => m.to_string(),
                None => model.to_string(),
            };

            // For streaming, we attempt once and propagate errors
            // The caller can retry the entire request if needed
            let stream = provider.stream_chat_with_system(
                system_prompt,
                message,
                &current_model,
                temperature,
                options,
            );

            // Use a channel to bridge the stream with logging
            let (tx, rx) = tokio::sync::mpsc::channel::<StreamResult<StreamChunk>>(100);

            tokio::spawn(async move {
                let mut stream = stream;
                while let Some(chunk) = stream.next().await {
                    if let Err(ref e) = chunk {
                        tracing::warn!(
                            provider = %without_userinfo_and_query(&provider_clone),
                            model = current_model,
                            "Streaming error: {e}"
                        );
                    }
                    if tx.send(chunk).await.is_err() {
                        break; // Receiver dropped
                    }
                }
            });

            // Convert channel receiver to stream
            return stream::unfold(rx, |mut rx| async move {
                rx.recv().await.map(|chunk| (chunk, rx))
            })
            .boxed();
        }

        // No streaming support available
        stream::once(async move {
            Err(super::traits::StreamError::Provider(
                "No provider supports streaming".to_string(),
            ))
        })
        .boxed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::gemini_error::GeminiAuthError;
    use crate::providers::local_refusal::LocalRefusal;
    // `AtomicUsize` is test-only since the key-rotation counter was removed.
    use std::sync::atomic::AtomicUsize;
    use std::sync::Arc;

    struct MockProvider {
        calls: Arc<AtomicUsize>,
        fail_until_attempt: usize,
        response: &'static str,
        error: &'static str,
    }

    #[async_trait]
    impl Provider for MockProvider {
        async fn chat_with_system(
            &self,
            _system_prompt: Option<&str>,
            _message: &str,
            _model: &str,
            _temperature: f64,
        ) -> anyhow::Result<String> {
            let attempt = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
            if attempt <= self.fail_until_attempt {
                anyhow::bail!(self.error);
            }
            Ok(self.response.to_string())
        }

        async fn chat_with_history(
            &self,
            _messages: &[ChatMessage],
            _model: &str,
            _temperature: f64,
        ) -> anyhow::Result<String> {
            let attempt = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
            if attempt <= self.fail_until_attempt {
                anyhow::bail!(self.error);
            }
            Ok(self.response.to_string())
        }
    }

    /// A provider that counts the calls it receives and answers with the
    /// refusal the real Gemini provider produced.
    ///
    /// The refusal is the one the FACTORY-built provider produced, taken at
    /// the provider's own decision point, so the error the wrapper sees is
    /// the real one and not a sentence this test wrote. A double that
    /// FABRICATED the refusal would prove only that the wrapper recognises a
    /// type it was handed.
    ///
    /// It never sends: the request is built by the provider's seam and the
    /// refusal is handed back, so no test in this file can reach Google — not
    /// even if the refusal logic were removed.
    struct CallCounter {
        calls: Arc<AtomicUsize>,
        refusal: GeminiAuthError,
    }

    #[async_trait]
    impl Provider for CallCounter {
        async fn chat_with_system(
            &self,
            _system_prompt: Option<&str>,
            _message: &str,
            _model: &str,
            _temperature: f64,
        ) -> anyhow::Result<String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Err(self.refusal.clone().into())
        }
    }

    /// A provider that counts the calls it receives and answers each with a
    /// local refusal it holds as a value.
    ///
    /// It has no send path, so no test using it can reach a network.
    struct LocalRefusalCounter {
        calls: Arc<AtomicUsize>,
        refusal: LocalRefusal,
    }

    #[async_trait]
    impl Provider for LocalRefusalCounter {
        async fn chat_with_system(
            &self,
            _system_prompt: Option<&str>,
            _message: &str,
            _model: &str,
            _temperature: f64,
        ) -> anyhow::Result<String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Err(self.refusal.clone().into())
        }
    }

    /// The refusal the FACTORY-built Gemini provider produces, as a type.
    ///
    /// The provider is the one the factory builds — the same one the gateway
    /// uses — and the error is the one it produces for a request it refuses.
    /// The refusal comes back as the typed error it is, so a test can prove
    /// that the type survives the provider boundary and reaches the retry
    /// wrapper, instead of reading the message for a hint.
    fn factory_built_gemini_refusal(
        gemini: &crate::providers::gemini::GeminiProvider,
    ) -> anyhow::Result<GeminiAuthError> {
        let error = gemini
            .build_request_for_test("gemini-2.0-flash")
            .expect_err("the request must be refused");
        error
            .chain()
            .find_map(|cause| cause.downcast_ref::<GeminiAuthError>().cloned())
            .ok_or_else(|| anyhow::anyhow!("the refusal must be a typed error: {error:?}"))
    }

    /// Mock with a configurable vision capability.
    struct VisionMock(bool);

    #[async_trait]
    impl Provider for VisionMock {
        async fn chat_with_system(
            &self,
            _system_prompt: Option<&str>,
            _message: &str,
            _model: &str,
            _temperature: f64,
        ) -> anyhow::Result<String> {
            Ok(String::new())
        }

        async fn chat_with_history(
            &self,
            _messages: &[ChatMessage],
            _model: &str,
            _temperature: f64,
        ) -> anyhow::Result<String> {
            Ok(String::new())
        }

        fn supports_vision(&self) -> bool {
            self.0
        }
    }

    #[test]
    fn supports_vision_reflects_the_primary_provider() {
        // A vision PRIMARY supports vision even alongside a text-only fallback:
        // the primary serves the request, and failover to the text fallback only
        // engages on a primary error. Regression guard — an earlier `all()`
        // wrongly refused images for this common config.
        let vision_primary = ReliableProvider::new(
            vec![
                (
                    "vision".into(),
                    Box::new(VisionMock(true)) as Box<dyn Provider>,
                ),
                ("text-fallback".into(), Box::new(VisionMock(false))),
            ],
            1,
            1,
        );
        assert!(
            vision_primary.supports_vision(),
            "a vision primary supports vision even with a text-only fallback"
        );
        // A text-only PRIMARY does not (it can't serve images).
        let text_primary = ReliableProvider::new(
            vec![
                (
                    "text".into(),
                    Box::new(VisionMock(false)) as Box<dyn Provider>,
                ),
                ("vision-fallback".into(), Box::new(VisionMock(true))),
            ],
            1,
            1,
        );
        assert!(!text_primary.supports_vision());
    }

    /// Mock that records which model was used for each call.
    struct ModelAwareMock {
        calls: Arc<AtomicUsize>,
        models_seen: parking_lot::Mutex<Vec<String>>,
        fail_models: Vec<&'static str>,
        response: &'static str,
    }

    #[async_trait]
    impl Provider for ModelAwareMock {
        async fn chat_with_system(
            &self,
            _system_prompt: Option<&str>,
            _message: &str,
            model: &str,
            _temperature: f64,
        ) -> anyhow::Result<String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.models_seen.lock().push(model.to_string());
            if self.fail_models.contains(&model) {
                anyhow::bail!("500 model {} unavailable", model);
            }
            Ok(self.response.to_string())
        }
    }

    // ── Existing tests (preserved) ──

    #[tokio::test]
    async fn succeeds_without_retry() {
        let calls = Arc::new(AtomicUsize::new(0));
        let provider = ReliableProvider::new(
            vec![(
                "primary".into(),
                Box::new(MockProvider {
                    calls: Arc::clone(&calls),
                    fail_until_attempt: 0,
                    response: "ok",
                    error: "boom",
                }),
            )],
            2,
            1,
        );

        let result = provider.simple_chat("hello", "test", 0.0).await.unwrap();
        assert_eq!(result, "ok");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn retries_then_recovers() {
        let calls = Arc::new(AtomicUsize::new(0));
        let provider = ReliableProvider::new(
            vec![(
                "primary".into(),
                Box::new(MockProvider {
                    calls: Arc::clone(&calls),
                    fail_until_attempt: 1,
                    response: "recovered",
                    error: "temporary",
                }),
            )],
            2,
            1,
        );

        let result = provider.simple_chat("hello", "test", 0.0).await.unwrap();
        assert_eq!(result, "recovered");
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn falls_back_after_retries_exhausted() {
        let primary_calls = Arc::new(AtomicUsize::new(0));
        let fallback_calls = Arc::new(AtomicUsize::new(0));

        let provider = ReliableProvider::new(
            vec![
                (
                    "primary".into(),
                    Box::new(MockProvider {
                        calls: Arc::clone(&primary_calls),
                        fail_until_attempt: usize::MAX,
                        response: "never",
                        error: "primary down",
                    }),
                ),
                (
                    "fallback".into(),
                    Box::new(MockProvider {
                        calls: Arc::clone(&fallback_calls),
                        fail_until_attempt: 0,
                        response: "from fallback",
                        error: "fallback down",
                    }),
                ),
            ],
            1,
            1,
        );

        let result = provider.simple_chat("hello", "test", 0.0).await.unwrap();
        assert_eq!(result, "from fallback");
        assert_eq!(primary_calls.load(Ordering::SeqCst), 2);
        assert_eq!(fallback_calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn returns_aggregated_error_when_all_providers_fail() {
        let provider = ReliableProvider::new(
            vec![
                (
                    "p1".into(),
                    Box::new(MockProvider {
                        calls: Arc::new(AtomicUsize::new(0)),
                        fail_until_attempt: usize::MAX,
                        response: "never",
                        error: "p1 error",
                    }),
                ),
                (
                    "p2".into(),
                    Box::new(MockProvider {
                        calls: Arc::new(AtomicUsize::new(0)),
                        fail_until_attempt: usize::MAX,
                        response: "never",
                        error: "p2 error",
                    }),
                ),
            ],
            0,
            1,
        );

        let err = provider
            .simple_chat("hello", "test", 0.0)
            .await
            .expect_err("all providers should fail");
        let msg = err.to_string();
        assert!(msg.contains("All providers/models failed"));
        assert!(msg.contains("provider=p1 model=test"));
        assert!(msg.contains("provider=p2 model=test"));
        assert!(msg.contains("error=p1 error"));
        assert!(msg.contains("error=p2 error"));
        assert!(msg.contains("retryable"));
    }

    #[test]
    fn non_retryable_detects_common_patterns() {
        assert!(is_non_retryable(&anyhow::anyhow!("400 Bad Request")));
        assert!(is_non_retryable(&anyhow::anyhow!("401 Unauthorized")));
        assert!(is_non_retryable(&anyhow::anyhow!("403 Forbidden")));
        assert!(is_non_retryable(&anyhow::anyhow!("404 Not Found")));
        assert!(is_non_retryable(&anyhow::anyhow!(
            "invalid api key provided"
        )));
        assert!(is_non_retryable(&anyhow::anyhow!("authentication failed")));
        assert!(is_non_retryable(&anyhow::anyhow!(
            "model glm-4.7 not found"
        )));
        assert!(is_non_retryable(&anyhow::anyhow!(
            "unsupported model: glm-4.7"
        )));
        assert!(!is_non_retryable(&anyhow::anyhow!("429 Too Many Requests")));
        assert!(!is_non_retryable(&anyhow::anyhow!("408 Request Timeout")));
        assert!(!is_non_retryable(&anyhow::anyhow!(
            "500 Internal Server Error"
        )));
        assert!(!is_non_retryable(&anyhow::anyhow!("502 Bad Gateway")));
        assert!(!is_non_retryable(&anyhow::anyhow!("timeout")));
        assert!(!is_non_retryable(&anyhow::anyhow!("connection reset")));
        assert!(!is_non_retryable(&anyhow::anyhow!(
            "model overloaded, try again later"
        )));
        assert!(is_non_retryable(&anyhow::anyhow!(
            "Your input exceeds the context window of this model."
        )));
    }

    #[tokio::test]
    async fn context_window_error_aborts_retries_and_model_fallbacks() {
        let calls = Arc::new(AtomicUsize::new(0));
        let mut model_fallbacks = std::collections::HashMap::new();
        model_fallbacks.insert(
            "gpt-5.3-codex".to_string(),
            vec!["gpt-5.2-codex".to_string()],
        );

        let provider = ReliableProvider::new(
            vec![(
                "openai".into(),
                Box::new(MockProvider {
                    calls: Arc::clone(&calls),
                    fail_until_attempt: usize::MAX,
                    response: "never",
                    error: "Your input exceeds the context window of this model. Please adjust your input and try again.",
                }),
            )],
            4,
            1,
        )
        .with_model_fallbacks(model_fallbacks);

        let err = provider
            .simple_chat("hello", "gpt-5.3-codex", 0.0)
            .await
            .expect_err("context window overflow should fail fast");
        let msg = err.to_string();

        assert!(msg.contains("context window"));
        assert!(msg.contains("skipped"));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn aggregated_error_marks_non_retryable_model_mismatch_with_details() {
        let calls = Arc::new(AtomicUsize::new(0));
        let provider = ReliableProvider::new(
            vec![(
                "custom".into(),
                Box::new(MockProvider {
                    calls: Arc::clone(&calls),
                    fail_until_attempt: usize::MAX,
                    response: "never",
                    error: "unsupported model: glm-4.7",
                }),
            )],
            3,
            1,
        );

        let err = provider
            .simple_chat("hello", "glm-4.7", 0.0)
            .await
            .expect_err("provider should fail");
        let msg = err.to_string();

        assert!(msg.contains("non_retryable"));
        assert!(msg.contains("error=unsupported model: glm-4.7"));
        // Non-retryable errors should not consume retry budget.
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn skips_retries_on_non_retryable_error() {
        let primary_calls = Arc::new(AtomicUsize::new(0));
        let fallback_calls = Arc::new(AtomicUsize::new(0));

        let provider = ReliableProvider::new(
            vec![
                (
                    "primary".into(),
                    Box::new(MockProvider {
                        calls: Arc::clone(&primary_calls),
                        fail_until_attempt: usize::MAX,
                        response: "never",
                        error: "401 Unauthorized",
                    }),
                ),
                (
                    "fallback".into(),
                    Box::new(MockProvider {
                        calls: Arc::clone(&fallback_calls),
                        fail_until_attempt: 0,
                        response: "from fallback",
                        error: "fallback err",
                    }),
                ),
            ],
            3,
            1,
        );

        let result = provider.simple_chat("hello", "test", 0.0).await.unwrap();
        assert_eq!(result, "from fallback");
        // Primary should have been called only once (no retries)
        assert_eq!(primary_calls.load(Ordering::SeqCst), 1);
        assert_eq!(fallback_calls.load(Ordering::SeqCst), 1);
    }

    /// Every refusal a provider decides locally, with the sentence it shows
    /// the operator. A retry cannot change any of them, so each fails the turn
    /// after one call even though the retry budget allows four.
    #[tokio::test]
    async fn a_local_refusal_is_not_retried() {
        let refusals = [
            (
                "anthropic",
                "Anthropic credentials not set. Set ANTHROPIC_API_KEY or store an API key in config.",
            ),
            (
                "ollama endpoint",
                "Model 'user_a:cloud' requested cloud routing, but Ollama endpoint is local. Configure api_url with a remote Ollama endpoint.",
            ),
            (
                "ollama key",
                "Model 'user_a:cloud' requested cloud routing, but no API key is configured. Set OLLAMA_API_KEY or config api_key.",
            ),
            (
                "bedrock",
                "AWS Bedrock credentials not set. Set AWS_ACCESS_KEY_ID and AWS_SECRET_ACCESS_KEY environment variables.",
            ),
        ];

        for (name, sentence) in refusals {
            let calls = Arc::new(AtomicUsize::new(0));
            let provider = ReliableProvider::new(
                vec![(
                    name.into(),
                    Box::new(LocalRefusalCounter {
                        calls: Arc::clone(&calls),
                        refusal: LocalRefusal::new(sentence),
                    }) as Box<dyn Provider>,
                )],
                3,
                1,
            );

            let error = provider
                .simple_chat("hello", "example-model", 0.0)
                .await
                .expect_err("a local refusal must fail the turn");
            assert!(error.to_string().contains(sentence), "{name}: {error}");
            assert_eq!(
                calls.load(Ordering::SeqCst),
                1,
                "{name}: a local refusal must not be retried"
            );
        }
    }

    /// A chain of one provider that refuses every request with `sentence`.
    fn refusing_provider(sentence: &str) -> ReliableProvider {
        ReliableProvider::new(
            vec![(
                "refusing".into(),
                Box::new(LocalRefusalCounter {
                    calls: Arc::new(AtomicUsize::new(0)),
                    refusal: LocalRefusal::new(sentence),
                }) as Box<dyn Provider>,
            )],
            3,
            1,
        )
    }

    /// The refusal must be the TOP of the failure — the sentence the provider
    /// wrote is the actionable part — and its type must still ride along in
    /// the chain, so the gateway can recognise it by type.
    fn assert_refusal(error: &anyhow::Error, sentence: &str, method: &str) {
        assert_eq!(error.to_string(), sentence, "{method}");
        assert!(
            error
                .chain()
                .any(|cause| cause.downcast_ref::<LocalRefusal>().is_some()),
            "{method}: the typed cause must stay in the chain"
        );
    }

    /// Every aggregate the wrapper offers must fail with the refusal itself,
    /// not with the wrapper's own aggregate ("All providers/models failed.
    /// Attempts: …"), which buries the sentence the operator needs under every
    /// other attempt.
    #[tokio::test]
    async fn a_local_refusal_is_the_top_level_failure_of_every_aggregate() {
        let sentence = crate::providers::removed_login::MINIMAX_REFUSAL;
        let messages = vec![ChatMessage::user("hello")];

        let error = refusing_provider(sentence)
            .chat_with_system(None, "hello", "example-model", 0.0)
            .await
            .expect_err("a local refusal must fail the turn");
        assert_refusal(&error, sentence, "chat_with_system");

        let error = refusing_provider(sentence)
            .chat_with_history(&messages, "example-model", 0.0)
            .await
            .expect_err("a local refusal must fail the turn");
        assert_refusal(&error, sentence, "chat_with_history");

        let error = refusing_provider(sentence)
            .chat(
                ChatRequest {
                    messages: &messages,
                    tools: None,
                },
                "example-model",
                0.0,
            )
            .await
            .expect_err("a local refusal must fail the turn");
        assert_refusal(&error, sentence, "chat");

        let error = refusing_provider(sentence)
            .chat_with_tools(&messages, &[], "example-model", 0.0)
            .await
            .expect_err("a local refusal must fail the turn");
        assert_refusal(&error, sentence, "chat_with_tools");
    }

    /// The type decides, not the wording: a refusal whose sentence looks like
    /// a transient failure is still final, and a plain error with the same
    /// sentence is still retried. A context layer added by a caller does not
    /// hide the type.
    #[test]
    fn a_local_refusal_is_recognised_by_type_not_wording() {
        let sentence = "upstream connection reset, try again";
        assert!(
            !is_non_retryable(&anyhow::anyhow!(sentence)),
            "the plain error must stay retryable"
        );
        assert!(is_non_retryable(&LocalRefusal::new(sentence).into()));
        assert!(is_non_retryable(
            &anyhow::Error::from(LocalRefusal::new(sentence)).context("while sending the turn")
        ));
    }

    /// The same for the "no credential" refusal.
    ///
    /// The sentence names no hint the retry wrapper looks for, so the TYPE is
    /// the only thing that can stop the retries — which is why the refusal
    /// has to be a type and not a wording.
    #[tokio::test]
    async fn a_refused_missing_gemini_credential_is_not_retried() {
        let _env = crate::test_env::ENV_LOCK.lock().await;
        let _scrub = crate::test_env::CredentialEnvScrub::new();

        let built = crate::providers::create_provider("gemini", None)
            .expect("a keyless Gemini provider must be built");
        let gemini = crate::providers::tests::gemini_provider_inside(built.as_ref())
            .expect("the factory builds the Gemini provider when there is no key");

        let refusal = factory_built_gemini_refusal(gemini)
            .expect("a missing Gemini credential must be refused with a typed error");
        assert!(matches!(refusal, GeminiAuthError::MissingCredential));

        let calls = Arc::new(AtomicUsize::new(0));
        let provider = ReliableProvider::new(
            vec![(
                "gemini".into(),
                Box::new(CallCounter {
                    calls: Arc::clone(&calls),
                    refusal,
                }) as Box<dyn Provider>,
            )],
            3,
            1,
        );

        let error = provider
            .simple_chat("hello", "gemini-2.0-flash", 0.0)
            .await
            .expect_err("a missing credential must fail the turn");
        assert!(
            error.to_string().contains("Gemini API key not found"),
            "{error}"
        );
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "a missing Gemini credential must not be retried"
        );
    }

    /// A provider that fails only at request time — the factory built it
    /// without a key, so the failure arrives here, one call in — must keep
    /// its missing-key TYPE through this wrapper. `exhausted` must return
    /// the recorded missing-key type, not its aggregate, or the gateway that
    /// answers by type reads the aggregate's text and answers 500.
    #[tokio::test]
    async fn a_request_time_missing_key_keeps_its_type_through_the_chain() {
        let messages = vec![ChatMessage::user("hello")];
        let chain = || {
            ReliableProvider::new(
                vec![(
                    "openrouter".into(),
                    Box::new(crate::providers::openrouter::OpenRouterProvider::new(None))
                        as Box<dyn Provider>,
                )],
                0,
                1,
            )
        };

        for (name, error) in [
            (
                "chat_with_system",
                chain()
                    .chat_with_system(None, "hello", "gpt-5", 0.0)
                    .await
                    .expect_err("an unkeyed provider must fail the turn"),
            ),
            (
                "chat_with_history",
                chain()
                    .chat_with_history(&messages, "gpt-5", 0.0)
                    .await
                    .expect_err("an unkeyed provider must fail the turn"),
            ),
            (
                "chat",
                chain()
                    .chat(
                        ChatRequest {
                            messages: &messages,
                            tools: None,
                        },
                        "gpt-5",
                        0.0,
                    )
                    .await
                    .expect_err("an unkeyed provider must fail the turn"),
            ),
        ] {
            assert!(
                !error.to_string().contains("All providers/models failed"),
                "{name}: the aggregate must not bury the missing key: {error}"
            );
            let missing = provider_key_missing(&error).unwrap_or_else(|| {
                panic!("{name}: the missing-key type must stay in the chain: {error:?}")
            });
            let sentence = missing.sentence();
            assert!(sentence.contains("openrouter"), "{name}: {sentence}");
            assert!(
                sentence.contains("OPENROUTER_API_KEY"),
                "{name}: {sentence}"
            );
        }
    }

    #[tokio::test]
    async fn chat_with_history_retries_then_recovers() {
        let calls = Arc::new(AtomicUsize::new(0));
        let provider = ReliableProvider::new(
            vec![(
                "primary".into(),
                Box::new(MockProvider {
                    calls: Arc::clone(&calls),
                    fail_until_attempt: 1,
                    response: "history ok",
                    error: "temporary",
                }),
            )],
            2,
            1,
        );

        let messages = vec![ChatMessage::system("system"), ChatMessage::user("hello")];
        let result = provider
            .chat_with_history(&messages, "test", 0.0)
            .await
            .unwrap();
        assert_eq!(result, "history ok");
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn chat_with_history_falls_back() {
        let primary_calls = Arc::new(AtomicUsize::new(0));
        let fallback_calls = Arc::new(AtomicUsize::new(0));

        let provider = ReliableProvider::new(
            vec![
                (
                    "primary".into(),
                    Box::new(MockProvider {
                        calls: Arc::clone(&primary_calls),
                        fail_until_attempt: usize::MAX,
                        response: "never",
                        error: "primary down",
                    }),
                ),
                (
                    "fallback".into(),
                    Box::new(MockProvider {
                        calls: Arc::clone(&fallback_calls),
                        fail_until_attempt: 0,
                        response: "fallback ok",
                        error: "fallback err",
                    }),
                ),
            ],
            1,
            1,
        );

        let messages = vec![ChatMessage::user("hello")];
        let result = provider
            .chat_with_history(&messages, "test", 0.0)
            .await
            .unwrap();
        assert_eq!(result, "fallback ok");
        assert_eq!(primary_calls.load(Ordering::SeqCst), 2);
        assert_eq!(fallback_calls.load(Ordering::SeqCst), 1);
    }

    // ── New tests: model failover ──

    #[tokio::test]
    async fn model_failover_tries_fallback_model() {
        let calls = Arc::new(AtomicUsize::new(0));
        let mock = Arc::new(ModelAwareMock {
            calls: Arc::clone(&calls),
            models_seen: parking_lot::Mutex::new(Vec::new()),
            fail_models: vec!["claude-opus"],
            response: "ok from sonnet",
        });

        let mut fallbacks = HashMap::new();
        fallbacks.insert("claude-opus".to_string(), vec!["claude-sonnet".to_string()]);

        let provider = ReliableProvider::new(
            vec![(
                "anthropic".into(),
                Box::new(mock.clone()) as Box<dyn Provider>,
            )],
            0, // no retries — force immediate model failover
            1,
        )
        .with_model_fallbacks(fallbacks);

        let result = provider
            .simple_chat("hello", "claude-opus", 0.0)
            .await
            .unwrap();
        assert_eq!(result, "ok from sonnet");

        let seen = mock.models_seen.lock();
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[0], "claude-opus");
        assert_eq!(seen[1], "claude-sonnet");
    }

    #[tokio::test]
    async fn model_failover_all_models_fail() {
        let calls = Arc::new(AtomicUsize::new(0));
        let mock = Arc::new(ModelAwareMock {
            calls: Arc::clone(&calls),
            models_seen: parking_lot::Mutex::new(Vec::new()),
            fail_models: vec!["model-a", "model-b", "model-c"],
            response: "never",
        });

        let mut fallbacks = HashMap::new();
        fallbacks.insert(
            "model-a".to_string(),
            vec!["model-b".to_string(), "model-c".to_string()],
        );

        let provider = ReliableProvider::new(
            vec![("p1".into(), Box::new(mock.clone()) as Box<dyn Provider>)],
            0,
            1,
        )
        .with_model_fallbacks(fallbacks);

        let err = provider
            .simple_chat("hello", "model-a", 0.0)
            .await
            .expect_err("all models should fail");
        assert!(err.to_string().contains("All providers/models failed"));

        let seen = mock.models_seen.lock();
        assert_eq!(seen.len(), 3);
    }

    #[tokio::test]
    async fn no_model_fallbacks_behaves_like_before() {
        let calls = Arc::new(AtomicUsize::new(0));
        let provider = ReliableProvider::new(
            vec![(
                "primary".into(),
                Box::new(MockProvider {
                    calls: Arc::clone(&calls),
                    fail_until_attempt: 0,
                    response: "ok",
                    error: "boom",
                }),
            )],
            2,
            1,
        );
        // No model_fallbacks set — should work exactly as before
        let result = provider.simple_chat("hello", "test", 0.0).await.unwrap();
        assert_eq!(result, "ok");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    // ── New tests: Retry-After parsing ──

    #[test]
    fn parse_retry_after_integer() {
        let err = anyhow::anyhow!("429 Too Many Requests, Retry-After: 5");
        assert_eq!(parse_retry_after_ms(&err), Some(5000));
    }

    #[test]
    fn parse_retry_after_float() {
        let err = anyhow::anyhow!("Rate limited. retry_after: 2.5 seconds");
        assert_eq!(parse_retry_after_ms(&err), Some(2500));
    }

    #[test]
    fn parse_retry_after_missing() {
        let err = anyhow::anyhow!("500 Internal Server Error");
        assert_eq!(parse_retry_after_ms(&err), None);
    }

    #[test]
    fn rate_limited_detection() {
        assert!(is_rate_limited(&anyhow::anyhow!("429 Too Many Requests")));
        assert!(is_rate_limited(&anyhow::anyhow!(
            "HTTP 429 rate limit exceeded"
        )));
        assert!(!is_rate_limited(&anyhow::anyhow!("401 Unauthorized")));
        assert!(!is_rate_limited(&anyhow::anyhow!(
            "500 Internal Server Error"
        )));
    }

    #[test]
    fn non_retryable_rate_limit_detects_plan_restricted_model() {
        let err = anyhow::anyhow!(
            "{}",
            "API error (429 Too Many Requests): {\"code\":1311,\"message\":\"the current account plan does not include glm-5\"}"
        );
        assert!(
            is_non_retryable_rate_limit(&err),
            "plan-restricted 429 should skip retries"
        );
    }

    #[test]
    fn non_retryable_rate_limit_detects_insufficient_balance() {
        let err = anyhow::anyhow!(
            "{}",
            "API error (429 Too Many Requests): {\"code\":1113,\"message\":\"insufficient balance\"}"
        );
        assert!(
            is_non_retryable_rate_limit(&err),
            "insufficient-balance 429 should skip retries"
        );
    }

    #[test]
    fn non_retryable_rate_limit_does_not_flag_generic_429() {
        let err = anyhow::anyhow!("429 Too Many Requests: rate limit exceeded");
        assert!(
            !is_non_retryable_rate_limit(&err),
            "generic rate-limit 429 should remain retryable"
        );
    }

    #[test]
    fn compute_backoff_uses_retry_after() {
        let provider = ReliableProvider::new(vec![], 0, 500);
        let err = anyhow::anyhow!("429 Retry-After: 3");
        assert_eq!(provider.compute_backoff(500, &err), 3000);
    }

    #[test]
    fn compute_backoff_caps_at_30s() {
        let provider = ReliableProvider::new(vec![], 0, 500);
        let err = anyhow::anyhow!("429 Retry-After: 120");
        assert_eq!(provider.compute_backoff(500, &err), 30_000);
    }

    #[test]
    fn compute_backoff_falls_back_to_base() {
        let provider = ReliableProvider::new(vec![], 0, 500);
        let err = anyhow::anyhow!("500 Server Error");
        assert_eq!(provider.compute_backoff(500, &err), 500);
    }

    // ── §2.1 API auth error (401/403) tests ──────────────────

    #[test]
    fn non_retryable_detects_401() {
        let err = anyhow::anyhow!("API error (401 Unauthorized): invalid api key");
        assert!(
            is_non_retryable(&err),
            "401 errors must be detected as non-retryable"
        );
    }

    #[test]
    fn non_retryable_detects_403() {
        let err = anyhow::anyhow!("API error (403 Forbidden): access denied");
        assert!(
            is_non_retryable(&err),
            "403 errors must be detected as non-retryable"
        );
    }

    #[test]
    fn non_retryable_detects_404() {
        let err = anyhow::anyhow!("API error (404 Not Found): model not found");
        assert!(
            is_non_retryable(&err),
            "404 errors must be detected as non-retryable"
        );
    }

    #[test]
    fn non_retryable_does_not_flag_429() {
        let err = anyhow::anyhow!("429 Too Many Requests");
        assert!(
            !is_non_retryable(&err),
            "429 must NOT be treated as non-retryable (it is retryable with backoff)"
        );
    }

    #[test]
    fn non_retryable_does_not_flag_408() {
        let err = anyhow::anyhow!("408 Request Timeout");
        assert!(
            !is_non_retryable(&err),
            "408 must NOT be treated as non-retryable (it is retryable)"
        );
    }

    #[test]
    fn non_retryable_does_not_flag_500() {
        let err = anyhow::anyhow!("500 Internal Server Error");
        assert!(
            !is_non_retryable(&err),
            "500 must NOT be treated as non-retryable (server errors are retryable)"
        );
    }

    #[test]
    fn non_retryable_does_not_flag_502() {
        let err = anyhow::anyhow!("502 Bad Gateway");
        assert!(
            !is_non_retryable(&err),
            "502 must NOT be treated as non-retryable"
        );
    }

    // ── §2.2 Rate limit Retry-After edge cases ───────────────

    #[test]
    fn parse_retry_after_zero() {
        let err = anyhow::anyhow!("429 Too Many Requests, Retry-After: 0");
        assert_eq!(
            parse_retry_after_ms(&err),
            Some(0),
            "Retry-After: 0 should parse as 0ms"
        );
    }

    #[test]
    fn parse_retry_after_with_underscore_separator() {
        let err = anyhow::anyhow!("rate limited, retry_after: 10");
        assert_eq!(
            parse_retry_after_ms(&err),
            Some(10_000),
            "retry_after with underscore must be parsed"
        );
    }

    #[test]
    fn parse_retry_after_space_separator() {
        let err = anyhow::anyhow!("Retry-After 7");
        assert_eq!(
            parse_retry_after_ms(&err),
            Some(7000),
            "Retry-After with space separator must be parsed"
        );
    }

    #[test]
    fn rate_limited_false_for_generic_error() {
        let err = anyhow::anyhow!("Connection refused");
        assert!(
            !is_rate_limited(&err),
            "generic errors must not be flagged as rate-limited"
        );
    }

    // ── §2.3 Malformed API response error classification ─────

    #[tokio::test]
    async fn non_retryable_skips_retries_for_401() {
        let calls = Arc::new(AtomicUsize::new(0));
        let provider = ReliableProvider::new(
            vec![(
                "primary".into(),
                Box::new(MockProvider {
                    calls: Arc::clone(&calls),
                    fail_until_attempt: usize::MAX,
                    response: "never",
                    error: "API error (401 Unauthorized): invalid key",
                }),
            )],
            5,
            1,
        );

        let result = provider.simple_chat("hello", "test", 0.0).await;
        assert!(result.is_err(), "401 should fail without retries");
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "must not retry on 401 — should be exactly 1 call"
        );
    }

    /// A wrapper whose only provider fails every call with `error`.
    fn failing_provider(error: &'static str) -> ReliableProvider {
        ReliableProvider::new(
            vec![(
                "primary".into(),
                Box::new(MockProvider {
                    calls: Arc::new(AtomicUsize::new(0)),
                    fail_until_attempt: usize::MAX,
                    response: "never",
                    error,
                }),
            )],
            1,
            1,
        )
    }

    /// The typed auth failure a failed turn carries, as `(provider, status)`
    /// read through its sentence.
    fn auth_sentence(error: &anyhow::Error) -> Option<String> {
        crate::providers::provider_auth_failure_sentence(error)
    }

    /// Every aggregate the wrapper offers must keep the provider that rejected
    /// the credential, by type, so a caller does not read the status from text.
    #[tokio::test]
    async fn a_provider_that_rejects_the_credential_fails_every_aggregate_with_a_typed_cause() {
        let messages = vec![ChatMessage::user("hello")];
        for (text, sentence) in [
            (
                "Custom API error (401 Unauthorized): {\"error\":\"bad key\"}",
                "provider primary rejected the credential (HTTP 401)",
            ),
            (
                "Custom API error (403 Forbidden): {\"error\":\"no access\"}",
                "provider primary rejected the credential (HTTP 403)",
            ),
        ] {
            let results = [
                (
                    "chat_with_system",
                    failing_provider(text)
                        .chat_with_system(None, "hello", "m", 0.0)
                        .await,
                ),
                (
                    "chat_with_history",
                    failing_provider(text)
                        .chat_with_history(&messages, "m", 0.0)
                        .await,
                ),
                (
                    "chat",
                    failing_provider(text)
                        .chat(
                            ChatRequest {
                                messages: &messages,
                                tools: None,
                            },
                            "m",
                            0.0,
                        )
                        .await
                        .map(|_| String::new()),
                ),
                (
                    "chat_with_tools",
                    failing_provider(text)
                        .chat_with_tools(&messages, &[], "m", 0.0)
                        .await
                        .map(|_| String::new()),
                ),
            ];
            for (method, result) in results {
                let error = result.expect_err("a rejected credential must fail the turn");
                assert_eq!(
                    auth_sentence(&error).as_deref(),
                    Some(sentence),
                    "{method}: {error:#}"
                );
                // The upstream body must not ride along in what the turn shows.
                assert!(
                    !error.to_string().contains("bad key")
                        && !error.to_string().contains("no access"),
                    "{method}: the text of the failure carries the upstream body: {error}"
                );
            }
        }
    }

    /// Only a 401 or a 403 is an authentication failure. A server error, or a
    /// request the provider found malformed, keeps the aggregate.
    #[tokio::test]
    async fn other_failures_keep_the_aggregate_and_no_auth_cause() {
        for text in [
            "API error (500 Internal Server Error): upstream down",
            "API error (400 Bad Request): unknown parameter",
            "API error (404 Not Found): no such model route",
        ] {
            let error = failing_provider(text)
                .chat_with_system(None, "hello", "m", 0.0)
                .await
                .expect_err("the provider fails");
            assert!(auth_sentence(&error).is_none(), "{text}: {error:#}");
            assert!(
                error.to_string().contains("All providers/models failed"),
                "{text}: {error}"
            );
        }
    }

    /// A refusal decided locally fails the turn with its own sentence, even when
    /// that sentence mentions a status. The error carries no auth failure.
    #[tokio::test]
    async fn a_local_refusal_is_returned_as_the_error_even_when_it_names_a_status() {
        let sentence = "Set the key first; the provider answers 401 without one.";

        let error = refusing_provider(sentence)
            .chat_with_system(None, "hello", "m", 0.0)
            .await
            .expect_err("a local refusal must fail the turn");

        assert!(auth_sentence(&error).is_none(), "{error:#}");
        assert_eq!(error.to_string(), sentence);
    }

    #[tokio::test]
    async fn non_retryable_rate_limit_skips_retries_for_plan_errors() {
        let calls = Arc::new(AtomicUsize::new(0));
        let provider = ReliableProvider::new(
            vec![(
                "primary".into(),
                Box::new(MockProvider {
                    calls: Arc::clone(&calls),
                    fail_until_attempt: usize::MAX,
                    response: "never",
                    error: "API error (429 Too Many Requests): {\"code\":1311,\"message\":\"plan does not include glm-5\"}",
                }),
            )],
            5,
            1,
        );

        let result = provider.simple_chat("hello", "test", 0.0).await;
        assert!(
            result.is_err(),
            "plan-restricted 429 should fail quickly without retrying"
        );
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "must not retry non-retryable 429 business errors"
        );
    }

    // ── Arc<ModelAwareMock> Provider impl for test ──

    #[async_trait]
    impl Provider for Arc<ModelAwareMock> {
        async fn chat_with_system(
            &self,
            system_prompt: Option<&str>,
            message: &str,
            model: &str,
            temperature: f64,
        ) -> anyhow::Result<String> {
            self.as_ref()
                .chat_with_system(system_prompt, message, model, temperature)
                .await
        }
    }

    /// Mock provider that implements `chat()` with native tool support.
    struct NativeToolMock {
        calls: Arc<AtomicUsize>,
        fail_until_attempt: usize,
        response_text: &'static str,
        tool_calls: Vec<super::super::traits::ToolCall>,
        error: &'static str,
    }

    #[async_trait]
    impl Provider for NativeToolMock {
        async fn chat_with_system(
            &self,
            _system_prompt: Option<&str>,
            _message: &str,
            _model: &str,
            _temperature: f64,
        ) -> anyhow::Result<String> {
            Ok(self.response_text.to_string())
        }

        fn supports_native_tools(&self) -> bool {
            true
        }

        async fn chat(
            &self,
            _request: ChatRequest<'_>,
            _model: &str,
            _temperature: f64,
        ) -> anyhow::Result<ChatResponse> {
            let attempt = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
            if attempt <= self.fail_until_attempt {
                anyhow::bail!(self.error);
            }
            Ok(ChatResponse {
                usage: None,
                text: Some(self.response_text.to_string()),
                tool_calls: self.tool_calls.clone(),
            })
        }
    }

    #[tokio::test]
    async fn chat_delegates_to_inner_provider() {
        let calls = Arc::new(AtomicUsize::new(0));
        let tool_call = super::super::traits::ToolCall {
            id: "call_1".to_string(),
            name: "shell".to_string(),
            arguments: r#"{"command":"date"}"#.to_string(),
        };
        let provider = ReliableProvider::new(
            vec![(
                "primary".into(),
                Box::new(NativeToolMock {
                    calls: Arc::clone(&calls),
                    fail_until_attempt: 0,
                    response_text: "ok",
                    tool_calls: vec![tool_call.clone()],
                    error: "boom",
                }) as Box<dyn Provider>,
            )],
            2,
            1,
        );

        let messages = vec![ChatMessage::user("what time is it?")];
        let request = ChatRequest {
            messages: &messages,
            tools: None,
        };
        let result = provider.chat(request, "test-model", 0.0).await.unwrap();

        assert_eq!(result.text.as_deref(), Some("ok"));
        assert_eq!(result.tool_calls.len(), 1);
        assert_eq!(result.tool_calls[0].name, "shell");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn chat_retries_and_recovers() {
        let calls = Arc::new(AtomicUsize::new(0));
        let tool_call = super::super::traits::ToolCall {
            id: "call_1".to_string(),
            name: "shell".to_string(),
            arguments: r#"{"command":"date"}"#.to_string(),
        };
        let provider = ReliableProvider::new(
            vec![(
                "primary".into(),
                Box::new(NativeToolMock {
                    calls: Arc::clone(&calls),
                    fail_until_attempt: 2,
                    response_text: "recovered",
                    tool_calls: vec![tool_call],
                    error: "temporary failure",
                }) as Box<dyn Provider>,
            )],
            3,
            1,
        );

        let messages = vec![ChatMessage::user("test")];
        let request = ChatRequest {
            messages: &messages,
            tools: None,
        };
        let result = provider.chat(request, "test-model", 0.0).await.unwrap();

        assert_eq!(result.text.as_deref(), Some("recovered"));
        assert!(
            calls.load(Ordering::SeqCst) > 1,
            "should have retried at least once"
        );
    }

    #[tokio::test]
    async fn chat_preserves_native_tools_support() {
        let calls = Arc::new(AtomicUsize::new(0));
        let provider = ReliableProvider::new(
            vec![(
                "primary".into(),
                Box::new(NativeToolMock {
                    calls: Arc::clone(&calls),
                    fail_until_attempt: 0,
                    response_text: "ok",
                    tool_calls: vec![],
                    error: "boom",
                }) as Box<dyn Provider>,
            )],
            2,
            1,
        );

        assert!(
            provider.supports_native_tools(),
            "ReliableProvider must propagate supports_native_tools from inner provider"
        );
    }

    // ── Gap 2-4: Parity tests for chat() ────────────────────────

    /// Gap 2: `chat()` returns an aggregated error when all providers fail,
    /// matching behavior of `returns_aggregated_error_when_all_providers_fail`.
    #[tokio::test]
    async fn chat_returns_aggregated_error_when_all_providers_fail() {
        let provider = ReliableProvider::new(
            vec![
                (
                    "p1".into(),
                    Box::new(NativeToolMock {
                        calls: Arc::new(AtomicUsize::new(0)),
                        fail_until_attempt: usize::MAX,
                        response_text: "never",
                        tool_calls: vec![],
                        error: "p1 chat error",
                    }) as Box<dyn Provider>,
                ),
                (
                    "p2".into(),
                    Box::new(NativeToolMock {
                        calls: Arc::new(AtomicUsize::new(0)),
                        fail_until_attempt: usize::MAX,
                        response_text: "never",
                        tool_calls: vec![],
                        error: "p2 chat error",
                    }) as Box<dyn Provider>,
                ),
            ],
            0,
            1,
        );

        let messages = vec![ChatMessage::user("hello")];
        let request = ChatRequest {
            messages: &messages,
            tools: None,
        };
        let err = provider
            .chat(request, "test", 0.0)
            .await
            .expect_err("all providers should fail");
        let msg = err.to_string();
        assert!(msg.contains("All providers/models failed"));
        assert!(msg.contains("provider=p1 model=test"));
        assert!(msg.contains("provider=p2 model=test"));
        assert!(msg.contains("error=p1 chat error"));
        assert!(msg.contains("error=p2 chat error"));
        assert!(msg.contains("retryable"));
    }

    /// Mock that records model names and can fail specific models,
    /// implementing `chat()` for native tool calling parity tests.
    struct NativeModelAwareMock {
        calls: Arc<AtomicUsize>,
        models_seen: parking_lot::Mutex<Vec<String>>,
        fail_models: Vec<&'static str>,
        response_text: &'static str,
    }

    #[async_trait]
    impl Provider for NativeModelAwareMock {
        async fn chat_with_system(
            &self,
            _system_prompt: Option<&str>,
            _message: &str,
            _model: &str,
            _temperature: f64,
        ) -> anyhow::Result<String> {
            Ok(self.response_text.to_string())
        }

        fn supports_native_tools(&self) -> bool {
            true
        }

        async fn chat(
            &self,
            _request: ChatRequest<'_>,
            model: &str,
            _temperature: f64,
        ) -> anyhow::Result<ChatResponse> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.models_seen.lock().push(model.to_string());
            if self.fail_models.contains(&model) {
                anyhow::bail!("500 model {} unavailable", model);
            }
            Ok(ChatResponse {
                usage: None,
                text: Some(self.response_text.to_string()),
                tool_calls: vec![],
            })
        }
    }

    #[async_trait]
    impl Provider for Arc<NativeModelAwareMock> {
        async fn chat_with_system(
            &self,
            system_prompt: Option<&str>,
            message: &str,
            model: &str,
            temperature: f64,
        ) -> anyhow::Result<String> {
            self.as_ref()
                .chat_with_system(system_prompt, message, model, temperature)
                .await
        }

        fn supports_native_tools(&self) -> bool {
            true
        }

        async fn chat(
            &self,
            request: ChatRequest<'_>,
            model: &str,
            temperature: f64,
        ) -> anyhow::Result<ChatResponse> {
            self.as_ref().chat(request, model, temperature).await
        }
    }

    /// Gap 3: `chat()` tries fallback models on failure,
    /// matching behavior of `model_failover_tries_fallback_model`.
    #[tokio::test]
    async fn chat_tries_model_failover_on_failure() {
        let calls = Arc::new(AtomicUsize::new(0));
        let mock = Arc::new(NativeModelAwareMock {
            calls: Arc::clone(&calls),
            models_seen: parking_lot::Mutex::new(Vec::new()),
            fail_models: vec!["claude-opus"],
            response_text: "ok from sonnet",
        });

        let mut fallbacks = HashMap::new();
        fallbacks.insert("claude-opus".to_string(), vec!["claude-sonnet".to_string()]);

        let provider = ReliableProvider::new(
            vec![(
                "anthropic".into(),
                Box::new(mock.clone()) as Box<dyn Provider>,
            )],
            0, // no retries — force immediate model failover
            1,
        )
        .with_model_fallbacks(fallbacks);

        let messages = vec![ChatMessage::user("hello")];
        let request = ChatRequest {
            messages: &messages,
            tools: None,
        };
        let result = provider.chat(request, "claude-opus", 0.0).await.unwrap();
        assert_eq!(result.text.as_deref(), Some("ok from sonnet"));

        let seen = mock.models_seen.lock();
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[0], "claude-opus");
        assert_eq!(seen[1], "claude-sonnet");
    }

    /// Gap 4: `chat()` skips retries on non-retryable errors (401, 403, etc.),
    /// matching behavior of `skips_retries_on_non_retryable_error`.
    #[tokio::test]
    async fn chat_skips_non_retryable_errors() {
        let primary_calls = Arc::new(AtomicUsize::new(0));
        let fallback_calls = Arc::new(AtomicUsize::new(0));

        let provider = ReliableProvider::new(
            vec![
                (
                    "primary".into(),
                    Box::new(NativeToolMock {
                        calls: Arc::clone(&primary_calls),
                        fail_until_attempt: usize::MAX,
                        response_text: "never",
                        tool_calls: vec![],
                        error: "401 Unauthorized",
                    }) as Box<dyn Provider>,
                ),
                (
                    "fallback".into(),
                    Box::new(NativeToolMock {
                        calls: Arc::clone(&fallback_calls),
                        fail_until_attempt: 0,
                        response_text: "from fallback",
                        tool_calls: vec![],
                        error: "fallback err",
                    }) as Box<dyn Provider>,
                ),
            ],
            3,
            1,
        );

        let messages = vec![ChatMessage::user("hello")];
        let request = ChatRequest {
            messages: &messages,
            tools: None,
        };
        let result = provider.chat(request, "test", 0.0).await.unwrap();
        assert_eq!(result.text.as_deref(), Some("from fallback"));
        // Primary should have been called only once (no retries)
        assert_eq!(primary_calls.load(Ordering::SeqCst), 1);
        assert_eq!(fallback_calls.load(Ordering::SeqCst), 1);
    }

    // ── chat_stream fallback double-emit regression tests ──────────────

    /// Mock provider for `chat_stream` fallback tests: `chat_stream` emits
    /// zero or more deltas and then either succeeds or fails; the
    /// non-streaming `chat_with_system` backs the fallback path that
    /// `ReliableProvider::chat_stream` calls into when streaming fails.
    struct StreamingMock {
        deltas: Vec<&'static str>,
        stream_result: Result<&'static str, &'static str>,
        fallback_response: &'static str,
    }

    #[async_trait]
    impl Provider for StreamingMock {
        async fn chat_with_system(
            &self,
            _system_prompt: Option<&str>,
            _message: &str,
            _model: &str,
            _temperature: f64,
        ) -> anyhow::Result<String> {
            Ok(self.fallback_response.to_string())
        }

        fn supports_streaming(&self) -> bool {
            true
        }

        async fn chat_stream(
            &self,
            _request: ChatRequest<'_>,
            _model: &str,
            _temperature: f64,
            text_tx: tokio::sync::mpsc::Sender<String>,
        ) -> anyhow::Result<ChatResponse> {
            for delta in &self.deltas {
                let _ = text_tx.send(delta.to_string()).await;
            }
            match self.stream_result {
                Ok(text) => Ok(ChatResponse {
                    usage: None,
                    text: Some(text.to_string()),
                    tool_calls: vec![],
                }),
                Err(e) => anyhow::bail!(e),
            }
        }
    }

    /// Drain everything currently buffered on `rx` without blocking.
    fn drain(rx: &mut tokio::sync::mpsc::Receiver<String>) -> Vec<String> {
        let mut out = Vec::new();
        while let Ok(s) = rx.try_recv() {
            out.push(s);
        }
        out
    }

    #[tokio::test]
    async fn fallback_after_partial_does_not_reemit() {
        let provider = ReliableProvider::new(
            vec![(
                "primary".into(),
                Box::new(StreamingMock {
                    deltas: vec!["Hello"],
                    stream_result: Err("mid-stream failure"),
                    fallback_response: "Hello world",
                }) as Box<dyn Provider>,
            )],
            1,
            1,
        );

        let (tx, mut rx) = tokio::sync::mpsc::channel::<String>(16);
        let messages = vec![ChatMessage::user("hello")];
        let request = ChatRequest {
            messages: &messages,
            tools: None,
        };
        let response = provider
            .chat_stream(request, "test", 0.0, tx)
            .await
            .unwrap();

        let received = drain(&mut rx);
        assert_eq!(
            received,
            vec!["Hello".to_string()],
            "the fallback must not re-emit the full text after a partial delta already went out"
        );
        assert_eq!(
            response.text.as_deref(),
            Some("Hello world"),
            "the returned ChatResponse must still carry the complete fallback text"
        );
    }

    #[tokio::test]
    async fn fallback_with_no_partial_still_emits() {
        let provider = ReliableProvider::new(
            vec![(
                "primary".into(),
                Box::new(StreamingMock {
                    deltas: vec![],
                    stream_result: Err("immediate failure"),
                    fallback_response: "fallback text",
                }) as Box<dyn Provider>,
            )],
            1,
            1,
        );

        let (tx, mut rx) = tokio::sync::mpsc::channel::<String>(16);
        let messages = vec![ChatMessage::user("hello")];
        let request = ChatRequest {
            messages: &messages,
            tools: None,
        };
        let response = provider
            .chat_stream(request, "test", 0.0, tx)
            .await
            .unwrap();

        let received = drain(&mut rx);
        assert_eq!(
            received,
            vec!["fallback text".to_string()],
            "with no partial deltas emitted, the fallback text must still be sent once"
        );
        assert_eq!(response.text.as_deref(), Some("fallback text"));
    }

    #[tokio::test]
    async fn happy_path_streams_through() {
        let provider = ReliableProvider::new(
            vec![(
                "primary".into(),
                Box::new(StreamingMock {
                    deltas: vec!["Hel", "lo"],
                    stream_result: Ok("Hello"),
                    fallback_response: "should not be used",
                }) as Box<dyn Provider>,
            )],
            1,
            1,
        );

        let (tx, mut rx) = tokio::sync::mpsc::channel::<String>(16);
        let messages = vec![ChatMessage::user("hello")];
        let request = ChatRequest {
            messages: &messages,
            tools: None,
        };
        let response = provider
            .chat_stream(request, "test", 0.0, tx)
            .await
            .unwrap();

        let received = drain(&mut rx);
        assert_eq!(
            received,
            vec!["Hel".to_string(), "lo".to_string()],
            "on the happy path, deltas pass through and there is no fallback emit"
        );
        assert_eq!(response.text.as_deref(), Some("Hello"));
    }

    // ── The failover announcement (audit 61, invariant 2) ─────────────────────

    /// The `(primary, answered)` announcements a test recorded, in order.
    type Recorded = Arc<parking_lot::Mutex<Vec<(String, String)>>>;

    /// A callback that records each `(primary, answered)` announcement, so a test
    /// asserts on the invocation directly rather than on printed text.
    fn recording_announcer() -> (Recorded, FailoverCallback) {
        let seen = Arc::new(parking_lot::Mutex::new(Vec::new()));
        let sink = Arc::clone(&seen);
        let announce: FailoverCallback = Arc::new(move |primary: &str, answered: &str| {
            sink.lock()
                .push((primary.to_string(), answered.to_string()));
        });
        (seen, announce)
    }

    /// The primary always fails and the fallback answers: the announcement fires
    /// once, naming the primary asked and the fallback that answered.
    #[tokio::test]
    async fn announces_when_a_fallback_answers() {
        let (seen, announce) = recording_announcer();
        let provider = ReliableProvider::new(
            vec![
                (
                    "primary".into(),
                    Box::new(MockProvider {
                        calls: Arc::new(AtomicUsize::new(0)),
                        fail_until_attempt: usize::MAX,
                        response: "never",
                        error: "primary down",
                    }),
                ),
                (
                    "fallback".into(),
                    Box::new(MockProvider {
                        calls: Arc::new(AtomicUsize::new(0)),
                        fail_until_attempt: 0,
                        response: "from fallback",
                        error: "fallback down",
                    }),
                ),
            ],
            0,
            1,
        )
        .with_failover_announce(announce);

        let result = provider.simple_chat("hello", "test", 0.0).await.unwrap();
        assert_eq!(result, "from fallback");
        assert_eq!(
            *seen.lock(),
            vec![("primary".to_string(), "fallback".to_string())]
        );
    }

    /// A `custom:` id with userinfo and a query is announced without them: the
    /// notice is printed, so the credential-bearing parts must not reach it.
    #[tokio::test]
    async fn failover_announcement_strips_userinfo_and_query_from_custom_ids() {
        let (seen, announce) = recording_announcer();
        let provider = ReliableProvider::new(
            vec![
                (
                    "custom:https://user:secret@primary.example/v1?key=abc".into(),
                    Box::new(MockProvider {
                        calls: Arc::new(AtomicUsize::new(0)),
                        fail_until_attempt: usize::MAX,
                        response: "never",
                        error: "primary down",
                    }),
                ),
                (
                    "fallback".into(),
                    Box::new(MockProvider {
                        calls: Arc::new(AtomicUsize::new(0)),
                        fail_until_attempt: 0,
                        response: "from fallback",
                        error: "fallback down",
                    }),
                ),
            ],
            0,
            1,
        )
        .with_failover_announce(announce);

        let result = provider.simple_chat("hello", "test", 0.0).await.unwrap();
        assert_eq!(result, "from fallback");
        let announced = seen.lock().clone();
        assert_eq!(announced.len(), 1);
        let (primary, answered) = &announced[0];
        assert_eq!(primary, "custom:https://primary.example/v1");
        assert_eq!(answered, "fallback");
    }

    /// The primary answers: nothing is announced.
    #[tokio::test]
    async fn no_announcement_when_the_primary_answers() {
        let (seen, announce) = recording_announcer();
        let provider = ReliableProvider::new(
            vec![
                (
                    "primary".into(),
                    Box::new(MockProvider {
                        calls: Arc::new(AtomicUsize::new(0)),
                        fail_until_attempt: 0,
                        response: "from primary",
                        error: "unused",
                    }),
                ),
                (
                    "fallback".into(),
                    Box::new(MockProvider {
                        calls: Arc::new(AtomicUsize::new(0)),
                        fail_until_attempt: 0,
                        response: "from fallback",
                        error: "unused",
                    }),
                ),
            ],
            0,
            1,
        )
        .with_failover_announce(announce);

        let result = provider.simple_chat("hello", "test", 0.0).await.unwrap();
        assert_eq!(result, "from primary");
        assert!(seen.lock().is_empty(), "a primary answer is not a failover");
    }

    /// A transient failure the primary recovers from on retry is not a failover:
    /// the primary is still the one that answered, so nothing is announced.
    #[tokio::test]
    async fn no_announcement_when_the_primary_recovers_on_retry() {
        let (seen, announce) = recording_announcer();
        let provider = ReliableProvider::new(
            vec![
                (
                    "primary".into(),
                    Box::new(MockProvider {
                        calls: Arc::new(AtomicUsize::new(0)),
                        fail_until_attempt: 1,
                        response: "recovered",
                        error: "transient",
                    }),
                ),
                (
                    "fallback".into(),
                    Box::new(MockProvider {
                        calls: Arc::new(AtomicUsize::new(0)),
                        fail_until_attempt: 0,
                        response: "from fallback",
                        error: "unused",
                    }),
                ),
            ],
            1,
            1,
        )
        .with_failover_announce(announce);

        let result = provider.simple_chat("hello", "test", 0.0).await.unwrap();
        assert_eq!(result, "recovered");
        assert!(
            seen.lock().is_empty(),
            "a retry on the primary is not a failover"
        );
    }
}
