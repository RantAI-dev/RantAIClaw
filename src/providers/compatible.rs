//! Generic OpenAI-compatible provider.
//! Most LLM APIs follow the same `/v1/chat/completions` format.
//! This module provides a single implementation that works for all of them.

use crate::providers::traits::{
    ChatMessage, ChatRequest as ProviderChatRequest, ChatResponse as ProviderChatResponse,
    Provider, ProviderUsage, StreamChunk, StreamError, StreamOptions, StreamResult,
    ToolCall as ProviderToolCall,
};
use async_trait::async_trait;
use futures_util::{stream, StreamExt};
use reqwest::{
    header::{HeaderMap, HeaderValue, USER_AGENT},
    Client,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use super::renewing_credential::RenewingCredential;

/// A provider that speaks the OpenAI-compatible chat completions API.
/// Used by: Venice, Vercel AI Gateway, Cloudflare AI Gateway, Moonshot,
/// Synthetic, `OpenCode` Zen, `Z.AI`, `GLM`, `MiniMax`, Bedrock, Qianfan, Groq, Mistral, `xAI`, etc.
pub struct OpenAiCompatibleProvider {
    pub(crate) name: String,
    pub(crate) base_url: String,
    pub(crate) credential: Option<String>,
    /// A credential that expires and is renewed at request time. When set, it
    /// is sent in place of `credential`.
    renewing_credential: Option<Arc<RenewingCredential>>,
    pub(crate) auth_header: AuthStyle,
    /// When false, do not fall back to /v1/responses on chat completions 404.
    /// GLM/Zhipu does not support the responses API.
    supports_responses_fallback: bool,
    user_agent: Option<String>,
    /// When true, collect all `system` messages and prepend their content
    /// to the first `user` message, then drop the system messages.
    /// Required for providers that reject `role: system` (e.g. MiniMax).
    merge_system_into_user: bool,
    /// The provider id as configured (`groq`, `custom:<url>`), named in the
    /// missing-key sentence. The display `name` is kept for logs and other
    /// messages. Defaults to `name` until the factory sets it.
    provider_id: String,
    /// The environment variable that supplies the key, from the factory's
    /// candidate table. `None` when the table has no variable for the id.
    key_setting: Option<String>,
}

/// How the provider expects the API key to be sent.
#[derive(Debug, Clone)]
pub enum AuthStyle {
    /// `Authorization: Bearer <key>`
    Bearer,
    /// `x-api-key: <key>` (used by some Chinese providers)
    XApiKey,
    /// Custom header name
    Custom(String),
}

/// Whether `base_url` already names the chat endpoint itself, so nothing is
/// appended to it.
fn is_full_chat_endpoint(base_url: &str) -> bool {
    reqwest::Url::parse(base_url)
        .map(|url| {
            url.path()
                .trim_end_matches('/')
                .ends_with("/chat/completions")
        })
        .unwrap_or_else(|_| {
            base_url
                .trim_end_matches('/')
                .ends_with("/chat/completions")
        })
}

/// The model-list URL beside the chat endpoint of `base_url`: the same base the
/// chat path resolves, with a trailing `/chat/completions` replaced by
/// `/models`. A bare origin gets `<origin>/models`, as chat gets
/// `<origin>/chat/completions`.
pub(crate) fn models_url_for_base(base_url: &str) -> String {
    url_from_base(base_url, |path| {
        // A full chat endpoint's /models sits beside the chat path, not under it.
        let path = path.strip_suffix("/chat/completions").unwrap_or(path);
        format!("{path}/models")
    })
}

/// Build a URL from `base_url` by mapping its PATH with `path_for`, which
/// receives the base's path with trailing slashes trimmed. The query and the
/// userinfo a `custom:` base carries stay where they belong — a query is not
/// part of the path, so `custom:http://host/v1?key=abc` requests
/// `/v1/chat/completions?key=abc`, not `/v1?key=abc/chat/completions` — and
/// a trailing slash is not doubled. A base the URL parser rejects falls back
/// to mapping the whole trimmed base string, the behavior before the query
/// was kept.
fn url_from_base<F>(base_url: &str, path_for: F) -> String
where
    F: FnOnce(&str) -> String,
{
    match reqwest::Url::parse(base_url) {
        Ok(mut url) => {
            let path = url.path().trim_end_matches('/').to_string();
            url.set_path(&path_for(&path));
            url.to_string()
        }
        Err(_) => path_for(base_url.trim_end_matches('/')),
    }
}

impl OpenAiCompatibleProvider {
    pub fn new(
        name: &str,
        base_url: &str,
        credential: Option<&str>,
        auth_style: AuthStyle,
    ) -> Self {
        Self::new_with_options(name, base_url, credential, auth_style, true, None, false)
    }

    /// Same as `new` but skips the /v1/responses fallback on 404.
    /// Use for providers (e.g. GLM) that only support chat completions.
    pub fn new_no_responses_fallback(
        name: &str,
        base_url: &str,
        credential: Option<&str>,
        auth_style: AuthStyle,
    ) -> Self {
        Self::new_with_options(name, base_url, credential, auth_style, false, None, false)
    }

    /// Create a provider with a custom User-Agent header.
    ///
    /// Some providers (for example Kimi Code) require a specific User-Agent
    /// for request routing and policy enforcement.
    pub fn new_with_user_agent(
        name: &str,
        base_url: &str,
        credential: Option<&str>,
        auth_style: AuthStyle,
        user_agent: &str,
    ) -> Self {
        Self::new_with_options(
            name,
            base_url,
            credential,
            auth_style,
            true,
            Some(user_agent),
            false,
        )
    }

    /// For providers that do not support `role: system` (e.g. MiniMax).
    /// System prompt content is prepended to the first user message instead.
    pub fn new_merge_system_into_user(
        name: &str,
        base_url: &str,
        credential: Option<&str>,
        auth_style: AuthStyle,
    ) -> Self {
        Self::new_with_options(name, base_url, credential, auth_style, false, None, true)
    }

    fn new_with_options(
        name: &str,
        base_url: &str,
        credential: Option<&str>,
        auth_style: AuthStyle,
        supports_responses_fallback: bool,
        user_agent: Option<&str>,
        merge_system_into_user: bool,
    ) -> Self {
        Self {
            name: name.to_string(),
            base_url: base_url.trim_end_matches('/').to_string(),
            credential: credential.map(ToString::to_string),
            renewing_credential: None,
            auth_header: auth_style,
            supports_responses_fallback,
            user_agent: user_agent.map(ToString::to_string),
            merge_system_into_user,
            provider_id: name.to_string(),
            key_setting: None,
        }
    }

    /// Name the provider id the operator configured, and the environment
    /// variable that supplies its key (from the factory's candidate table),
    /// so the missing-key sentence names both. The factory calls this on
    /// every compatible provider it builds.
    pub(crate) fn with_provider_id(mut self, id: &str) -> Self {
        self.provider_id = id.to_string();
        self.key_setting = super::provider_key_setting(id).map(str::to_string);
        self
    }

    /// Send a credential that is renewed when it expires, instead of the fixed
    /// one given at construction.
    pub(crate) fn with_renewing_credential(mut self, credential: Arc<RenewingCredential>) -> Self {
        self.renewing_credential = Some(credential);
        self
    }

    /// The credential to send with this request. A renewing credential is
    /// renewed here if it has expired; a failed renewal fails the request.
    async fn current_credential(&self) -> anyhow::Result<String> {
        if let Some(renewing) = self.renewing_credential.as_ref() {
            return renewing.current().await;
        }
        self.credential.clone().ok_or_else(|| {
            // The display name is for logs and other messages; the sentence
            // names the configured id and, when the factory gave one, the
            // variable that supplies the key. With no variable the sentence
            // names no setting rather than guessing one.
            let missing = match &self.key_setting {
                Some(setting) => {
                    super::provider_key_missing::ProviderKeyMissing::new(&self.provider_id, setting)
                }
                None => super::provider_key_missing::ProviderKeyMissing::new_without_setting(
                    &self.provider_id,
                ),
            };
            anyhow::Error::new(missing)
        })
    }

    /// Collect all `system` role messages, concatenate their content,
    /// and prepend to the first `user` message. Drop all system messages.
    /// Used for providers (e.g. MiniMax) that reject `role: system`.
    fn flatten_system_messages(messages: &[ChatMessage]) -> Vec<ChatMessage> {
        let system_content: String = messages
            .iter()
            .filter(|m| m.role == "system")
            .map(|m| m.content.as_str())
            .collect::<Vec<_>>()
            .join("\n\n");

        if system_content.is_empty() {
            return messages.to_vec();
        }

        let mut result: Vec<ChatMessage> = messages
            .iter()
            .filter(|m| m.role != "system")
            .cloned()
            .collect();

        if let Some(first_user) = result.iter_mut().find(|m| m.role == "user") {
            first_user.content = format!("{system_content}\n\n{}", first_user.content);
        } else {
            // No user message found: insert a synthetic user message with system content
            result.insert(0, ChatMessage::user(&system_content));
        }

        result
    }

    fn http_client(&self) -> Client {
        if let Some(ua) = self.user_agent.as_deref() {
            let mut headers = HeaderMap::new();
            if let Ok(value) = HeaderValue::from_str(ua) {
                headers.insert(USER_AGENT, value);
            }

            let builder = Client::builder()
                .timeout(std::time::Duration::from_mins(2))
                .connect_timeout(std::time::Duration::from_secs(10))
                .default_headers(headers);
            let builder =
                crate::config::apply_runtime_proxy_to_builder(builder, "provider.compatible");

            return builder.build().unwrap_or_else(|error| {
                tracing::warn!("Failed to build proxied timeout client with user-agent: {error}");
                Client::new()
            });
        }

        crate::config::build_runtime_proxy_client_with_timeouts("provider.compatible", 120, 10)
    }

    /// Build the full URL for chat completions, detecting if base_url already includes the path.
    /// This allows custom providers with non-standard endpoints (e.g., VolcEngine ARK uses
    /// `/api/coding/v3/chat/completions` instead of `/v1/chat/completions`).
    fn chat_completions_url(&self) -> String {
        if is_full_chat_endpoint(&self.base_url) {
            self.base_url.clone()
        } else {
            url_from_base(&self.base_url, |path| format!("{path}/chat/completions"))
        }
    }

    fn path_ends_with(&self, suffix: &str) -> bool {
        if let Ok(url) = reqwest::Url::parse(&self.base_url) {
            return url.path().trim_end_matches('/').ends_with(suffix);
        }

        self.base_url.trim_end_matches('/').ends_with(suffix)
    }

    fn has_explicit_api_path(&self) -> bool {
        let Ok(url) = reqwest::Url::parse(&self.base_url) else {
            return false;
        };

        let path = url.path().trim_end_matches('/');
        !path.is_empty() && path != "/"
    }

    /// Build the full URL for responses API, detecting if base_url already includes the path.
    fn responses_url(&self) -> String {
        if self.path_ends_with("/responses") {
            return self.base_url.clone();
        }

        url_from_base(&self.base_url, |path| {
            // If chat endpoint is explicitly configured, derive sibling responses endpoint.
            if let Some(prefix) = path.strip_suffix("/chat/completions") {
                return format!("{prefix}/responses");
            }

            // If an explicit API path already exists (e.g. /v1, /openai, /api/coding/v3),
            // append responses directly to avoid duplicate /v1 segments.
            if self.has_explicit_api_path() {
                format!("{path}/responses")
            } else {
                format!("{path}/v1/responses")
            }
        })
    }

    fn tool_specs_to_openai_format(tools: &[crate::tools::ToolSpec]) -> Vec<serde_json::Value> {
        tools
            .iter()
            .map(|tool| {
                serde_json::json!({
                    "type": "function",
                    "function": {
                        "name": tool.name,
                        "description": tool.description,
                        "parameters": tool.parameters
                    }
                })
            })
            .collect()
    }
}

#[derive(Debug, Serialize)]
struct ApiChatRequest {
    model: String,
    messages: Vec<Message>,
    temperature: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    stream: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tools: Option<Vec<serde_json::Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_choice: Option<String>,
}

#[derive(Debug, Serialize)]
struct Message {
    role: String,
    content: String,
}

#[derive(Debug, Deserialize)]
struct ApiChatResponse {
    choices: Vec<Choice>,
    /// OpenAI chat-completions usage block; absent on some responses.
    #[serde(default)]
    usage: Option<ApiUsage>,
}

/// Token counts from the chat-completions `usage` block.
#[derive(Debug, Deserialize)]
struct ApiUsage {
    prompt_tokens: Option<u64>,
    completion_tokens: Option<u64>,
    total_tokens: Option<u64>,
}

/// Map the endpoint's usage block to provider counts. Absent or all-zero
/// counts yield `None`, never `Some(0)`.
fn usage_from_api(usage: Option<&ApiUsage>) -> Option<ProviderUsage> {
    let usage = usage?;
    ProviderUsage::from_counts(
        usage.prompt_tokens.unwrap_or(0),
        usage.completion_tokens.unwrap_or(0),
        usage.total_tokens.unwrap_or(0),
    )
}

/// Asks an OpenAI-compatible endpoint to send a usage block on the final
/// stream chunk.
#[derive(Debug, Serialize)]
struct IncludeUsage {
    include_usage: bool,
}

#[derive(Debug, Deserialize)]
struct Choice {
    message: ResponseMessage,
}

/// Remove `<think>...</think>` blocks from model output.
/// Some reasoning models (e.g. MiniMax) embed their chain-of-thought inline
/// in the `content` field rather than a separate `reasoning_content` field.
/// The resulting `<think>` tags must be stripped before returning to the user.
fn strip_think_tags(s: &str) -> String {
    let mut result = String::with_capacity(s.len());
    let mut rest = s;
    loop {
        let open = rest.find("<think>");
        let close = rest.find("</think>");
        if let Some(c) = close.filter(|&c| open.is_none_or(|o| c < o)) {
            // A closing tag with no opening before it — some models (e.g.
            // MiniMax) emit a bare `</think>` because the opening tag was
            // consumed upstream / lives in a separate reasoning field. Treat
            // everything up to and including it as leaked reasoning and drop it.
            rest = &rest[c + "</think>".len()..];
        } else if let Some(start) = open {
            result.push_str(&rest[..start]);
            if let Some(end) = rest[start..].find("</think>") {
                rest = &rest[start + end + "</think>".len()..];
            } else {
                // Unclosed tag: drop the rest to avoid leaking partial reasoning.
                break;
            }
        } else {
            result.push_str(rest);
            break;
        }
    }
    result.trim().to_string()
}

#[derive(Debug, Deserialize, Serialize)]
struct ResponseMessage {
    #[serde(default)]
    content: Option<String>,
    /// Reasoning/thinking models (e.g. Qwen3, GLM-4) may return their output
    /// in `reasoning_content` instead of `content`. Used as automatic fallback.
    ///
    /// Never serialized: the history paths hand a message that carries tool
    /// calls back as JSON text, and reasoning must not travel in that text.
    #[serde(default, skip_serializing)]
    reasoning_content: Option<String>,
    #[serde(default)]
    tool_calls: Option<Vec<ToolCall>>,
}

impl ResponseMessage {
    /// Extract text content, falling back to `reasoning_content` when `content`
    /// is missing or empty and the message has no tool call. Reasoning/thinking
    /// models (Qwen3, GLM-4, etc.) often return their output solely in
    /// `reasoning_content`.
    /// Strips `<think>...</think>` blocks that some models (e.g. MiniMax) embed
    /// inline in `content` instead of using a separate field.
    fn effective_content(&self) -> String {
        self.effective_content_optional().unwrap_or_default()
    }

    /// Reasoning is only the reply when the message has neither content nor a
    /// tool call. On a tool-call step it would otherwise become the step's text,
    /// be stored as the assistant's own message and be sent back to the model
    /// on the next request as if it had said it.
    fn effective_content_optional(&self) -> Option<String> {
        if let Some(content) = self.content.as_ref().filter(|c| !c.is_empty()) {
            let stripped = strip_think_tags(content);
            if !stripped.is_empty() {
                return Some(stripped);
            }
        }

        if self
            .tool_calls
            .as_ref()
            .is_some_and(|calls| !calls.is_empty())
        {
            return None;
        }

        self.reasoning_content
            .as_ref()
            .map(|c| strip_think_tags(c))
            .filter(|c| !c.is_empty())
    }
}

#[derive(Debug, Deserialize, Serialize)]
struct ToolCall {
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(rename = "type")]
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    function: Option<Function>,

    // Compatibility: Some providers (e.g., older GLM) may use 'name' directly
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    arguments: Option<String>,

    // Compatibility: DeepSeek sometimes wraps arguments differently
    #[serde(rename = "parameters", default)]
    parameters: Option<serde_json::Value>,
}

impl ToolCall {
    /// Extract function name with fallback logic for various provider formats
    fn function_name(&self) -> Option<String> {
        // Standard OpenAI format: tool_calls[].function.name
        if let Some(ref func) = self.function {
            if let Some(ref name) = func.name {
                return Some(name.clone());
            }
        }
        // Fallback: direct name field
        self.name.clone()
    }

    /// Extract arguments with fallback logic and type conversion
    fn function_arguments(&self) -> Option<String> {
        // Standard OpenAI format: tool_calls[].function.arguments (string)
        if let Some(ref func) = self.function {
            if let Some(ref args) = func.arguments {
                return Some(args.clone());
            }
        }
        // Fallback: direct arguments field
        if let Some(ref args) = self.arguments {
            return Some(args.clone());
        }
        // Compatibility: Some providers return parameters as object instead of string
        if let Some(ref params) = self.parameters {
            return serde_json::to_string(params).ok();
        }
        None
    }
}

#[derive(Debug, Deserialize, Serialize)]
struct Function {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    arguments: Option<String>,
}

#[derive(Debug, Serialize)]
struct NativeChatRequest {
    model: String,
    messages: Vec<NativeMessage>,
    temperature: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    stream: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stream_options: Option<IncludeUsage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tools: Option<Vec<serde_json::Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_choice: Option<String>,
}

#[derive(Debug, Serialize)]
struct NativeMessage {
    role: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_call_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_calls: Option<Vec<ToolCall>>,
}

#[derive(Debug, Serialize)]
struct ResponsesRequest {
    model: String,
    input: Vec<ResponsesInput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    instructions: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stream: Option<bool>,
}

#[derive(Debug, Serialize)]
struct ResponsesInput {
    role: String,
    content: String,
}

#[derive(Debug, Deserialize)]
struct ResponsesResponse {
    #[serde(default)]
    output: Vec<ResponsesOutput>,
    #[serde(default)]
    output_text: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ResponsesOutput {
    #[serde(default)]
    content: Vec<ResponsesContent>,
}

#[derive(Debug, Deserialize)]
struct ResponsesContent {
    #[serde(rename = "type")]
    kind: Option<String>,
    text: Option<String>,
}

// ---------------------------------------------------------------
// Streaming support (SSE parser)
// ---------------------------------------------------------------

/// Strip `<think>...</think>` reasoning blocks from a streaming text delta
/// so the user only ever sees the model's final answer. Tag boundaries can
/// fall on chunk boundaries (e.g. one delta ends with `<thi` and the next
/// starts with `nk>`), so the caller carries `in_think` and `partial` state
/// across calls.
pub(crate) fn filter_think_tags(input: &str, in_think: &mut bool, partial: &mut String) -> String {
    let combined = format!("{partial}{input}");
    partial.clear();
    let mut out = String::new();
    let bytes = combined.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if *in_think {
            // Look for closing tag
            if let Some(end_rel) = combined[i..].find("</think>") {
                let end_abs = i + end_rel + "</think>".len();
                i = end_abs;
                *in_think = false;
            } else {
                // No complete `</think>` in this buffer. The reasoning text is
                // discarded, but a partial closing tag may straddle the chunk
                // boundary (`reasoning</thi`) — buffer the longest tail suffix
                // that could BEGIN `</think>` so the close is re-detected on the
                // next delta. The old check only buffered when the WHOLE tail was
                // a prefix of `</think>` or ended in `<`, so `text</thi` was
                // dropped, `in_think` stayed stuck true, and the entire rest of
                // the answer was swallowed. Same suffix scan as the non-think
                // branch below; the char-boundary guard avoids slicing mid-char.
                let tail = &combined[i..];
                let mut cut = tail.len();
                let mut j = 0;
                while j < tail.len() {
                    if tail.is_char_boundary(j) && "</think>".starts_with(&tail[j..]) {
                        cut = j;
                        break;
                    }
                    j += 1;
                }
                partial.push_str(&tail[cut..]);
                return out;
            }
        } else {
            let next_open = combined[i..].find("<think>");
            let next_close = combined[i..].find("</think>");
            if let Some(c) = next_close.filter(|&c| next_open.is_none_or(|o| c < o)) {
                // A closing tag before any opening — a leaked reasoning
                // terminator whose `<think>` was dropped upstream (e.g. MiniMax
                // emits a bare `</think>`). Drop this buffer's reasoning tail up
                // to and including it; stay outside a think block.
                i += c + "</think>".len();
            } else if let Some(start_rel) = next_open {
                let start_abs = i + start_rel;
                out.push_str(&combined[i..start_abs]);
                i = start_abs + "<think>".len();
                *in_think = true;
            } else {
                // No complete tag left. A partial `<think>` or `</think>` may
                // straddle the chunk boundary (`<thi`, `</thin`, …) — buffer
                // the longest suffix that could begin either tag, emit the rest.
                // The char-boundary guard keeps multi-byte tails (em-dash =
                // 3 bytes) from slicing mid-char and panicking.
                let tail = &combined[i..];
                let mut cut = tail.len();
                let mut j = 0;
                while j < tail.len() {
                    if tail.is_char_boundary(j) {
                        let suffix = &tail[j..];
                        if "<think>".starts_with(suffix) || "</think>".starts_with(suffix) {
                            cut = j;
                            break;
                        }
                    }
                    j += 1;
                }
                out.push_str(&tail[..cut]);
                partial.push_str(&tail[cut..]);
                return out;
            }
        }
    }
    out
}

/// Split a chunk into smaller word-sized pieces for paced streaming.
/// Emits one piece per whitespace-bounded word (kept inclusive so spaces
/// are preserved). For chunks that are already small (≤16 chars) returns
/// a single piece — no sense paying the per-piece overhead.
pub(crate) fn split_for_streaming(text: &str) -> Vec<String> {
    if text.len() <= 16 {
        return vec![text.to_string()];
    }
    text.split_inclusive(char::is_whitespace)
        .map(|s| s.to_string())
        .collect()
}

/// Server-Sent Event stream chunk for OpenAI-compatible streaming.
#[derive(Debug, Deserialize)]
struct StreamChunkResponse {
    #[serde(default)]
    choices: Vec<StreamChoice>,
    /// Present on the final chunk when the request set `include_usage`.
    #[serde(default)]
    usage: Option<ApiUsage>,
}

#[derive(Debug, Deserialize)]
struct StreamChoice {
    delta: StreamDelta,
    finish_reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct StreamDelta {
    #[serde(default)]
    content: Option<String>,
    /// Reasoning/thinking models may stream output via `reasoning_content`.
    #[serde(default)]
    reasoning_content: Option<String>,
    /// Tool-call fragments. OpenAI-compatible SSE emits these
    /// progressively: the first fragment for a given `index` carries
    /// `id` and `function.name`; subsequent fragments carry only
    /// `function.arguments` chunks that must be concatenated.
    /// Multiple parallel tool calls are distinguished by `index`.
    #[serde(default)]
    tool_calls: Option<Vec<StreamToolCallDelta>>,
}

/// Per-fragment tool-call delta as emitted by OpenAI-compatible SSE.
/// See [`StreamDelta::tool_calls`] for the accumulation contract.
#[derive(Debug, Deserialize, Clone)]
struct StreamToolCallDelta {
    /// 0-based position in the assistant message's tool_calls array.
    /// Used to identify which call a fragment belongs to when multiple
    /// parallel calls are being streamed. Missing on some providers
    /// that only stream one call at a time → treat as 0.
    #[serde(default)]
    index: Option<u32>,
    /// Tool call id (e.g. `call_abc123`). Sent once per `index` in the
    /// first fragment; subsequent fragments for that index omit it.
    #[serde(default)]
    id: Option<String>,
    /// Function name + arguments fragments. `function.name` is sent
    /// once per index; `function.arguments` streams as concatenated
    /// JSON-string fragments. Mirror of the non-streaming
    /// `tool_calls[].function` shape.
    #[serde(default)]
    function: Option<StreamToolCallFunction>,
}

#[derive(Debug, Deserialize, Clone)]
struct StreamToolCallFunction {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    arguments: Option<String>,
}

/// In-progress assembly state for a single tool call streamed across
/// multiple SSE fragments. The chat-stream loop maintains a
/// `BTreeMap<u32, ToolCallAccumulator>` keyed by `index`; at end of
/// stream each entry is materialised into a `ProviderToolCall`.
#[derive(Default, Debug)]
struct ToolCallAccumulator {
    id: Option<String>,
    name: Option<String>,
    arguments: String,
}

/// Parse SSE (Server-Sent Events) stream from OpenAI-compatible providers.
/// Handles the `data: {...}` format and `[DONE]` sentinel.
///
/// Text-only convenience wrapper around [`parse_sse_line_full`] — kept
/// for the legacy non-tool streaming callsite that only needs
/// `delta.content`. New callsites that need tool_call streaming should
/// use `parse_sse_line_full` instead.
fn parse_sse_line(line: &str) -> StreamResult<Option<String>> {
    Ok(parse_sse_line_full(line)?.and_then(|p| p.text))
}

/// Full SSE-line parse: returns text deltas, tool-call deltas, and the
/// optional `finish_reason` from a single SSE `data:` line. Returns
/// `None` for empty/comment/`[DONE]` lines.
///
/// Designed for the chat-stream loop in `chat_stream`, which must
/// reassemble multi-fragment tool_calls in addition to forwarding text.
fn parse_sse_line_full(line: &str) -> StreamResult<Option<ParsedSseLine>> {
    let line = line.trim();

    // Skip empty lines and comments
    if line.is_empty() || line.starts_with(':') {
        return Ok(None);
    }

    // SSE format: "data: {...}"
    if let Some(data) = line.strip_prefix("data:") {
        let data = data.trim();

        // Check for [DONE] sentinel
        if data == "[DONE]" {
            return Ok(None);
        }

        // Parse JSON delta
        let chunk: StreamChunkResponse = serde_json::from_str(data).map_err(StreamError::Json)?;
        // The final chunk of an `include_usage` stream has no choices and
        // carries only the usage block.
        let usage = chunk.usage.as_ref().and_then(|u| usage_from_api(Some(u)));

        if let Some(choice) = chunk.choices.first() {
            // Prefer delta.content; fall back to reasoning_content for
            // thinking models that stream chain-of-thought separately.
            // An empty `content` ALSO falls back to reasoning_content —
            // some providers emit `{"content":"","reasoning_content":"…"}`
            // during thinking phases.
            let (text, from_reasoning) =
                match (&choice.delta.content, &choice.delta.reasoning_content) {
                    (Some(c), _) if !c.is_empty() => (Some(c.clone()), false),
                    (_, Some(r)) => (Some(r.clone()), true),
                    _ => (None, false),
                };

            return Ok(Some(ParsedSseLine {
                text,
                from_reasoning,
                tool_calls: choice.delta.tool_calls.clone(),
                finish_reason: choice.finish_reason.clone(),
                usage,
            }));
        }
        if usage.is_some() {
            return Ok(Some(ParsedSseLine {
                text: None,
                from_reasoning: false,
                tool_calls: None,
                finish_reason: None,
                usage,
            }));
        }
    }

    Ok(None)
}

/// Output of [`parse_sse_line_full`]. All fields are independently
/// optional so a single SSE chunk can carry text, tool-call fragments,
/// finish_reason, any combination, or none.
struct ParsedSseLine {
    text: Option<String>,
    /// `text` came from `reasoning_content`, not from `content`.
    from_reasoning: bool,
    tool_calls: Option<Vec<StreamToolCallDelta>>,
    #[allow(dead_code)] // Reserved for future use (e.g., emit "[tool_use stop]" cues to TUI).
    finish_reason: Option<String>,
    /// Usage from the final chunk, when the endpoint sent one.
    usage: Option<ProviderUsage>,
}

/// Materialise an in-progress tool-call accumulator into the public
/// `ProviderToolCall` shape returned by `chat_stream`.
///
/// Empty arguments are normalised to `"{}"` so downstream JSON parsers
/// (the agent loop's `serde_json::from_str` of `arguments`) don't
/// choke on a literal empty string when a tool was called with no
/// parameters. Missing `id` defaults to empty — providers that route
/// tool_call_id back to us in the next turn will fail loudly if they
/// actually need it, but most don't, and we'd rather surface a real
/// error than silently drop the call.
fn drain_tool_accumulator(
    acc: std::collections::BTreeMap<u32, ToolCallAccumulator>,
) -> Vec<ProviderToolCall> {
    acc.into_values()
        .filter_map(|a| {
            let name = a.name?;
            let arguments = if a.arguments.trim().is_empty() {
                "{}".to_string()
            } else {
                a.arguments
            };
            Some(ProviderToolCall {
                id: a.id.unwrap_or_default(),
                name,
                arguments,
            })
        })
        .collect()
}

/// The text of a streamed response. Reasoning deltas are collected apart from
/// the content and are the reply only when the stream ended with no content
/// and no tool call; otherwise they would be stored as the assistant's own
/// words and replayed to the model, or glued in front of its answer.
fn streamed_reply(content: String, reasoning: String, has_tool_calls: bool) -> Option<String> {
    if !content.is_empty() {
        Some(content)
    } else if has_tool_calls || reasoning.is_empty() {
        None
    } else {
        Some(reasoning)
    }
}

/// Append `chunk` to the carry-over `pending` buffer and decode the
/// longest valid UTF-8 prefix into `out`, leaving any incomplete trailing
/// multi-byte sequence in `pending` for the next call.
///
/// A network chunk boundary can land in the middle of a multi-byte UTF-8
/// codepoint (emoji, CJK, accented Latin, em-dash, ...). Decoding each
/// chunk independently with `String::from_utf8_lossy` would turn the
/// split codepoint into U+FFFD replacement character(s) instead of the
/// correct character; this carries the incomplete tail forward instead,
/// so the codepoint is decoded whole once the rest of its bytes arrive.
fn push_decoded(pending: &mut Vec<u8>, chunk: &[u8], out: &mut String) {
    pending.extend_from_slice(chunk);
    let valid_up_to = match std::str::from_utf8(pending.as_slice()) {
        Ok(_) => pending.len(),
        Err(e) => e.valid_up_to(),
    };
    if valid_up_to == 0 {
        return;
    }
    // `pending[..valid_up_to]` was just confirmed valid UTF-8 above, so
    // this conversion is infallible and never actually introduces a
    // replacement character.
    out.push_str(&String::from_utf8_lossy(&pending[..valid_up_to]));
    pending.drain(..valid_up_to);
}

/// Convert SSE byte stream to text chunks.
fn sse_bytes_to_chunks(
    response: reqwest::Response,
    count_tokens: bool,
) -> stream::BoxStream<'static, StreamResult<StreamChunk>> {
    // Create a channel to send chunks
    let (tx, rx) = tokio::sync::mpsc::channel::<StreamResult<StreamChunk>>(100);

    tokio::spawn(async move {
        // Buffer for incomplete lines
        let mut buffer = String::new();

        // Get response body as bytes stream
        match response.error_for_status_ref() {
            Ok(_) => {}
            Err(e) => {
                let _ = tx.send(Err(StreamError::Http(e.without_url()))).await;
                return;
            }
        }

        let mut bytes_stream = response.bytes_stream();

        while let Some(item) = bytes_stream.next().await {
            match item {
                Ok(bytes) => {
                    // Convert bytes to string and process line by line
                    let text = match String::from_utf8(bytes.to_vec()) {
                        Ok(t) => t,
                        Err(e) => {
                            let _ = tx
                                .send(Err(StreamError::InvalidSse(format!(
                                    "Invalid UTF-8: {}",
                                    e
                                ))))
                                .await;
                            break;
                        }
                    };

                    buffer.push_str(&text);

                    // Process complete lines
                    while let Some(pos) = buffer.find('\n') {
                        let line = buffer.drain(..=pos).collect::<String>();
                        buffer = buffer[pos + 1..].to_string();

                        match parse_sse_line(&line) {
                            Ok(Some(content)) => {
                                let mut chunk = StreamChunk::delta(content);
                                if count_tokens {
                                    chunk = chunk.with_token_estimate();
                                }
                                if tx.send(Ok(chunk)).await.is_err() {
                                    return; // Receiver dropped
                                }
                            }
                            Ok(None) => {}
                            Err(e) => {
                                let _ = tx.send(Err(e)).await;
                                return;
                            }
                        }
                    }
                }
                Err(e) => {
                    let _ = tx.send(Err(StreamError::Http(e.without_url()))).await;
                    break;
                }
            }
        }

        // Send final chunk
        let _ = tx.send(Ok(StreamChunk::final_chunk())).await;
    });

    // Convert channel receiver to stream
    stream::unfold(rx, |mut rx| async {
        rx.recv().await.map(|chunk| (chunk, rx))
    })
    .boxed()
}

fn first_nonempty(text: Option<&str>) -> Option<String> {
    text.and_then(|value| {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    })
}

fn normalize_responses_role(role: &str) -> &'static str {
    match role {
        "assistant" | "tool" => "assistant",
        _ => "user",
    }
}

fn build_responses_prompt(messages: &[ChatMessage]) -> (Option<String>, Vec<ResponsesInput>) {
    let mut instructions_parts = Vec::new();
    let mut input = Vec::new();

    for message in messages {
        if message.content.trim().is_empty() {
            continue;
        }

        if message.role == "system" {
            instructions_parts.push(message.content.clone());
            continue;
        }

        input.push(ResponsesInput {
            role: normalize_responses_role(&message.role).to_string(),
            content: message.content.clone(),
        });
    }

    let instructions = if instructions_parts.is_empty() {
        None
    } else {
        Some(instructions_parts.join("\n\n"))
    };

    (instructions, input)
}

fn extract_responses_text(response: ResponsesResponse) -> Option<String> {
    if let Some(text) = first_nonempty(response.output_text.as_deref()) {
        return Some(text);
    }

    for item in &response.output {
        for content in &item.content {
            if content.kind.as_deref() == Some("output_text") {
                if let Some(text) = first_nonempty(content.text.as_deref()) {
                    return Some(text);
                }
            }
        }
    }

    for item in &response.output {
        for content in &item.content {
            if let Some(text) = first_nonempty(content.text.as_deref()) {
                return Some(text);
            }
        }
    }

    None
}

fn compact_sanitized_body_snippet(body: &str) -> String {
    super::sanitize_api_error(body)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn parse_chat_response_body(provider_name: &str, body: &str) -> anyhow::Result<ApiChatResponse> {
    serde_json::from_str::<ApiChatResponse>(body).map_err(|error| {
        let snippet = compact_sanitized_body_snippet(body);
        anyhow::anyhow!(
            "{provider_name} API returned an unexpected chat-completions payload: {error}; body={snippet}"
        )
    })
}

fn parse_responses_response_body(
    provider_name: &str,
    body: &str,
) -> anyhow::Result<ResponsesResponse> {
    serde_json::from_str::<ResponsesResponse>(body).map_err(|error| {
        let snippet = compact_sanitized_body_snippet(body);
        anyhow::anyhow!(
            "{provider_name} Responses API returned an unexpected payload: {error}; body={snippet}"
        )
    })
}

impl OpenAiCompatibleProvider {
    /// The request one user turn would produce, without sending it.
    ///
    /// The seam for "what would go on the wire": the credential the provider
    /// holds is the one that goes out, in the header its auth style names.
    /// Building a request does not send it, so a test that uses this seam
    /// cannot reach the provider's host.
    #[cfg(test)]
    pub(crate) async fn build_request_for_test(
        &self,
        model: &str,
    ) -> anyhow::Result<reqwest::Request> {
        let credential = self.current_credential().await?;
        let request = ApiChatRequest {
            model: model.to_string(),
            messages: vec![Message {
                role: "user".to_string(),
                content: "hello".to_string(),
            }],
            temperature: 0.0,
            stream: Some(false),
            tools: None,
            tool_choice: None,
        };
        self.apply_auth_header(
            self.http_client()
                .post(self.chat_completions_url())
                .json(&request),
            &credential,
        )
        .build()
        .map_err(anyhow::Error::from)
    }

    fn apply_auth_header(
        &self,
        req: reqwest::RequestBuilder,
        credential: &str,
    ) -> reqwest::RequestBuilder {
        match &self.auth_header {
            AuthStyle::Bearer => req.header("Authorization", format!("Bearer {credential}")),
            AuthStyle::XApiKey => req.header("x-api-key", credential),
            AuthStyle::Custom(header) => req.header(header, credential),
        }
    }

    async fn chat_via_responses(
        &self,
        credential: &str,
        messages: &[ChatMessage],
        model: &str,
    ) -> anyhow::Result<String> {
        let (instructions, input) = build_responses_prompt(messages);
        if input.is_empty() {
            anyhow::bail!(
                "{} Responses API fallback requires at least one non-system message",
                self.name
            );
        }

        let request = ResponsesRequest {
            model: model.to_string(),
            input,
            instructions,
            stream: Some(false),
        };

        let url = self.responses_url();

        let response = self
            .apply_auth_header(self.http_client().post(&url).json(&request), credential)
            .send()
            .await
            .map_err(|e| e.without_url())?;

        if !response.status().is_success() {
            let error = response.text().await?;
            anyhow::bail!("{} Responses API error: {error}", self.name);
        }

        let body = response.text().await?;
        let responses = parse_responses_response_body(&self.name, &body)?;

        extract_responses_text(responses)
            .ok_or_else(|| anyhow::anyhow!("No response from {} Responses API", self.name))
    }

    fn convert_tool_specs(
        tools: Option<&[crate::tools::ToolSpec]>,
    ) -> Option<Vec<serde_json::Value>> {
        tools.map(|items| {
            items
                .iter()
                .map(|tool| {
                    serde_json::json!({
                        "type": "function",
                        "function": {
                            "name": tool.name,
                            "description": tool.description,
                            "parameters": tool.parameters,
                        }
                    })
                })
                .collect()
        })
    }

    fn convert_messages_for_native(messages: &[ChatMessage]) -> Vec<NativeMessage> {
        let converted: Vec<NativeMessage> =
            messages
                .iter()
                .map(|message| {
                    if message.role == "assistant" {
                        if let Ok(value) =
                            serde_json::from_str::<serde_json::Value>(&message.content)
                        {
                            if let Some(tool_calls_value) = value.get("tool_calls") {
                                if let Ok(parsed_calls) =
                                    serde_json::from_value::<Vec<ProviderToolCall>>(
                                        tool_calls_value.clone(),
                                    )
                                {
                                    let tool_calls = parsed_calls
                                        .into_iter()
                                        .map(|tc| ToolCall {
                                            id: Some(tc.id),
                                            kind: Some("function".to_string()),
                                            function: Some(Function {
                                                name: Some(tc.name),
                                                arguments: Some(tc.arguments),
                                            }),
                                            name: None,
                                            arguments: None,
                                            parameters: None,
                                        })
                                        .collect::<Vec<_>>();

                                    let content = value
                                        .get("content")
                                        .and_then(serde_json::Value::as_str)
                                        .map(ToString::to_string);

                                    return NativeMessage {
                                        role: "assistant".to_string(),
                                        content,
                                        tool_call_id: None,
                                        tool_calls: Some(tool_calls),
                                    };
                                }
                            }
                        }
                    }

                    if message.role == "tool" {
                        if let Ok(value) =
                            serde_json::from_str::<serde_json::Value>(&message.content)
                        {
                            let tool_call_id = value
                                .get("tool_call_id")
                                .and_then(serde_json::Value::as_str)
                                .map(ToString::to_string);
                            let content = value
                                .get("content")
                                .and_then(serde_json::Value::as_str)
                                .map(ToString::to_string)
                                .or_else(|| Some(message.content.clone()));

                            return NativeMessage {
                                role: "tool".to_string(),
                                content,
                                tool_call_id,
                                tool_calls: None,
                            };
                        }
                    }

                    NativeMessage {
                        role: message.role.clone(),
                        content: Some(message.content.clone()),
                        tool_call_id: None,
                        tool_calls: None,
                    }
                })
                .collect();
        // Strict OpenAI-compatible providers (e.g. MiniMax) 400 on unmatched tool calls/results
        // ("tool result's tool id ... not found (2013)"). Keep only well-paired calls/results.
        Self::sanitize_tool_pairs(converted)
    }

    /// Keep only well-paired tool calls/results: drop `tool` results whose id was never emitted by
    /// an assistant `tool_calls`, and drop assistant tool-calls that were never answered. Strict
    /// providers (MiniMax) reject either orphan; well-formed histories pass through unchanged.
    fn sanitize_tool_pairs(messages: Vec<NativeMessage>) -> Vec<NativeMessage> {
        use std::collections::HashSet;
        let emitted: HashSet<String> = messages
            .iter()
            .filter_map(|m| m.tool_calls.as_ref())
            .flatten()
            .filter_map(|tc| tc.id.clone())
            .collect();
        let answered: HashSet<String> = messages
            .iter()
            .filter(|m| m.role == "tool")
            .filter_map(|m| m.tool_call_id.clone())
            .collect();

        let mut out = Vec::with_capacity(messages.len());
        for mut m in messages {
            if m.role == "tool" {
                // keep only results whose call id was actually emitted
                if m.tool_call_id
                    .as_ref()
                    .is_some_and(|id| emitted.contains(id))
                {
                    out.push(m);
                }
                continue;
            }
            if let Some(calls) = m.tool_calls.take() {
                let kept: Vec<ToolCall> = calls
                    .into_iter()
                    .filter(|tc| tc.id.as_ref().is_some_and(|id| answered.contains(id)))
                    .collect();
                if kept.is_empty() {
                    // no answered calls left — keep only if the message still carries text content
                    if m.content.as_deref().is_some_and(|c| !c.is_empty()) {
                        m.tool_calls = None;
                        out.push(m);
                    }
                } else {
                    m.tool_calls = Some(kept);
                    out.push(m);
                }
                continue;
            }
            out.push(m);
        }
        out
    }

    fn with_prompt_guided_tool_instructions(
        messages: &[ChatMessage],
        tools: Option<&[crate::tools::ToolSpec]>,
    ) -> Vec<ChatMessage> {
        let Some(tools) = tools else {
            return messages.to_vec();
        };

        if tools.is_empty() {
            return messages.to_vec();
        }

        let instructions = crate::providers::traits::build_tool_instructions_text(tools);
        let mut modified_messages = messages.to_vec();

        if let Some(system_message) = modified_messages.iter_mut().find(|m| m.role == "system") {
            if !system_message.content.is_empty() {
                system_message.content.push_str("\n\n");
            }
            system_message.content.push_str(&instructions);
        } else {
            modified_messages.insert(0, ChatMessage::system(instructions));
        }

        modified_messages
    }

    fn parse_native_response(message: ResponseMessage) -> ProviderChatResponse {
        let text = message.effective_content_optional();
        let tool_calls = message
            .tool_calls
            .unwrap_or_default()
            .into_iter()
            .filter_map(|tc| {
                let name = tc.function_name()?;
                let arguments = tc.function_arguments().unwrap_or_else(|| "{}".to_string());
                let normalized_arguments =
                    if serde_json::from_str::<serde_json::Value>(&arguments).is_ok() {
                        arguments
                    } else {
                        tracing::warn!(
                            function = %name,
                            arguments = %arguments,
                            "Invalid JSON in native tool-call arguments, using empty object"
                        );
                        "{}".to_string()
                    };
                Some(ProviderToolCall {
                    id: tc.id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
                    name,
                    arguments: normalized_arguments,
                })
            })
            .collect::<Vec<_>>();

        ProviderChatResponse {
            usage: None,
            text,
            tool_calls,
        }
    }

    fn is_native_tool_schema_unsupported(status: reqwest::StatusCode, error: &str) -> bool {
        if !matches!(
            status,
            reqwest::StatusCode::BAD_REQUEST | reqwest::StatusCode::UNPROCESSABLE_ENTITY
        ) {
            return false;
        }

        let lower = error.to_lowercase();
        [
            "unknown parameter: tools",
            "unsupported parameter: tools",
            "unrecognized field `tools`",
            "does not support tools",
            "function calling is not supported",
            "tool_choice",
        ]
        .iter()
        .any(|hint| lower.contains(hint))
    }
}

#[async_trait]
impl Provider for OpenAiCompatibleProvider {
    /// The provider itself: the factory builds this type for the
    /// OpenAI-compatible names (Qwen, MiniMax, Groq, ...), so a test that
    /// reaches it through the wrappers has reached the factory's build.
    #[cfg(test)]
    fn test_as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }

    fn capabilities(&self) -> crate::providers::traits::ProviderCapabilities {
        crate::providers::traits::ProviderCapabilities {
            native_tool_calling: true,
            vision: false,
        }
    }

    async fn chat_with_system(
        &self,
        system_prompt: Option<&str>,
        message: &str,
        model: &str,
        temperature: f64,
    ) -> anyhow::Result<String> {
        let credential = &self.current_credential().await?;

        let mut messages = Vec::new();

        if self.merge_system_into_user {
            let content = match system_prompt {
                Some(sys) => format!("{sys}\n\n{message}"),
                None => message.to_string(),
            };
            messages.push(Message {
                role: "user".to_string(),
                content,
            });
        } else {
            if let Some(sys) = system_prompt {
                messages.push(Message {
                    role: "system".to_string(),
                    content: sys.to_string(),
                });
            }
            messages.push(Message {
                role: "user".to_string(),
                content: message.to_string(),
            });
        }

        let request = ApiChatRequest {
            model: model.to_string(),
            messages,
            temperature,
            stream: Some(false),
            tools: None,
            tool_choice: None,
        };

        let url = self.chat_completions_url();

        let mut fallback_messages = Vec::new();
        if let Some(system_prompt) = system_prompt {
            fallback_messages.push(ChatMessage::system(system_prompt));
        }
        fallback_messages.push(ChatMessage::user(message));
        let fallback_messages = if self.merge_system_into_user {
            Self::flatten_system_messages(&fallback_messages)
        } else {
            fallback_messages
        };

        let response = match self
            .apply_auth_header(self.http_client().post(&url).json(&request), credential)
            .send()
            .await
            .map_err(|e| e.without_url())
        {
            Ok(response) => response,
            Err(chat_error) => {
                if self.supports_responses_fallback {
                    let sanitized = super::sanitize_api_error(&chat_error.to_string());
                    return self
                        .chat_via_responses(credential, &fallback_messages, model)
                        .await
                        .map_err(|responses_err| {
                            anyhow::anyhow!(
                                "{} chat completions transport error: {sanitized} (responses fallback failed: {responses_err})",
                                self.name
                            )
                        });
                }

                return Err(chat_error.into());
            }
        };

        if !response.status().is_success() {
            let status = response.status();
            let error = response.text().await?;
            let sanitized = super::sanitize_api_error(&error);

            if status == reqwest::StatusCode::NOT_FOUND && self.supports_responses_fallback {
                return self
                    .chat_via_responses(credential, &fallback_messages, model)
                    .await
                    .map_err(|responses_err| {
                        anyhow::anyhow!(
                            "{} API error ({status}): {sanitized} (chat completions unavailable; responses fallback failed: {responses_err})",
                            self.name
                        )
                    });
            }

            anyhow::bail!("{} API error ({status}): {sanitized}", self.name);
        }

        let body = response.text().await?;
        let chat_response = parse_chat_response_body(&self.name, &body)?;

        chat_response
            .choices
            .into_iter()
            .next()
            .map(|c| {
                // If tool_calls are present, serialize the full message as JSON
                // so parse_tool_calls can handle the OpenAI-style format
                if c.message.tool_calls.is_some()
                    && c.message
                        .tool_calls
                        .as_ref()
                        .map_or(false, |t| !t.is_empty())
                {
                    serde_json::to_string(&c.message)
                        .unwrap_or_else(|_| c.message.effective_content())
                } else {
                    // No tool calls, return content (with reasoning_content fallback)
                    c.message.effective_content()
                }
            })
            .ok_or_else(|| anyhow::anyhow!("No response from {}", self.name))
    }

    async fn chat_with_history(
        &self,
        messages: &[ChatMessage],
        model: &str,
        temperature: f64,
    ) -> anyhow::Result<String> {
        let credential = &self.current_credential().await?;

        let effective_messages = if self.merge_system_into_user {
            Self::flatten_system_messages(messages)
        } else {
            messages.to_vec()
        };
        let api_messages: Vec<Message> = effective_messages
            .iter()
            .map(|m| Message {
                role: m.role.clone(),
                content: m.content.clone(),
            })
            .collect();

        let request = ApiChatRequest {
            model: model.to_string(),
            messages: api_messages,
            temperature,
            stream: Some(false),
            tools: None,
            tool_choice: None,
        };

        let url = self.chat_completions_url();
        let response = match self
            .apply_auth_header(self.http_client().post(&url).json(&request), credential)
            .send()
            .await
            .map_err(|e| e.without_url())
        {
            Ok(response) => response,
            Err(chat_error) => {
                if self.supports_responses_fallback {
                    let sanitized = super::sanitize_api_error(&chat_error.to_string());
                    return self
                        .chat_via_responses(credential, &effective_messages, model)
                        .await
                        .map_err(|responses_err| {
                            anyhow::anyhow!(
                                "{} chat completions transport error: {sanitized} (responses fallback failed: {responses_err})",
                                self.name
                            )
                        });
                }

                return Err(chat_error.into());
            }
        };

        if !response.status().is_success() {
            let status = response.status();

            // Mirror chat_with_system: 404 may mean this provider uses the Responses API
            if status == reqwest::StatusCode::NOT_FOUND && self.supports_responses_fallback {
                return self
                    .chat_via_responses(credential, &effective_messages, model)
                    .await
                    .map_err(|responses_err| {
                        anyhow::anyhow!(
                            "{} API error (chat completions unavailable; responses fallback failed: {responses_err})",
                            self.name
                        )
                    });
            }

            return Err(super::api_error(&self.name, response).await);
        }

        let body = response.text().await?;
        let chat_response = parse_chat_response_body(&self.name, &body)?;

        chat_response
            .choices
            .into_iter()
            .next()
            .map(|c| {
                // If tool_calls are present, serialize the full message as JSON
                // so parse_tool_calls can handle the OpenAI-style format
                if c.message.tool_calls.is_some()
                    && c.message
                        .tool_calls
                        .as_ref()
                        .map_or(false, |t| !t.is_empty())
                {
                    serde_json::to_string(&c.message)
                        .unwrap_or_else(|_| c.message.effective_content())
                } else {
                    // No tool calls, return content (with reasoning_content fallback)
                    c.message.effective_content()
                }
            })
            .ok_or_else(|| anyhow::anyhow!("No response from {}", self.name))
    }

    async fn chat_with_tools(
        &self,
        messages: &[ChatMessage],
        tools: &[serde_json::Value],
        model: &str,
        temperature: f64,
    ) -> anyhow::Result<ProviderChatResponse> {
        let credential = &self.current_credential().await?;

        let effective_messages = if self.merge_system_into_user {
            Self::flatten_system_messages(messages)
        } else {
            messages.to_vec()
        };
        let api_messages: Vec<Message> = effective_messages
            .iter()
            .map(|m| Message {
                role: m.role.clone(),
                content: m.content.clone(),
            })
            .collect();

        let request = ApiChatRequest {
            model: model.to_string(),
            messages: api_messages,
            temperature,
            stream: Some(false),
            tools: if tools.is_empty() {
                None
            } else {
                Some(tools.to_vec())
            },
            tool_choice: if tools.is_empty() {
                None
            } else {
                Some("auto".to_string())
            },
        };

        let url = self.chat_completions_url();
        let response = match self
            .apply_auth_header(self.http_client().post(&url).json(&request), credential)
            .send()
            .await
            .map_err(|e| e.without_url())
        {
            Ok(response) => response,
            Err(error) => {
                tracing::warn!(
                    "{} native tool call transport failed: {error}; falling back to history path",
                    self.name
                );
                let text = self.chat_with_history(messages, model, temperature).await?;
                return Ok(ProviderChatResponse {
                    usage: None,
                    text: Some(text),
                    tool_calls: vec![],
                });
            }
        };

        if !response.status().is_success() {
            return Err(super::api_error(&self.name, response).await);
        }

        let body = response.text().await?;
        let chat_response = parse_chat_response_body(&self.name, &body)?;
        let usage = usage_from_api(chat_response.usage.as_ref());
        let choice = chat_response
            .choices
            .into_iter()
            .next()
            .ok_or_else(|| anyhow::anyhow!("No response from {}", self.name))?;

        let text = choice.message.effective_content_optional();
        let tool_calls = choice
            .message
            .tool_calls
            .unwrap_or_default()
            .into_iter()
            .filter_map(|tc| {
                let function = tc.function?;
                let name = function.name?;
                let arguments = function.arguments.unwrap_or_else(|| "{}".to_string());
                Some(ProviderToolCall {
                    id: uuid::Uuid::new_v4().to_string(),
                    name,
                    arguments,
                })
            })
            .collect::<Vec<_>>();

        Ok(ProviderChatResponse {
            usage,
            text,
            tool_calls,
        })
    }

    async fn chat(
        &self,
        request: ProviderChatRequest<'_>,
        model: &str,
        temperature: f64,
    ) -> anyhow::Result<ProviderChatResponse> {
        let credential = &self.current_credential().await?;

        let tools = Self::convert_tool_specs(request.tools);
        let effective_messages = if self.merge_system_into_user {
            Self::flatten_system_messages(request.messages)
        } else {
            request.messages.to_vec()
        };
        let native_request = NativeChatRequest {
            model: model.to_string(),
            messages: Self::convert_messages_for_native(&effective_messages),
            temperature,
            stream: Some(false),
            stream_options: None,
            tool_choice: tools.as_ref().map(|_| "auto".to_string()),
            tools,
        };

        let url = self.chat_completions_url();
        let response = match self
            .apply_auth_header(
                self.http_client().post(&url).json(&native_request),
                credential,
            )
            .send()
            .await
            .map_err(|e| e.without_url())
        {
            Ok(response) => response,
            Err(chat_error) => {
                if self.supports_responses_fallback {
                    let sanitized = super::sanitize_api_error(&chat_error.to_string());
                    return self
                        .chat_via_responses(credential, &effective_messages, model)
                        .await
                        .map(|text| ProviderChatResponse {
                            usage: None,
                            text: Some(text),
                            tool_calls: vec![],
                        })
                        .map_err(|responses_err| {
                            anyhow::anyhow!(
                                "{} native chat transport error: {sanitized} (responses fallback failed: {responses_err})",
                                self.name
                            )
                        });
                }

                return Err(chat_error.into());
            }
        };

        if !response.status().is_success() {
            let status = response.status();
            let error = response.text().await?;
            let sanitized = super::sanitize_api_error(&error);

            if Self::is_native_tool_schema_unsupported(status, &sanitized) {
                let fallback_messages =
                    Self::with_prompt_guided_tool_instructions(request.messages, request.tools);
                let text = self
                    .chat_with_history(&fallback_messages, model, temperature)
                    .await?;
                return Ok(ProviderChatResponse {
                    usage: None,
                    text: Some(text),
                    tool_calls: vec![],
                });
            }

            if status == reqwest::StatusCode::NOT_FOUND && self.supports_responses_fallback {
                return self
                    .chat_via_responses(credential, &effective_messages, model)
                    .await
                    .map(|text| ProviderChatResponse {
                        usage: None,
                        text: Some(text),
                        tool_calls: vec![],
                    })
                    .map_err(|responses_err| {
                        anyhow::anyhow!(
                            "{} API error ({status}): {sanitized} (chat completions unavailable; responses fallback failed: {responses_err})",
                            self.name
                        )
                    });
            }

            anyhow::bail!("{} API error ({status}): {sanitized}", self.name);
        }

        let native_response: ApiChatResponse = response.json().await?;
        let usage = usage_from_api(native_response.usage.as_ref());
        let message = native_response
            .choices
            .into_iter()
            .next()
            .map(|choice| choice.message)
            .ok_or_else(|| anyhow::anyhow!("No response from {}", self.name))?;

        Ok(ProviderChatResponse {
            usage,
            ..Self::parse_native_response(message)
        })
    }

    fn supports_native_tools(&self) -> bool {
        true
    }

    fn supports_streaming(&self) -> bool {
        true
    }

    /// Real SSE streaming override. The trait default just calls `chat`
    /// and emits the entire response as one chunk, which defeats the
    /// whole point of streaming for the TUI. This implementation hits
    /// the `chat/completions` endpoint with `stream: true` and forwards
    /// each `delta.content` token to `text_tx` as it arrives.
    ///
    /// **v0.6.58: tool-call streaming.** Pre-v0.6.58 we bailed to the
    /// non-streaming `chat()` whenever tools were present because this
    /// loop didn't reassemble `delta.tool_calls[]` fragments — MiniMax
    /// (and every other native-tool OpenAI-compatible model) emitted
    /// tool-call responses with empty `content` and we'd return an
    /// empty assistant reply. We now accumulate per-index `id`,
    /// `function.name`, and concatenated `function.arguments`
    /// fragments into a `BTreeMap<u32, ToolCallAccumulator>`; at end
    /// of stream we materialise the map into `Vec<ProviderToolCall>`
    /// so tool calls round-trip correctly AND text deltas stream live.
    async fn chat_stream(
        &self,
        request: ProviderChatRequest<'_>,
        model: &str,
        temperature: f64,
        text_tx: tokio::sync::mpsc::Sender<String>,
    ) -> anyhow::Result<ProviderChatResponse> {
        let credential = self.current_credential().await?;

        let tools = Self::convert_tool_specs(request.tools);
        let effective_messages = if self.merge_system_into_user {
            Self::flatten_system_messages(request.messages)
        } else {
            request.messages.to_vec()
        };
        let url = self.chat_completions_url();
        let send = |stream_options: Option<IncludeUsage>| {
            let native_request = NativeChatRequest {
                model: model.to_string(),
                messages: Self::convert_messages_for_native(&effective_messages),
                temperature,
                stream: Some(true),
                stream_options,
                tool_choice: tools.as_ref().map(|_| "auto".to_string()),
                tools: tools.clone(),
            };
            self.apply_auth_header(
                self.http_client().post(&url).json(&native_request),
                &credential,
            )
            .header("Accept", "text/event-stream")
            .send()
        };

        let mut response = send(Some(IncludeUsage {
            include_usage: true,
        }))
        .await
        .map_err(|e| e.without_url())?;
        // An endpoint that rejects `stream_options` must still stream: retry
        // once without the field. The turn then reports no usage.
        if response.status() == reqwest::StatusCode::BAD_REQUEST {
            let error = response.text().await.unwrap_or_default();
            if error.contains("stream_options") {
                tracing::warn!(
                    "{} rejected stream_options; retrying the stream without usage reporting",
                    self.name
                );
                response = send(None).await.map_err(|e| e.without_url())?;
            } else {
                anyhow::bail!(
                    "{} API error ({}): {}",
                    self.name,
                    reqwest::StatusCode::BAD_REQUEST,
                    super::sanitize_api_error(&error)
                );
            }
        }

        if !response.status().is_success() {
            let status = response.status();
            let error = response.text().await.unwrap_or_default();
            anyhow::bail!(
                "{} API error ({status}): {}",
                self.name,
                super::sanitize_api_error(&error)
            );
        }

        let mut full_text = String::new();
        // Text that arrived as `reasoning_content`; see `streamed_reply`.
        let mut reasoning_text = String::new();
        // BTreeMap keyed by `index` so the final tool_calls Vec is in
        // the order the model emitted them, regardless of fragment
        // interleaving across SSE chunks.
        let mut tool_acc: std::collections::BTreeMap<u32, ToolCallAccumulator> =
            std::collections::BTreeMap::new();
        let mut bytes_stream = response.bytes_stream();
        let mut buffer = String::new();
        // Bytes carried over from a previous chunk that end mid-codepoint
        // (a multi-byte UTF-8 character split across two TCP/SSE chunks).
        // Without this, decoding each chunk independently would turn the
        // split codepoint into replacement character(s) instead of the
        // correct character. See `push_decoded`.
        let mut pending: Vec<u8> = Vec::new();
        // Some servers (MiniMax in particular) "stream" by emitting one
        // mega-chunk per response stage instead of true token-by-token
        // SSE. We split each incoming delta into word-sized pieces and
        // pace them out so the TUI's live preview feels like real
        // streaming. Tracks <think>...</think> bracketing so we never
        // forward reasoning content to the user.
        let mut in_think = false;
        let mut think_partial = String::new();
        // Usage arrives on the final chunk, when the endpoint sent one.
        let mut usage: Option<ProviderUsage> = None;
        while let Some(item) = bytes_stream.next().await {
            let bytes = item.map_err(|e| e.without_url())?;
            push_decoded(&mut pending, &bytes, &mut buffer);
            while let Some(pos) = buffer.find('\n') {
                let line: String = buffer.drain(..=pos).collect();
                let trimmed = line.trim_end_matches(['\r', '\n']);
                let parsed = match parse_sse_line_full(trimmed) {
                    Ok(Some(p)) => p,
                    _ => continue,
                };
                if parsed.usage.is_some() {
                    usage = parsed.usage;
                }

                // Tool-call fragments: accumulate per-index. The first
                // fragment for an index carries id+name; subsequent
                // fragments carry only `function.arguments` chunks
                // that must be concatenated in arrival order.
                if let Some(deltas) = parsed.tool_calls {
                    for d in deltas {
                        let idx = d.index.unwrap_or(0);
                        let entry = tool_acc.entry(idx).or_default();
                        if let Some(id) = d.id {
                            entry.id = Some(id);
                        }
                        if let Some(func) = d.function {
                            if let Some(name) = func.name {
                                entry.name = Some(name);
                            }
                            if let Some(args) = func.arguments {
                                entry.arguments.push_str(&args);
                            }
                        }
                    }
                }

                // Text deltas: filter <think> tags, pace, forward to TUI.
                let Some(delta) = parsed.text else {
                    continue;
                };
                let visible = filter_think_tags(&delta, &mut in_think, &mut think_partial);
                if visible.is_empty() {
                    continue;
                }
                // Reasoning is held back, not sent: whether it is the reply is
                // known only when the stream ends. See the send after the loop.
                if parsed.from_reasoning {
                    reasoning_text.push_str(&visible);
                    continue;
                }
                full_text.push_str(&visible);
                // Pace out big chunks so TUI shows progressive streaming
                // even when the server batches.
                for piece in split_for_streaming(&visible) {
                    if text_tx.send(piece).await.is_err() {
                        let tool_calls = drain_tool_accumulator(tool_acc);
                        return Ok(ProviderChatResponse {
                            usage,
                            text: streamed_reply(full_text, reasoning_text, !tool_calls.is_empty()),
                            tool_calls,
                        });
                    }
                    if visible.len() > 16 {
                        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                    }
                }
            }
        }

        // Stream ended with an incomplete trailing codepoint (e.g. a
        // truncated response). Decode what's left lossily rather than
        // silently dropping it; this can only insert a replacement
        // character for the last, already-truncated byte(s).
        if !pending.is_empty() {
            buffer.push_str(&String::from_utf8_lossy(&pending));
        }

        // Flush any residual buffered bytes at end of stream. When NOT inside a
        // think block, a leftover `think_partial` (a trailing `<` / `</th` that
        // looked like a tag start but the stream ended) is literal answer text —
        // emit it instead of silently truncating the tail. Inside an unclosed
        // think block it's reasoning and is correctly discarded.
        if !in_think && !think_partial.is_empty() {
            let leftover = std::mem::take(&mut think_partial);
            full_text.push_str(&leftover);
            let _ = text_tx.send(leftover).await;
        }

        let tool_calls = drain_tool_accumulator(tool_acc);
        let text = streamed_reply(full_text.clone(), reasoning_text, !tool_calls.is_empty());
        // Nothing was sent during the stream when `full_text` is empty: every
        // content piece is pushed to `full_text` before it is sent. So when the
        // reply is the reasoning, it goes out here, once, to keep the pieces
        // equal to the returned text.
        if full_text.is_empty() {
            if let Some(reply) = text.as_deref() {
                let _ = text_tx.send(reply.to_string()).await;
            }
        }
        Ok(ProviderChatResponse {
            usage,
            text,
            tool_calls,
        })
    }

    fn stream_chat_with_system(
        &self,
        system_prompt: Option<&str>,
        message: &str,
        model: &str,
        temperature: f64,
        options: StreamOptions,
    ) -> stream::BoxStream<'static, StreamResult<StreamChunk>> {
        if self.credential.is_none() && self.renewing_credential.is_none() {
            let provider_name = self.name.clone();
            return stream::once(async move {
                Err(StreamError::Provider(format!(
                    "{} API key not set",
                    provider_name
                )))
            })
            .boxed();
        }
        let fixed_credential = self.credential.clone();
        let renewing_credential = self.renewing_credential.clone();

        let mut messages = Vec::new();
        if let Some(sys) = system_prompt {
            messages.push(Message {
                role: "system".to_string(),
                content: sys.to_string(),
            });
        }
        messages.push(Message {
            role: "user".to_string(),
            content: message.to_string(),
        });

        let request = ApiChatRequest {
            model: model.to_string(),
            messages,
            temperature,
            stream: Some(options.enabled),
            tools: None,
            tool_choice: None,
        };

        let url = self.chat_completions_url();
        let client = self.http_client();
        let auth_header = self.auth_header.clone();

        // Use a channel to bridge the async HTTP response to the stream
        let (tx, rx) = tokio::sync::mpsc::channel::<StreamResult<StreamChunk>>(100);

        tokio::spawn(async move {
            // The credential is resolved here, not when the stream is created,
            // so a login that expired in the meantime is renewed first.
            let credential = match (renewing_credential, fixed_credential) {
                (Some(renewing), _) => match renewing.current().await {
                    Ok(credential) => credential,
                    Err(error) => {
                        let _ = tx.send(Err(StreamError::Provider(error.to_string()))).await;
                        return;
                    }
                },
                (None, Some(credential)) => credential,
                (None, None) => return,
            };

            // Build request with auth
            let mut req_builder = client.post(&url).json(&request);

            // Apply auth header
            req_builder = match &auth_header {
                AuthStyle::Bearer => {
                    req_builder.header("Authorization", format!("Bearer {}", credential))
                }
                AuthStyle::XApiKey => req_builder.header("x-api-key", &credential),
                AuthStyle::Custom(header) => req_builder.header(header, &credential),
            };

            // Set accept header for streaming
            req_builder = req_builder.header("Accept", "text/event-stream");

            // Send request
            let response = match req_builder.send().await.map_err(|e| e.without_url()) {
                Ok(r) => r,
                Err(e) => {
                    let _ = tx.send(Err(StreamError::Http(e))).await;
                    return;
                }
            };

            // Check status
            if !response.status().is_success() {
                let status = response.status();
                let error = match response.text().await {
                    Ok(e) => e,
                    Err(_) => format!("HTTP error: {}", status),
                };
                let _ = tx
                    .send(Err(StreamError::Provider(format!("{}: {}", status, error))))
                    .await;
                return;
            }

            // Convert to chunk stream and forward to channel
            let mut chunk_stream = sse_bytes_to_chunks(response, options.count_tokens);
            while let Some(chunk) = chunk_stream.next().await {
                if tx.send(chunk).await.is_err() {
                    break; // Receiver dropped
                }
            }
        });

        // Convert channel receiver to stream
        stream::unfold(rx, |mut rx| async move {
            rx.recv().await.map(|chunk| (chunk, rx))
        })
        .boxed()
    }

    async fn warmup(&self) -> anyhow::Result<()> {
        if self.credential.is_some() || self.renewing_credential.is_some() {
            let credential = self.current_credential().await?;
            // Hit the chat completions URL with a GET to establish the connection pool.
            // The server will likely return 405 Method Not Allowed, which is fine -
            // the goal is TLS handshake and HTTP/2 negotiation.
            let url = self.chat_completions_url();
            let _ = self
                .apply_auth_header(self.http_client().get(&url), &credential)
                .send()
                .await
                .map_err(|e| e.without_url())?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_provider(name: &str, url: &str, key: Option<&str>) -> OpenAiCompatibleProvider {
        OpenAiCompatibleProvider::new(name, url, key, AuthStyle::Bearer)
    }

    #[test]
    fn creates_with_key() {
        let p = make_provider(
            "venice",
            "https://api.venice.ai",
            Some("venice-test-credential"),
        );
        assert_eq!(p.name, "venice");
        assert_eq!(p.base_url, "https://api.venice.ai");
        assert_eq!(p.credential.as_deref(), Some("venice-test-credential"));
    }

    #[test]
    fn creates_without_key() {
        let p = make_provider("test", "https://example.com", None);
        assert!(p.credential.is_none());
    }

    #[test]
    fn strips_trailing_slash() {
        let p = make_provider("test", "https://example.com/", None);
        assert_eq!(p.base_url, "https://example.com");
    }

    #[tokio::test]
    async fn chat_fails_without_key() {
        let p = make_provider("Venice", "https://api.venice.ai", None);
        let result = p
            .chat_with_system(None, "hello", "llama-3.3-70b", 0.7)
            .await;
        assert!(result.is_err());
        assert!(result
            .unwrap_err()
            .to_string()
            .contains("Venice: API key not set"));
    }

    /// A loopback port nothing listens on, so a request to it fails at connect.
    fn closed_loopback_port() -> u16 {
        std::net::TcpListener::bind("127.0.0.1:0")
            .expect("bind a loopback port")
            .local_addr()
            .expect("local address")
            .port()
    }

    /// The error text must hold neither the userinfo nor the query of the
    /// endpoint, as sent and after the sanitizer the chat paths apply before
    /// logging.
    fn assert_no_endpoint_userinfo_or_query(text: &str) {
        let sanitized = crate::providers::sanitize_api_error(text);
        for surface in [text, sanitized.as_str()] {
            assert!(
                !surface.contains("secret") && !surface.contains("key=abc"),
                "the error text carries the endpoint userinfo or query: {surface}"
            );
        }
    }

    #[tokio::test]
    async fn chat_transport_error_omits_endpoint_userinfo_and_query() {
        let url = format!(
            "http://user:secret@127.0.0.1:{}/v1?key=abc",
            closed_loopback_port()
        );
        let p = OpenAiCompatibleProvider::new_no_responses_fallback(
            "custom",
            &url,
            Some("test-token"),
            AuthStyle::Bearer,
        );
        let err = p
            .chat_with_system(None, "hello", "model", 0.7)
            .await
            .expect_err("nothing listens on the port");
        assert_no_endpoint_userinfo_or_query(&err.to_string());
    }

    #[tokio::test]
    async fn responses_fallback_transport_error_omits_endpoint_userinfo_and_query() {
        let url = format!(
            "http://user:secret@127.0.0.1:{}/v1?key=abc",
            closed_loopback_port()
        );
        let p =
            OpenAiCompatibleProvider::new("custom", &url, Some("test-token"), AuthStyle::Bearer);
        let err = p
            .chat_with_system(None, "hello", "model", 0.7)
            .await
            .expect_err("nothing listens on the port");
        assert_no_endpoint_userinfo_or_query(&err.to_string());
    }

    #[tokio::test]
    async fn stream_transport_error_omits_endpoint_userinfo_and_query() {
        let url = format!(
            "http://user:secret@127.0.0.1:{}/v1?key=abc",
            closed_loopback_port()
        );
        let p = OpenAiCompatibleProvider::new_no_responses_fallback(
            "custom",
            &url,
            Some("test-token"),
            AuthStyle::Bearer,
        );
        let mut stream =
            p.stream_chat_with_system(None, "hello", "model", 0.7, StreamOptions::new(true));
        let text = match stream.next().await {
            Some(Err(error)) => error.to_string(),
            _ => panic!("a refused connection must reach the stream as an error"),
        };
        assert_no_endpoint_userinfo_or_query(&text);
    }

    #[test]
    fn request_serializes_correctly() {
        let req = ApiChatRequest {
            model: "llama-3.3-70b".to_string(),
            messages: vec![
                Message {
                    role: "system".to_string(),
                    content: "You are RantaiClaw".to_string(),
                },
                Message {
                    role: "user".to_string(),
                    content: "hello".to_string(),
                },
            ],
            temperature: 0.4,
            stream: Some(false),
            tools: None,
            tool_choice: None,
        };
        let json = serde_json::to_string(&req).unwrap();
        assert!(json.contains("llama-3.3-70b"));
        assert!(json.contains("system"));
        assert!(json.contains("user"));
        // tools/tool_choice should be omitted when None
        assert!(!json.contains("tools"));
        assert!(!json.contains("tool_choice"));
    }

    #[test]
    fn response_deserializes() {
        let json = r#"{"choices":[{"message":{"content":"Hello from Venice!"}}]}"#;
        let resp: ApiChatResponse = serde_json::from_str(json).unwrap();
        assert_eq!(
            resp.choices[0].message.content,
            Some("Hello from Venice!".to_string())
        );
    }

    #[test]
    fn response_empty_choices() {
        let json = r#"{"choices":[]}"#;
        let resp: ApiChatResponse = serde_json::from_str(json).unwrap();
        assert!(resp.choices.is_empty());
    }

    #[test]
    fn parse_chat_response_body_reports_sanitized_snippet() {
        let body = r#"{"choices":"invalid","api_key":"sk-test-secret-value"}"#;
        let err = parse_chat_response_body("custom", body).expect_err("payload should fail");
        let msg = err.to_string();

        assert!(msg.contains("custom API returned an unexpected chat-completions payload"));
        assert!(msg.contains("body="));
        assert!(msg.contains("[REDACTED]"));
        assert!(!msg.contains("sk-test-secret-value"));
    }

    #[test]
    fn parse_responses_response_body_reports_sanitized_snippet() {
        let body = r#"{"output_text":123,"api_key":"sk-another-secret"}"#;
        let err = parse_responses_response_body("custom", body).expect_err("payload should fail");
        let msg = err.to_string();

        assert!(msg.contains("custom Responses API returned an unexpected payload"));
        assert!(msg.contains("body="));
        assert!(msg.contains("[REDACTED]"));
        assert!(!msg.contains("sk-another-secret"));
    }

    #[test]
    fn x_api_key_auth_style() {
        let p = OpenAiCompatibleProvider::new(
            "moonshot",
            "https://api.moonshot.cn",
            Some("ms-key"),
            AuthStyle::XApiKey,
        );
        assert!(matches!(p.auth_header, AuthStyle::XApiKey));
    }

    #[test]
    fn custom_auth_style() {
        let p = OpenAiCompatibleProvider::new(
            "custom",
            "https://api.example.com",
            Some("key"),
            AuthStyle::Custom("X-Custom-Key".into()),
        );
        assert!(matches!(p.auth_header, AuthStyle::Custom(_)));
    }

    #[tokio::test]
    async fn all_compatible_providers_fail_without_key() {
        let providers = vec![
            make_provider("Venice", "https://api.venice.ai", None),
            make_provider("Moonshot", "https://api.moonshot.cn", None),
            make_provider("GLM", "https://open.bigmodel.cn", None),
            make_provider("MiniMax", "https://api.minimaxi.com/v1", None),
            make_provider("Groq", "https://api.groq.com/openai", None),
            make_provider("Mistral", "https://api.mistral.ai", None),
            make_provider("xAI", "https://api.x.ai", None),
            make_provider("Astrai", "https://as-trai.com/v1", None),
        ];

        for p in providers {
            let result = p.chat_with_system(None, "test", "model", 0.7).await;
            assert!(result.is_err(), "{} should fail without key", p.name);
            assert!(
                result.unwrap_err().to_string().contains("API key not set"),
                "{} error should mention key",
                p.name
            );
        }
    }

    #[test]
    fn responses_extracts_top_level_output_text() {
        let json = r#"{"output_text":"Hello from top-level","output":[]}"#;
        let response: ResponsesResponse = serde_json::from_str(json).unwrap();
        assert_eq!(
            extract_responses_text(response).as_deref(),
            Some("Hello from top-level")
        );
    }

    #[test]
    fn responses_extracts_nested_output_text() {
        let json =
            r#"{"output":[{"content":[{"type":"output_text","text":"Hello from nested"}]}]}"#;
        let response: ResponsesResponse = serde_json::from_str(json).unwrap();
        assert_eq!(
            extract_responses_text(response).as_deref(),
            Some("Hello from nested")
        );
    }

    #[test]
    fn responses_extracts_any_text_as_fallback() {
        let json = r#"{"output":[{"content":[{"type":"message","text":"Fallback text"}]}]}"#;
        let response: ResponsesResponse = serde_json::from_str(json).unwrap();
        assert_eq!(
            extract_responses_text(response).as_deref(),
            Some("Fallback text")
        );
    }

    #[test]
    fn build_responses_prompt_preserves_multi_turn_history() {
        let messages = vec![
            ChatMessage::system("policy"),
            ChatMessage::user("step 1"),
            ChatMessage::assistant("ack 1"),
            ChatMessage::tool("{\"result\":\"ok\"}"),
            ChatMessage::user("step 2"),
        ];

        let (instructions, input) = build_responses_prompt(&messages);

        assert_eq!(instructions.as_deref(), Some("policy"));
        assert_eq!(input.len(), 4);
        assert_eq!(input[0].role, "user");
        assert_eq!(input[0].content, "step 1");
        assert_eq!(input[1].role, "assistant");
        assert_eq!(input[1].content, "ack 1");
        assert_eq!(input[2].role, "assistant");
        assert_eq!(input[2].content, "{\"result\":\"ok\"}");
        assert_eq!(input[3].role, "user");
        assert_eq!(input[3].content, "step 2");
    }

    #[tokio::test]
    async fn chat_via_responses_requires_non_system_message() {
        let provider = make_provider("custom", "https://api.example.com", Some("test-key"));
        let err = provider
            .chat_via_responses("test-key", &[ChatMessage::system("policy")], "gpt-test")
            .await
            .expect_err("system-only fallback payload should fail");

        assert!(err
            .to_string()
            .contains("requires at least one non-system message"));
    }

    #[test]
    fn tool_call_function_name_falls_back_to_top_level_name() {
        let call: ToolCall = serde_json::from_value(serde_json::json!({
            "name": "memory_recall",
            "arguments": "{\"query\":\"latest roadmap\"}"
        }))
        .unwrap();

        assert_eq!(call.function_name().as_deref(), Some("memory_recall"));
    }

    #[test]
    fn tool_call_function_arguments_falls_back_to_parameters_object() {
        let call: ToolCall = serde_json::from_value(serde_json::json!({
            "name": "shell",
            "parameters": {"command": "pwd"}
        }))
        .unwrap();

        assert_eq!(
            call.function_arguments().as_deref(),
            Some("{\"command\":\"pwd\"}")
        );
    }

    #[test]
    fn tool_call_function_arguments_prefers_nested_function_field() {
        let call: ToolCall = serde_json::from_value(serde_json::json!({
            "name": "ignored_name",
            "arguments": "{\"query\":\"ignored\"}",
            "function": {
                "name": "memory_recall",
                "arguments": "{\"query\":\"preferred\"}"
            }
        }))
        .unwrap();

        assert_eq!(call.function_name().as_deref(), Some("memory_recall"));
        assert_eq!(
            call.function_arguments().as_deref(),
            Some("{\"query\":\"preferred\"}")
        );
    }

    // ----------------------------------------------------------
    // Custom endpoint path tests (Issue #114)
    // ----------------------------------------------------------

    #[test]
    fn chat_completions_url_standard_openai() {
        // Standard OpenAI-compatible providers get /chat/completions appended
        let p = make_provider("openai", "https://api.openai.com/v1", None);
        assert_eq!(
            p.chat_completions_url(),
            "https://api.openai.com/v1/chat/completions"
        );
    }

    #[test]
    fn chat_completions_url_trailing_slash() {
        // Trailing slash is stripped, then /chat/completions appended
        let p = make_provider("test", "https://api.example.com/v1/", None);
        assert_eq!(
            p.chat_completions_url(),
            "https://api.example.com/v1/chat/completions"
        );
    }

    #[test]
    fn chat_completions_url_volcengine_ark() {
        // VolcEngine ARK uses custom path - should use as-is
        let p = make_provider(
            "volcengine",
            "https://ark.cn-beijing.volces.com/api/coding/v3/chat/completions",
            None,
        );
        assert_eq!(
            p.chat_completions_url(),
            "https://ark.cn-beijing.volces.com/api/coding/v3/chat/completions"
        );
    }

    #[test]
    fn chat_completions_url_custom_full_endpoint() {
        // Custom provider with full endpoint path
        let p = make_provider(
            "custom",
            "https://my-api.example.com/v2/llm/chat/completions",
            None,
        );
        assert_eq!(
            p.chat_completions_url(),
            "https://my-api.example.com/v2/llm/chat/completions"
        );
    }

    #[test]
    fn chat_completions_url_requires_exact_suffix_match() {
        let p = make_provider(
            "custom",
            "https://my-api.example.com/v2/llm/chat/completions-proxy",
            None,
        );
        assert_eq!(
            p.chat_completions_url(),
            "https://my-api.example.com/v2/llm/chat/completions-proxy/chat/completions"
        );
    }

    #[test]
    fn models_url_for_base_appends_models_to_the_base_path() {
        assert_eq!(
            models_url_for_base("https://api.example.com/v1"),
            "https://api.example.com/v1/models"
        );
        assert_eq!(
            models_url_for_base("https://api.example.com/v1/"),
            "https://api.example.com/v1/models"
        );
    }

    #[test]
    fn models_url_for_base_replaces_a_full_chat_endpoint() {
        assert_eq!(
            models_url_for_base("https://ark.example.com/api/coding/v3/chat/completions"),
            "https://ark.example.com/api/coding/v3/models"
        );
        assert_eq!(
            models_url_for_base("https://api.example.com/v1/chat/completions/"),
            "https://api.example.com/v1/models"
        );
    }

    #[test]
    fn models_url_for_base_keeps_a_bare_origin_without_adding_v1() {
        // Chat posts to `<origin>/chat/completions` for a bare origin, so the
        // model list sits beside it at `<origin>/models`.
        assert_eq!(
            models_url_for_base("http://127.0.0.1:8080"),
            "http://127.0.0.1:8080/models"
        );
    }

    #[test]
    fn models_url_for_base_requires_the_exact_chat_suffix() {
        assert_eq!(
            models_url_for_base("https://api.example.com/v2/chat/completions-proxy"),
            "https://api.example.com/v2/chat/completions-proxy/models"
        );
    }

    /// A query in the base (`custom:http://host/v1?key=abc`) belongs to the
    /// request, not to the path: `/v1/models?key=abc`, never
    /// `/v1?key=abc/models`.
    #[test]
    fn models_url_for_base_keeps_a_query_out_of_the_path() {
        assert_eq!(
            models_url_for_base("http://127.0.0.1:8080/v1?key=abc"),
            "http://127.0.0.1:8080/v1/models?key=abc"
        );
    }

    #[test]
    fn models_url_for_base_keeps_the_query_when_replacing_a_full_chat_endpoint() {
        assert_eq!(
            models_url_for_base("https://ark.example.com/api/coding/v3/chat/completions?key=abc"),
            "https://ark.example.com/api/coding/v3/models?key=abc"
        );
    }

    /// Userinfo in the base stays in the URL: reqwest sends it as HTTP Basic,
    /// unchanged by how the path is joined.
    #[test]
    fn models_url_for_base_keeps_userinfo_and_query() {
        assert_eq!(
            models_url_for_base("http://user:pw@127.0.0.1:8080/v1?key=abc"),
            "http://user:pw@127.0.0.1:8080/v1/models?key=abc"
        );
    }

    #[test]
    fn chat_completions_url_keeps_a_query_out_of_the_path() {
        let p = make_provider("custom", "http://127.0.0.1:8080/v1?key=abc", None);
        assert_eq!(
            p.chat_completions_url(),
            "http://127.0.0.1:8080/v1/chat/completions?key=abc"
        );
    }

    /// Every `responses_url` branch keeps the query out of the path: the
    /// sibling of a full chat endpoint, an explicit API path, and a bare
    /// origin (which gets `/v1/responses`).
    #[test]
    fn responses_url_keeps_a_query_out_of_the_path() {
        let full_chat = make_provider(
            "custom",
            "https://api.example.com/v1/chat/completions?key=abc",
            None,
        );
        assert_eq!(
            full_chat.responses_url(),
            "https://api.example.com/v1/responses?key=abc"
        );

        let explicit_path = make_provider("custom", "https://api.example.com/v1?key=abc", None);
        assert_eq!(
            explicit_path.responses_url(),
            "https://api.example.com/v1/responses?key=abc"
        );

        let bare_origin = make_provider("custom", "http://127.0.0.1:8080?key=abc", None);
        assert_eq!(
            bare_origin.responses_url(),
            "http://127.0.0.1:8080/v1/responses?key=abc"
        );
    }

    /// The model list is the sibling of the chat endpoint for every base shape.
    #[test]
    fn models_url_for_base_is_the_sibling_of_the_chat_endpoint() {
        for base in [
            "https://api.example.com",
            "https://api.example.com/",
            "https://api.example.com/v1",
            "https://api.example.com/v1/",
            "https://api.example.com/api/coding/v3/chat/completions",
            "https://api.example.com/v2/chat/completions-proxy",
        ] {
            let chat = make_provider("test", base, None).chat_completions_url();
            let prefix = chat
                .strip_suffix("/chat/completions")
                .unwrap_or_else(|| panic!("chat url for {base} is {chat}"));
            assert_eq!(
                models_url_for_base(base),
                format!("{prefix}/models"),
                "{base}"
            );
        }
    }

    #[test]
    fn responses_url_standard() {
        // Standard providers get /v1/responses appended
        let p = make_provider("test", "https://api.example.com", None);
        assert_eq!(p.responses_url(), "https://api.example.com/v1/responses");
    }

    #[test]
    fn responses_url_custom_full_endpoint() {
        // Custom provider with full responses endpoint
        let p = make_provider(
            "custom",
            "https://my-api.example.com/api/v2/responses",
            None,
        );
        assert_eq!(
            p.responses_url(),
            "https://my-api.example.com/api/v2/responses"
        );
    }

    #[test]
    fn responses_url_requires_exact_suffix_match() {
        let p = make_provider(
            "custom",
            "https://my-api.example.com/api/v2/responses-proxy",
            None,
        );
        assert_eq!(
            p.responses_url(),
            "https://my-api.example.com/api/v2/responses-proxy/responses"
        );
    }

    #[test]
    fn responses_url_derives_from_chat_endpoint() {
        let p = make_provider(
            "custom",
            "https://my-api.example.com/api/v2/chat/completions",
            None,
        );
        assert_eq!(
            p.responses_url(),
            "https://my-api.example.com/api/v2/responses"
        );
    }

    #[test]
    fn responses_url_base_with_v1_no_duplicate() {
        let p = make_provider("test", "https://api.example.com/v1", None);
        assert_eq!(p.responses_url(), "https://api.example.com/v1/responses");
    }

    #[test]
    fn responses_url_non_v1_api_path_uses_raw_suffix() {
        let p = make_provider("test", "https://api.example.com/api/coding/v3", None);
        assert_eq!(
            p.responses_url(),
            "https://api.example.com/api/coding/v3/responses"
        );
    }

    #[test]
    fn chat_completions_url_without_v1() {
        // Provider configured without /v1 in base URL
        let p = make_provider("test", "https://api.example.com", None);
        assert_eq!(
            p.chat_completions_url(),
            "https://api.example.com/chat/completions"
        );
    }

    #[test]
    fn chat_completions_url_base_with_v1() {
        // Provider configured with /v1 in base URL
        let p = make_provider("test", "https://api.example.com/v1", None);
        assert_eq!(
            p.chat_completions_url(),
            "https://api.example.com/v1/chat/completions"
        );
    }

    // ----------------------------------------------------------
    // Provider-specific endpoint tests (Issue #167)
    // ----------------------------------------------------------

    #[test]
    fn chat_completions_url_zai() {
        // Z.AI uses /api/paas/v4 base path
        let p = make_provider("zai", "https://api.z.ai/api/paas/v4", None);
        assert_eq!(
            p.chat_completions_url(),
            "https://api.z.ai/api/paas/v4/chat/completions"
        );
    }

    #[test]
    fn chat_completions_url_minimax() {
        // MiniMax OpenAI-compatible endpoint requires /v1 base path.
        let p = make_provider("minimax", "https://api.minimaxi.com/v1", None);
        assert_eq!(
            p.chat_completions_url(),
            "https://api.minimaxi.com/v1/chat/completions"
        );
    }

    #[test]
    fn chat_completions_url_glm() {
        // GLM (BigModel) uses /api/paas/v4 base path
        let p = make_provider("glm", "https://open.bigmodel.cn/api/paas/v4", None);
        assert_eq!(
            p.chat_completions_url(),
            "https://open.bigmodel.cn/api/paas/v4/chat/completions"
        );
    }

    #[test]
    fn chat_completions_url_opencode() {
        // OpenCode Zen uses /zen/v1 base path
        let p = make_provider("opencode", "https://opencode.ai/zen/v1", None);
        assert_eq!(
            p.chat_completions_url(),
            "https://opencode.ai/zen/v1/chat/completions"
        );
    }

    #[test]
    fn parse_native_response_preserves_tool_call_id() {
        let message = ResponseMessage {
            content: None,
            tool_calls: Some(vec![ToolCall {
                id: Some("call_123".to_string()),
                kind: Some("function".to_string()),
                function: Some(Function {
                    name: Some("shell".to_string()),
                    arguments: Some(r#"{"command":"pwd"}"#.to_string()),
                }),
                name: None,
                arguments: None,
                parameters: None,
            }]),
            reasoning_content: None,
        };

        let parsed = OpenAiCompatibleProvider::parse_native_response(message);
        assert_eq!(parsed.tool_calls.len(), 1);
        assert_eq!(parsed.tool_calls[0].id, "call_123");
        assert_eq!(parsed.tool_calls[0].name, "shell");
    }

    #[test]
    fn convert_messages_for_native_maps_tool_result_payload() {
        let input = vec![
            ChatMessage::assistant(
                r#"{"content":"","tool_calls":[{"id":"call_abc","name":"foo","arguments":"{}"}]}"#,
            ),
            ChatMessage::tool(r#"{"tool_call_id":"call_abc","content":"done"}"#),
        ];

        let converted = OpenAiCompatibleProvider::convert_messages_for_native(&input);
        let tool = converted
            .iter()
            .find(|m| m.role == "tool")
            .expect("paired tool result is kept");
        assert_eq!(tool.tool_call_id.as_deref(), Some("call_abc"));
        assert_eq!(tool.content.as_deref(), Some("done"));
    }

    #[test]
    fn sanitize_tool_pairs_drops_orphans_keeps_paired() {
        let call = |id: &str| ToolCall {
            id: Some(id.to_string()),
            kind: Some("function".to_string()),
            function: Some(Function {
                name: Some("foo".to_string()),
                arguments: Some("{}".to_string()),
            }),
            name: None,
            arguments: None,
            parameters: None,
        };
        let tool_result = |id: &str| NativeMessage {
            role: "tool".to_string(),
            content: Some("ok".to_string()),
            tool_call_id: Some(id.to_string()),
            tool_calls: None,
        };
        let msgs = vec![
            NativeMessage {
                role: "assistant".to_string(),
                content: Some(String::new()),
                tool_call_id: None,
                tool_calls: Some(vec![call("call_keep")]),
            },
            tool_result("call_keep"),   // paired → kept
            tool_result("call_orphan"), // no emitting call → dropped
        ];

        let out = OpenAiCompatibleProvider::sanitize_tool_pairs(msgs);
        let tool_ids: Vec<_> = out
            .iter()
            .filter(|m| m.role == "tool")
            .filter_map(|m| m.tool_call_id.clone())
            .collect();
        assert_eq!(tool_ids, vec!["call_keep".to_string()]);
        assert!(out
            .iter()
            .any(|m| m.role == "assistant" && m.tool_calls.is_some()));
    }

    #[test]
    fn sanitize_tool_pairs_drops_unanswered_assistant_call_stub() {
        let msgs = vec![NativeMessage {
            role: "assistant".to_string(),
            content: Some(String::new()),
            tool_call_id: None,
            tool_calls: Some(vec![ToolCall {
                id: Some("call_unanswered".to_string()),
                kind: Some("function".to_string()),
                function: Some(Function {
                    name: Some("foo".to_string()),
                    arguments: Some("{}".to_string()),
                }),
                name: None,
                arguments: None,
                parameters: None,
            }]),
        }];
        // no matching tool result, and no text content → the empty tool-call stub is dropped
        let out = OpenAiCompatibleProvider::sanitize_tool_pairs(msgs);
        assert!(out.is_empty());
    }

    #[test]
    fn flatten_system_messages_merges_into_first_user() {
        let input = vec![
            ChatMessage::system("core policy"),
            ChatMessage::assistant("ack"),
            ChatMessage::system("delivery rules"),
            ChatMessage::user("hello"),
            ChatMessage::assistant("post-user"),
        ];

        let output = OpenAiCompatibleProvider::flatten_system_messages(&input);
        assert_eq!(output.len(), 3);
        assert_eq!(output[0].role, "assistant");
        assert_eq!(output[0].content, "ack");
        assert_eq!(output[1].role, "user");
        assert_eq!(output[1].content, "core policy\n\ndelivery rules\n\nhello");
        assert_eq!(output[2].role, "assistant");
        assert_eq!(output[2].content, "post-user");
        assert!(output.iter().all(|m| m.role != "system"));
    }

    #[test]
    fn flatten_system_messages_inserts_user_when_missing() {
        let input = vec![
            ChatMessage::system("core policy"),
            ChatMessage::assistant("ack"),
        ];

        let output = OpenAiCompatibleProvider::flatten_system_messages(&input);
        assert_eq!(output.len(), 2);
        assert_eq!(output[0].role, "user");
        assert_eq!(output[0].content, "core policy");
        assert_eq!(output[1].role, "assistant");
        assert_eq!(output[1].content, "ack");
    }

    #[test]
    fn strip_think_tags_drops_unclosed_block_suffix() {
        let input = "visible<think>hidden";
        assert_eq!(strip_think_tags(input), "visible");
    }

    #[test]
    fn filter_think_tags_does_not_panic_on_multibyte_tail() {
        // Regression: the partial-`<think>` window used `len()-N` (a byte offset) which could
        // land inside a multi-byte char (em-dash = 3 bytes) → slice panic / process abort.
        let mut in_think = false;
        let mut partial = String::new();
        let out = filter_think_tags(" — I'm", &mut in_think, &mut partial);
        assert_eq!(format!("{out}{partial}"), " — I'm");
        assert!(!in_think);
    }

    #[test]
    fn strip_think_tags_drops_orphan_closing_tag() {
        // MiniMax sometimes emits a bare `</think>` (its opening tag lives in a
        // separate reasoning field). Everything up to and including it is leaked
        // reasoning and must not surface.
        assert_eq!(strip_think_tags("</think>The answer."), "The answer.");
        assert_eq!(
            strip_think_tags("weighing options</think>Final answer"),
            "Final answer",
        );
        // A leading orphan followed by a normal paired block.
        assert_eq!(
            strip_think_tags("reasoning</think>A <think>more</think>B"),
            "A B",
        );
    }

    /// Feed `text` through `filter_think_tags` one char at a time to exercise
    /// chunk-boundary handling; returns the concatenated visible output. Mirrors
    /// the streaming caller, including its end-of-stream flush of a leftover
    /// literal partial when not inside a think block.
    fn stream_filter(text: &str) -> String {
        let mut in_think = false;
        let mut partial = String::new();
        let mut out = String::new();
        for ch in text.chars() {
            out.push_str(&filter_think_tags(
                &ch.to_string(),
                &mut in_think,
                &mut partial,
            ));
        }
        if !in_think && !partial.is_empty() {
            out.push_str(&partial);
        }
        out
    }

    #[test]
    fn filter_think_tags_strips_orphan_closing_tag() {
        // Single delta: a bare `</think>` (plus any reasoning tail in the same
        // buffer) is dropped, leaving only the answer.
        let mut in_think = false;
        let mut partial = String::new();
        assert_eq!(
            filter_think_tags("</think>Hello", &mut in_think, &mut partial),
            "Hello",
        );
        assert!(!in_think);
        let mut in_think = false;
        let mut partial = String::new();
        assert_eq!(
            filter_think_tags("mulling it over</think>Done", &mut in_think, &mut partial),
            "Done",
        );
    }

    #[test]
    fn filter_think_tags_orphan_close_split_across_chunks() {
        // A leading `</think>` split character-by-character is still stripped
        // (nothing real precedes it, so nothing leaks).
        assert_eq!(stream_filter("</think>answer"), "answer");
        // Normal paired blocks and plain text survive char-streaming unchanged.
        assert_eq!(stream_filter("A<think>hidden</think>B"), "AB");
        assert_eq!(stream_filter("plain text"), "plain text");
    }

    #[test]
    fn filter_think_tags_close_split_after_reasoning_survives() {
        // A `</think>` split across deltas AFTER reasoning text (`reasoning</th`
        // then `ink>ANSWER`) must not swallow the answer. Regression: the in_think
        // branch dropped the partial close, stayed stuck true, and lost the rest.
        let mut in_think = false;
        let mut partial = String::new();
        let out1 = filter_think_tags("<think>reasoning</th", &mut in_think, &mut partial);
        let out2 = filter_think_tags("ink>ANSWER", &mut in_think, &mut partial);
        assert_eq!(
            format!("{out1}{out2}"),
            "ANSWER",
            "answer after a boundary-split </think> must survive"
        );
        assert!(
            !in_think,
            "in_think must clear once the split close completes"
        );

        // Multi-block: visible X survives; the second block's split close (…</thin
        // + k>) must still resolve so Y survives too.
        let mut in_think = false;
        let mut partial = String::new();
        let a = filter_think_tags(
            "<think>a</think>X<think>b</thin",
            &mut in_think,
            &mut partial,
        );
        let b = filter_think_tags("k>Y", &mut in_think, &mut partial);
        assert_eq!(format!("{a}{b}"), "XY");
        assert!(!in_think);
    }

    #[test]
    fn filter_think_tags_flushes_trailing_tag_like_literal_at_stream_end() {
        // An answer ending in bytes that look like the start of a tag (`<`, `</`,
        // `</th`) must not be truncated: at end of stream the buffered literal is
        // flushed. (Regression for the missing end-of-stream flush.)
        assert_eq!(stream_filter("The value is <"), "The value is <");
        assert_eq!(stream_filter("compare a < b"), "compare a < b");
        assert_eq!(stream_filter("close with </th"), "close with </th");
    }

    #[test]
    fn native_tool_schema_unsupported_detection_is_precise() {
        assert!(OpenAiCompatibleProvider::is_native_tool_schema_unsupported(
            reqwest::StatusCode::BAD_REQUEST,
            "unknown parameter: tools"
        ));
        assert!(
            !OpenAiCompatibleProvider::is_native_tool_schema_unsupported(
                reqwest::StatusCode::UNAUTHORIZED,
                "unknown parameter: tools"
            )
        );
    }

    #[test]
    fn prompt_guided_tool_fallback_injects_system_instruction() {
        let input = vec![ChatMessage::user("check status")];
        let tools = vec![crate::tools::ToolSpec {
            name: "shell_exec".to_string(),
            description: "Execute shell command".to_string(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "command": { "type": "string" }
                },
                "required": ["command"]
            }),
        }];

        let output =
            OpenAiCompatibleProvider::with_prompt_guided_tool_instructions(&input, Some(&tools));
        assert!(!output.is_empty());
        assert_eq!(output[0].role, "system");
        assert!(output[0].content.contains("Available Tools"));
        assert!(output[0].content.contains("shell_exec"));
    }

    #[tokio::test]
    async fn warmup_without_key_is_noop() {
        let provider = make_provider("test", "https://example.com", None);
        let result = provider.warmup().await;
        assert!(result.is_ok());
    }

    // ══════════════════════════════════════════════════════════
    // Native tool calling tests
    // ══════════════════════════════════════════════════════════

    #[test]
    fn capabilities_reports_native_tool_calling() {
        let p = make_provider("test", "https://example.com", None);
        let caps = <OpenAiCompatibleProvider as Provider>::capabilities(&p);
        assert!(caps.native_tool_calling);
    }

    #[test]
    fn tool_specs_convert_to_openai_format() {
        let specs = vec![crate::tools::ToolSpec {
            name: "shell".to_string(),
            description: "Run shell command".to_string(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {"command": {"type": "string"}},
                "required": ["command"]
            }),
        }];

        let tools = OpenAiCompatibleProvider::tool_specs_to_openai_format(&specs);
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0]["type"], "function");
        assert_eq!(tools[0]["function"]["name"], "shell");
        assert_eq!(tools[0]["function"]["description"], "Run shell command");
        assert_eq!(tools[0]["function"]["parameters"]["required"][0], "command");
    }

    #[test]
    fn request_serializes_with_tools() {
        let tools = vec![serde_json::json!({
            "type": "function",
            "function": {
                "name": "get_weather",
                "description": "Get weather for a location",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "location": {"type": "string"}
                    }
                }
            }
        })];

        let req = ApiChatRequest {
            model: "test-model".to_string(),
            messages: vec![Message {
                role: "user".to_string(),
                content: "What is the weather?".to_string(),
            }],
            temperature: 0.7,
            stream: Some(false),
            tools: Some(tools),
            tool_choice: Some("auto".to_string()),
        };
        let json = serde_json::to_string(&req).unwrap();
        assert!(json.contains("\"tools\""));
        assert!(json.contains("get_weather"));
        assert!(json.contains("\"tool_choice\":\"auto\""));
    }

    #[test]
    fn response_with_tool_calls_deserializes() {
        let json = r#"{
            "choices": [{
                "message": {
                    "content": null,
                    "tool_calls": [{
                        "type": "function",
                        "function": {
                            "name": "get_weather",
                            "arguments": "{\"location\":\"London\"}"
                        }
                    }]
                }
            }]
        }"#;

        let resp: ApiChatResponse = serde_json::from_str(json).unwrap();
        let msg = &resp.choices[0].message;
        assert!(msg.content.is_none());
        let tool_calls = msg.tool_calls.as_ref().unwrap();
        assert_eq!(tool_calls.len(), 1);
        assert_eq!(
            tool_calls[0].function.as_ref().unwrap().name.as_deref(),
            Some("get_weather")
        );
        assert_eq!(
            tool_calls[0]
                .function
                .as_ref()
                .unwrap()
                .arguments
                .as_deref(),
            Some("{\"location\":\"London\"}")
        );
    }

    #[test]
    fn response_with_multiple_tool_calls() {
        let json = r#"{
            "choices": [{
                "message": {
                    "content": "I'll check both.",
                    "tool_calls": [
                        {
                            "type": "function",
                            "function": {
                                "name": "get_weather",
                                "arguments": "{\"location\":\"London\"}"
                            }
                        },
                        {
                            "type": "function",
                            "function": {
                                "name": "get_time",
                                "arguments": "{\"timezone\":\"UTC\"}"
                            }
                        }
                    ]
                }
            }]
        }"#;

        let resp: ApiChatResponse = serde_json::from_str(json).unwrap();
        let msg = &resp.choices[0].message;
        assert_eq!(msg.content.as_deref(), Some("I'll check both."));
        let tool_calls = msg.tool_calls.as_ref().unwrap();
        assert_eq!(tool_calls.len(), 2);
        assert_eq!(
            tool_calls[0].function.as_ref().unwrap().name.as_deref(),
            Some("get_weather")
        );
        assert_eq!(
            tool_calls[1].function.as_ref().unwrap().name.as_deref(),
            Some("get_time")
        );
    }

    #[tokio::test]
    async fn chat_with_tools_fails_without_key() {
        let p = make_provider("TestProvider", "https://example.com", None);
        let messages = vec![ChatMessage {
            role: "user".to_string(),
            content: "hello".to_string(),
        }];
        let tools = vec![serde_json::json!({
            "type": "function",
            "function": {
                "name": "test_tool",
                "description": "A test tool",
                "parameters": {}
            }
        })];

        let result = p.chat_with_tools(&messages, &tools, "model", 0.7).await;
        assert!(result.is_err());
        assert!(result
            .unwrap_err()
            .to_string()
            .contains("TestProvider: API key not set"));
    }

    #[test]
    fn response_with_no_tool_calls_has_empty_vec() {
        let json = r#"{"choices":[{"message":{"content":"Just text, no tools."}}]}"#;
        let resp: ApiChatResponse = serde_json::from_str(json).unwrap();
        let msg = &resp.choices[0].message;
        assert_eq!(msg.content.as_deref(), Some("Just text, no tools."));
        assert!(msg.tool_calls.is_none());
    }

    #[test]
    fn flatten_system_messages_merges_into_first_user_and_removes_system_roles() {
        let messages = vec![
            ChatMessage::system("System A"),
            ChatMessage::assistant("Earlier assistant turn"),
            ChatMessage::system("System B"),
            ChatMessage::user("User turn"),
            ChatMessage::tool(r#"{"ok":true}"#),
        ];

        let flattened = OpenAiCompatibleProvider::flatten_system_messages(&messages);
        assert_eq!(flattened.len(), 3);
        assert_eq!(flattened[0].role, "assistant");
        assert_eq!(
            flattened[1].content,
            "System A\n\nSystem B\n\nUser turn".to_string()
        );
        assert_eq!(flattened[1].role, "user");
        assert_eq!(flattened[2].role, "tool");
        assert!(!flattened.iter().any(|m| m.role == "system"));
    }

    #[test]
    fn flatten_system_messages_inserts_synthetic_user_when_no_user_exists() {
        let messages = vec![
            ChatMessage::assistant("Assistant only"),
            ChatMessage::system("Synthetic system"),
        ];

        let flattened = OpenAiCompatibleProvider::flatten_system_messages(&messages);
        assert_eq!(flattened.len(), 2);
        assert_eq!(flattened[0].role, "user");
        assert_eq!(flattened[0].content, "Synthetic system");
        assert_eq!(flattened[1].role, "assistant");
    }

    #[test]
    fn strip_think_tags_removes_multiple_blocks_with_surrounding_text() {
        let input = "Answer A <think>hidden 1</think> and B <think>hidden 2</think> done";
        let output = strip_think_tags(input);
        assert_eq!(output, "Answer A  and B  done");
    }

    #[test]
    fn strip_think_tags_drops_tail_for_unclosed_block() {
        let input = "Visible<think>hidden tail";
        let output = strip_think_tags(input);
        assert_eq!(output, "Visible");
    }

    // ----------------------------------------------------------
    // Reasoning model fallback tests (reasoning_content)
    // ----------------------------------------------------------

    #[test]
    fn reasoning_content_fallback_when_content_empty() {
        // Reasoning models (Qwen3, GLM-4) return content: "" with reasoning_content populated
        let json = r#"{"choices":[{"message":{"content":"","reasoning_content":"Thinking output here"}}]}"#;
        let resp: ApiChatResponse = serde_json::from_str(json).unwrap();
        let msg = &resp.choices[0].message;
        assert_eq!(msg.effective_content(), "Thinking output here");
    }

    #[test]
    fn reasoning_content_fallback_when_content_null() {
        // Some models may return content: null with reasoning_content
        let json =
            r#"{"choices":[{"message":{"content":null,"reasoning_content":"Fallback text"}}]}"#;
        let resp: ApiChatResponse = serde_json::from_str(json).unwrap();
        let msg = &resp.choices[0].message;
        assert_eq!(msg.effective_content(), "Fallback text");
    }

    #[test]
    fn reasoning_content_fallback_when_content_missing() {
        // content field absent entirely, reasoning_content present
        let json = r#"{"choices":[{"message":{"reasoning_content":"Only reasoning"}}]}"#;
        let resp: ApiChatResponse = serde_json::from_str(json).unwrap();
        let msg = &resp.choices[0].message;
        assert_eq!(msg.effective_content(), "Only reasoning");
    }

    #[test]
    fn reasoning_content_not_used_when_content_present() {
        // Normal model: content populated, reasoning_content should be ignored
        let json = r#"{"choices":[{"message":{"content":"Normal response","reasoning_content":"Should be ignored"}}]}"#;
        let resp: ApiChatResponse = serde_json::from_str(json).unwrap();
        let msg = &resp.choices[0].message;
        assert_eq!(msg.effective_content(), "Normal response");
    }

    #[test]
    fn reasoning_content_used_when_content_only_think_tags() {
        let json = r#"{"choices":[{"message":{"content":"<think>secret</think>","reasoning_content":"Fallback text"}}]}"#;
        let resp: ApiChatResponse = serde_json::from_str(json).unwrap();
        let msg = &resp.choices[0].message;
        assert_eq!(msg.effective_content(), "Fallback text");
        assert_eq!(
            msg.effective_content_optional().as_deref(),
            Some("Fallback text")
        );
    }

    #[test]
    fn reasoning_content_both_absent_returns_empty() {
        // Neither content nor reasoning_content - returns empty string
        let json = r#"{"choices":[{"message":{}}]}"#;
        let resp: ApiChatResponse = serde_json::from_str(json).unwrap();
        let msg = &resp.choices[0].message;
        assert_eq!(msg.effective_content(), "");
    }

    #[test]
    fn reasoning_content_ignored_by_normal_models() {
        // Standard response without reasoning_content still works
        let json = r#"{"choices":[{"message":{"content":"Hello from Venice!"}}]}"#;
        let resp: ApiChatResponse = serde_json::from_str(json).unwrap();
        let msg = &resp.choices[0].message;
        assert!(msg.reasoning_content.is_none());
        assert_eq!(msg.effective_content(), "Hello from Venice!");
    }

    // ----------------------------------------------------------
    // SSE streaming reasoning_content fallback tests
    // ----------------------------------------------------------

    #[test]
    fn parse_sse_line_with_content() {
        let line = r#"data: {"choices":[{"delta":{"content":"hello"}}]}"#;
        let result = parse_sse_line(line).unwrap();
        assert_eq!(result, Some("hello".to_string()));
    }

    #[test]
    fn parse_sse_line_with_reasoning_content() {
        let line = r#"data: {"choices":[{"delta":{"reasoning_content":"thinking..."}}]}"#;
        let result = parse_sse_line(line).unwrap();
        assert_eq!(result, Some("thinking...".to_string()));
    }

    #[test]
    fn parse_sse_line_with_both_prefers_content() {
        let line = r#"data: {"choices":[{"delta":{"content":"real answer","reasoning_content":"thinking..."}}]}"#;
        let result = parse_sse_line(line).unwrap();
        assert_eq!(result, Some("real answer".to_string()));
    }

    #[test]
    fn parse_sse_line_with_empty_content_falls_back_to_reasoning_content() {
        let line =
            r#"data: {"choices":[{"delta":{"content":"","reasoning_content":"thinking..."}}]}"#;
        let result = parse_sse_line(line).unwrap();
        assert_eq!(result, Some("thinking...".to_string()));
    }

    #[test]
    fn parse_sse_line_done_sentinel() {
        let line = "data: [DONE]";
        let result = parse_sse_line(line).unwrap();
        assert_eq!(result, None);
    }

    // ── v0.6.58: tool-call streaming ────────────────────────────────────
    //
    // The accumulator's contract is the hard part — fragments arrive
    // out-of-order, `id`/`name` come once per index, and `arguments`
    // streams as raw JSON-string chunks that MUST concatenate in
    // arrival order. These tests pin the exact behaviour the
    // chat_stream loop depends on.

    #[test]
    fn parse_sse_line_full_extracts_text_only() {
        let line = r#"data: {"choices":[{"delta":{"content":"hello"}}]}"#;
        let parsed = parse_sse_line_full(line).unwrap().unwrap();
        assert_eq!(parsed.text.as_deref(), Some("hello"));
        assert!(parsed.tool_calls.is_none());
    }

    #[test]
    fn parse_sse_line_full_extracts_tool_call_first_fragment() {
        // First fragment for a given index always carries id + name;
        // arguments may start as empty string or a partial JSON prefix.
        let line = r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_abc","type":"function","function":{"name":"read_file","arguments":""}}]}}]}"#;
        let parsed = parse_sse_line_full(line).unwrap().unwrap();
        assert!(parsed.text.is_none() || parsed.text.as_deref() == Some(""));
        let deltas = parsed.tool_calls.unwrap();
        assert_eq!(deltas.len(), 1);
        assert_eq!(deltas[0].index, Some(0));
        assert_eq!(deltas[0].id.as_deref(), Some("call_abc"));
        let func = deltas[0].function.as_ref().unwrap();
        assert_eq!(func.name.as_deref(), Some("read_file"));
        assert_eq!(func.arguments.as_deref(), Some(""));
    }

    #[test]
    fn parse_sse_line_full_extracts_tool_call_argument_fragment() {
        // Continuation fragment: only `function.arguments` set.
        let line = r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"path\":\"src/"}}]}}]}"#;
        let parsed = parse_sse_line_full(line).unwrap().unwrap();
        let deltas = parsed.tool_calls.unwrap();
        assert_eq!(deltas[0].index, Some(0));
        assert!(deltas[0].id.is_none());
        let func = deltas[0].function.as_ref().unwrap();
        assert!(func.name.is_none());
        assert_eq!(func.arguments.as_deref(), Some("{\"path\":\"src/"));
    }

    #[test]
    fn drain_tool_accumulator_reassembles_multi_fragment_call() {
        use std::collections::BTreeMap;
        // Simulate three fragments for index=0: id+name+empty-args,
        // then two argument chunks. End state must be one ProviderToolCall
        // with the full concatenated JSON.
        let mut acc: BTreeMap<u32, ToolCallAccumulator> = BTreeMap::new();
        let entry = acc.entry(0).or_default();
        entry.id = Some("call_abc".to_string());
        entry.name = Some("read_file".to_string());
        entry.arguments.push_str("");
        entry.arguments.push_str("{\"path\":\"src/");
        entry.arguments.push_str("main.rs\"}");

        let out = drain_tool_accumulator(acc);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].id, "call_abc");
        assert_eq!(out[0].name, "read_file");
        assert_eq!(out[0].arguments, r#"{"path":"src/main.rs"}"#);
    }

    #[test]
    fn drain_tool_accumulator_preserves_index_order() {
        use std::collections::BTreeMap;
        // Parallel tool calls: index 1 fragment arrives before index 0.
        // Final Vec must be index-ordered (0, then 1) because the
        // agent loop uses position to round-trip tool_call_id.
        let mut acc: BTreeMap<u32, ToolCallAccumulator> = BTreeMap::new();
        let e1 = acc.entry(1).or_default();
        e1.id = Some("call_second".to_string());
        e1.name = Some("write_file".to_string());
        e1.arguments.push_str("{}");
        let e0 = acc.entry(0).or_default();
        e0.id = Some("call_first".to_string());
        e0.name = Some("read_file".to_string());
        e0.arguments.push_str("{}");

        let out = drain_tool_accumulator(acc);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].id, "call_first");
        assert_eq!(out[1].id, "call_second");
    }

    #[test]
    fn drain_tool_accumulator_normalises_empty_arguments_to_object() {
        use std::collections::BTreeMap;
        // Some providers emit zero-arg tool calls with literal "" for
        // arguments. The agent loop's `serde_json::from_str` would
        // bail; normalise to "{}" so a nullary call still parses.
        let mut acc: BTreeMap<u32, ToolCallAccumulator> = BTreeMap::new();
        let entry = acc.entry(0).or_default();
        entry.id = Some("call_x".to_string());
        entry.name = Some("ping".to_string());

        let out = drain_tool_accumulator(acc);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].arguments, "{}");
    }

    #[test]
    fn drain_tool_accumulator_skips_entries_missing_name() {
        use std::collections::BTreeMap;
        // Defensive: if a stream got truncated before the function.name
        // chunk arrived, the entry is unusable — drop it rather than
        // ship a tool call with empty name (which the agent dispatcher
        // would fail to resolve anyway, producing a worse UX).
        let mut acc: BTreeMap<u32, ToolCallAccumulator> = BTreeMap::new();
        let entry = acc.entry(0).or_default();
        entry.id = Some("call_truncated".to_string());
        entry.arguments.push_str("{\"path\":\"...");

        let out = drain_tool_accumulator(acc);
        assert!(
            out.is_empty(),
            "truncated calls without a name should be dropped"
        );
    }

    #[test]
    fn parse_sse_line_full_handles_mixed_text_and_tool_call_in_same_chunk() {
        // Per OpenAI spec, a delta CAN carry both content and
        // tool_calls in a single chunk (rare but allowed). Verify
        // both fields are populated independently.
        let line = r#"data: {"choices":[{"delta":{"content":"calling tool","tool_calls":[{"index":0,"function":{"arguments":"\"end\""}}]}}]}"#;
        let parsed = parse_sse_line_full(line).unwrap().unwrap();
        assert_eq!(parsed.text.as_deref(), Some("calling tool"));
        let deltas = parsed.tool_calls.unwrap();
        assert_eq!(deltas.len(), 1);
        assert_eq!(
            deltas[0].function.as_ref().unwrap().arguments.as_deref(),
            Some("\"end\"")
        );
    }

    #[test]
    fn push_decoded_reassembles_utf8_char_split_across_chunks() {
        // "🦀" = [0xF0, 0x9F, 0xA6, 0x80], split mid-codepoint across two chunks.
        let mut pending: Vec<u8> = Vec::new();
        let mut out = String::new();
        push_decoded(&mut pending, &[0xF0, 0x9F], &mut out);
        // Nothing decodable yet; the whole prefix is an incomplete sequence.
        assert!(out.is_empty());
        assert_eq!(pending, vec![0xF0, 0x9F]);
        push_decoded(&mut pending, &[0xA6, 0x80], &mut out);
        assert_eq!(out, "🦀");
        assert!(pending.is_empty());
    }

    #[test]
    fn push_decoded_reassembles_cjk_char_split_across_chunks() {
        // "中" = [0xE4, 0xB8, 0xAD], split after the first byte.
        let mut pending: Vec<u8> = Vec::new();
        let mut out = String::new();
        push_decoded(&mut pending, &[0xE4], &mut out);
        assert!(out.is_empty());
        push_decoded(&mut pending, &[0xB8, 0xAD], &mut out);
        assert_eq!(out, "中");
        assert!(pending.is_empty());
    }

    #[test]
    fn push_decoded_ascii_unaffected() {
        let mut pending: Vec<u8> = Vec::new();
        let mut out = String::new();
        push_decoded(&mut pending, b"hello world", &mut out);
        assert_eq!(out, "hello world");
        assert!(pending.is_empty());
    }

    #[test]
    fn push_decoded_trailing_incomplete_at_stream_end() {
        // A truncated response ends mid-codepoint; the caller must be able
        // to flush what's left without panicking (lossy decode, U+FFFD for
        // the byte(s) that never completed).
        let mut pending: Vec<u8> = Vec::new();
        let mut out = String::new();
        push_decoded(&mut pending, b"hi ", &mut out);
        push_decoded(&mut pending, &[0xE4, 0xB8], &mut out); // incomplete "中"
        assert_eq!(out, "hi ");
        assert_eq!(pending, vec![0xE4, 0xB8]);
        // Simulate the end-of-stream flush from `chat_stream`.
        out.push_str(&String::from_utf8_lossy(&pending));
        assert_eq!(out, "hi \u{FFFD}");
    }

    // ----------------------------------------------------------
    // Reasoning is never the text of a response that also has a
    // tool call or real content. Driven through the real provider
    // against a mock endpoint, so the wire body is what a
    // reasoning model sends.
    // ----------------------------------------------------------

    const REASONING: &str = "The user asked me to read the file. Let me call the tool.";

    fn lookup_tool_spec() -> crate::tools::ToolSpec {
        crate::tools::ToolSpec {
            name: "lookup".to_string(),
            description: "Looks something up".to_string(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": { "q": { "type": "string" } }
            }),
        }
    }

    fn chat_completion_body(message: serde_json::Value) -> serde_json::Value {
        serde_json::json!({
            "choices": [{ "index": 0, "message": message, "finish_reason": "stop" }]
        })
    }

    fn lookup_tool_call() -> serde_json::Value {
        serde_json::json!({
            "id": "call_1",
            "type": "function",
            "function": { "name": "lookup", "arguments": "{\"q\":\"x\"}" }
        })
    }

    async fn endpoint_answering(
        body: serde_json::Value,
    ) -> (wiremock::MockServer, OpenAiCompatibleProvider) {
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::method("POST"))
            .and(wiremock::matchers::path("/chat/completions"))
            .respond_with(wiremock::ResponseTemplate::new(200).set_body_json(body))
            .mount(&server)
            .await;
        let provider = OpenAiCompatibleProvider::new_no_responses_fallback(
            "mock-reasoner",
            &server.uri(),
            Some("test-key"),
            AuthStyle::Bearer,
        );
        (server, provider)
    }

    async fn chat_once(provider: &OpenAiCompatibleProvider) -> ProviderChatResponse {
        let messages = [ChatMessage::user("read it")];
        let tools = [lookup_tool_spec()];
        provider
            .chat(
                ProviderChatRequest {
                    messages: &messages,
                    tools: Some(&tools),
                },
                "mock-model",
                0.0,
            )
            .await
            .expect("the mock answers")
    }

    #[tokio::test]
    async fn chat_reports_the_usage_the_endpoint_sent() {
        let mut body = chat_completion_body(serde_json::json!({
            "role": "assistant",
            "content": "ok",
        }));
        body["usage"] = serde_json::json!({
            "prompt_tokens": 10,
            "completion_tokens": 5,
            "total_tokens": 15
        });
        let (_server, provider) = endpoint_answering(body).await;

        let usage = chat_once(&provider).await.usage.expect("usage is reported");
        assert_eq!(usage.input_tokens, 10);
        assert_eq!(usage.output_tokens, 5);
        assert_eq!(usage.total_tokens, 15);
    }

    /// A `custom:` base whose URL carries a query (`?key=abc`) reaches the
    /// right path: the query is not part of the path, so the request goes to
    /// `/v1/chat/completions?key=abc`, and it carries the SAME Bearer
    /// credential a base without a query sends — the URL key must not become
    /// (or replace) the Authorization header.
    #[tokio::test]
    async fn chat_reaches_the_path_of_a_base_whose_url_carries_a_query() {
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::method("POST"))
            .and(wiremock::matchers::path("/v1/chat/completions"))
            .and(wiremock::matchers::query_param("key", "abc"))
            .respond_with(
                wiremock::ResponseTemplate::new(200).set_body_json(chat_completion_body(
                    serde_json::json!({
                        "role": "assistant",
                        "content": "ok",
                    }),
                )),
            )
            .mount(&server)
            .await;

        let base = format!("{}/v1?key=abc", server.uri());
        let provider = OpenAiCompatibleProvider::new_no_responses_fallback(
            "custom",
            &base,
            Some("test-key"),
            AuthStyle::Bearer,
        );

        chat_once(&provider)
            .await
            .text
            .expect("the mock matched path and query");

        let requests = server.received_requests().await.expect("requests");
        assert_eq!(requests.len(), 1, "exactly one matched request");
        let auth = requests[0]
            .headers
            .get("authorization")
            .expect("the Authorization header is sent")
            .to_str()
            .expect("header is ascii");
        assert_eq!(auth, "Bearer test-key", "the credential is unchanged");
    }

    #[tokio::test]
    async fn chat_without_a_usage_block_reports_none() {
        let (_server, provider) = endpoint_answering(chat_completion_body(serde_json::json!({
            "role": "assistant",
            "content": "ok",
        })))
        .await;

        assert!(chat_once(&provider).await.usage.is_none());
    }

    #[tokio::test]
    async fn chat_all_zero_usage_reports_none() {
        let mut body = chat_completion_body(serde_json::json!({
            "role": "assistant",
            "content": "ok",
        }));
        body["usage"] = serde_json::json!({
            "prompt_tokens": 0,
            "completion_tokens": 0,
            "total_tokens": 0
        });
        let (_server, provider) = endpoint_answering(body).await;

        assert!(chat_once(&provider).await.usage.is_none());
    }

    #[tokio::test]
    async fn chat_drops_reasoning_when_the_response_has_a_tool_call() {
        let (_server, provider) = endpoint_answering(chat_completion_body(serde_json::json!({
            "role": "assistant",
            "content": "",
            "reasoning_content": REASONING,
            "tool_calls": [lookup_tool_call()],
        })))
        .await;

        let response = chat_once(&provider).await;

        assert_eq!(response.tool_calls.len(), 1, "response was {response:?}");
        assert_eq!(response.tool_calls[0].name, "lookup");
        assert_eq!(response.text, None, "reasoning became text: {response:?}");
    }

    #[tokio::test]
    async fn chat_keeps_the_content_written_next_to_a_tool_call_and_drops_reasoning() {
        let (_server, provider) = endpoint_answering(chat_completion_body(serde_json::json!({
            "role": "assistant",
            "content": "Checking that now.",
            "reasoning_content": REASONING,
            "tool_calls": [lookup_tool_call()],
        })))
        .await;

        let response = chat_once(&provider).await;

        assert_eq!(response.tool_calls.len(), 1);
        assert_eq!(response.text.as_deref(), Some("Checking that now."));
    }

    #[tokio::test]
    async fn chat_still_answers_with_reasoning_when_there_is_nothing_else() {
        let (_server, provider) = endpoint_answering(chat_completion_body(serde_json::json!({
            "role": "assistant",
            "content": "",
            "reasoning_content": REASONING,
        })))
        .await;

        let response = chat_once(&provider).await;

        assert!(response.tool_calls.is_empty());
        assert_eq!(response.text.as_deref(), Some(REASONING));
    }

    #[tokio::test]
    async fn chat_prefers_content_over_reasoning() {
        let (_server, provider) = endpoint_answering(chat_completion_body(serde_json::json!({
            "role": "assistant",
            "content": "1 line.",
            "reasoning_content": REASONING,
        })))
        .await;

        let response = chat_once(&provider).await;

        assert_eq!(response.text.as_deref(), Some("1 line."));
    }

    #[tokio::test]
    async fn chat_with_tools_drops_reasoning_when_the_response_has_a_tool_call() {
        let (_server, provider) = endpoint_answering(chat_completion_body(serde_json::json!({
            "role": "assistant",
            "content": "",
            "reasoning_content": REASONING,
            "tool_calls": [lookup_tool_call()],
        })))
        .await;

        let response = provider
            .chat_with_tools(
                &[ChatMessage::user("read it")],
                &[serde_json::json!({
                    "type": "function",
                    "function": { "name": "lookup", "description": "d", "parameters": {} }
                })],
                "mock-model",
                0.0,
            )
            .await
            .expect("the mock answers");

        assert_eq!(response.tool_calls.len(), 1, "response was {response:?}");
        assert_eq!(response.text, None, "reasoning became text: {response:?}");
    }

    /// With a tool call in the message, the history paths hand the whole
    /// message back as JSON for the loop's parser. The reasoning field must
    /// not ride along in that string.
    #[tokio::test]
    async fn chat_with_history_does_not_hand_back_reasoning_next_to_tool_calls() {
        let (_server, provider) = endpoint_answering(chat_completion_body(serde_json::json!({
            "role": "assistant",
            "content": "",
            "reasoning_content": REASONING,
            "tool_calls": [lookup_tool_call()],
        })))
        .await;

        let raw = provider
            .chat_with_history(&[ChatMessage::user("read it")], "mock-model", 0.0)
            .await
            .expect("the mock answers");

        assert!(raw.contains("lookup"), "the tool call is kept: {raw}");
        assert!(!raw.contains(REASONING), "reasoning was returned: {raw}");
    }

    fn sse_body(events: &[serde_json::Value]) -> String {
        let mut body = String::new();
        for event in events {
            body.push_str("data: ");
            body.push_str(&event.to_string());
            body.push_str("\n\n");
        }
        body.push_str("data: [DONE]\n\n");
        body
    }

    fn delta(delta: serde_json::Value) -> serde_json::Value {
        serde_json::json!({ "choices": [{ "index": 0, "delta": delta }] })
    }

    async fn stream_once(events: &[serde_json::Value]) -> ProviderChatResponse {
        stream_once_with(events, false).await
    }

    /// `hang_up` drops the receiving end before the stream starts, as a
    /// consumer that went away does.
    async fn stream_once_with(events: &[serde_json::Value], hang_up: bool) -> ProviderChatResponse {
        stream_collecting(events, hang_up).await.response
    }

    /// One `chat_stream` call: what it returned, and every piece it sent on
    /// `text_tx`, in order. The invariant under test is that the pieces joined
    /// equal the returned text.
    struct Streamed {
        response: ProviderChatResponse,
        pieces: Vec<String>,
    }

    impl Streamed {
        fn pieces_joined(&self) -> String {
            self.pieces.concat()
        }
    }

    async fn stream_collecting(events: &[serde_json::Value], hang_up: bool) -> Streamed {
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::method("POST"))
            .and(wiremock::matchers::path("/chat/completions"))
            .respond_with(
                wiremock::ResponseTemplate::new(200)
                    .set_body_raw(sse_body(events).into_bytes(), "text/event-stream"),
            )
            .mount(&server)
            .await;
        let provider = OpenAiCompatibleProvider::new_no_responses_fallback(
            "mock-reasoner",
            &server.uri(),
            Some("test-key"),
            AuthStyle::Bearer,
        );
        let messages = [ChatMessage::user("read it")];
        let tools = [lookup_tool_spec()];
        let (tx, rx) = tokio::sync::mpsc::channel::<String>(64);
        let mut rx = (!hang_up).then_some(rx);
        let response = provider
            .chat_stream(
                ProviderChatRequest {
                    messages: &messages,
                    tools: Some(&tools),
                },
                "mock-model",
                0.0,
                tx,
            )
            .await
            .expect("the mock streams");
        let mut pieces = Vec::new();
        if let Some(rx) = rx.as_mut() {
            while let Ok(piece) = rx.try_recv() {
                pieces.push(piece);
            }
        }
        Streamed { response, pieces }
    }

    /// A final usage-only chunk, as an endpoint sends when the request
    /// set `stream_options.include_usage`.
    fn usage_chunk(prompt: u64, completion: u64) -> serde_json::Value {
        serde_json::json!({
            "choices": [],
            "usage": {
                "prompt_tokens": prompt,
                "completion_tokens": completion,
                "total_tokens": prompt + completion
            }
        })
    }

    #[tokio::test]
    async fn stream_reports_usage_from_the_final_chunk() {
        let response = stream_once(&[
            delta(serde_json::json!({ "content": "hello" })),
            usage_chunk(10, 5),
        ])
        .await;
        let usage = response.usage.expect("the final chunk reports usage");
        assert_eq!(usage.input_tokens, 10);
        assert_eq!(usage.output_tokens, 5);
        assert_eq!(usage.total_tokens, 15);
        assert_eq!(response.text.as_deref(), Some("hello"));
    }

    #[tokio::test]
    async fn stream_without_usage_chunk_reports_none() {
        let response = stream_once(&[delta(serde_json::json!({ "content": "hello" }))]).await;
        assert!(response.usage.is_none());
    }

    #[tokio::test]
    async fn stream_all_zero_usage_chunk_reports_none() {
        let response = stream_once(&[
            delta(serde_json::json!({ "content": "hello" })),
            usage_chunk(0, 0),
        ])
        .await;
        assert!(response.usage.is_none());
    }

    #[tokio::test]
    async fn stream_request_asks_for_usage_on_the_final_chunk() {
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::method("POST"))
            .and(wiremock::matchers::path("/chat/completions"))
            .respond_with(wiremock::ResponseTemplate::new(200).set_body_raw(
                sse_body(&[delta(serde_json::json!({ "content": "hi" }))]).into_bytes(),
                "text/event-stream",
            ))
            .mount(&server)
            .await;
        let provider = OpenAiCompatibleProvider::new_no_responses_fallback(
            "mock-reasoner",
            &server.uri(),
            Some("test-key"),
            AuthStyle::Bearer,
        );
        let messages = [ChatMessage::user("read it")];
        let (tx, _rx) = tokio::sync::mpsc::channel::<String>(64);
        provider
            .chat_stream(
                ProviderChatRequest {
                    messages: &messages,
                    tools: None,
                },
                "mock-model",
                0.0,
                tx,
            )
            .await
            .expect("the mock streams");
        let requests = server.received_requests().await.expect("recording enabled");
        let body: serde_json::Value =
            serde_json::from_slice(&requests[0].body).expect("request body is JSON");
        assert_eq!(body["stream"], true);
        assert_eq!(body["stream_options"]["include_usage"], true);
    }

    #[tokio::test]
    async fn stream_retries_without_stream_options_when_endpoint_rejects_them() {
        let server = wiremock::MockServer::start().await;
        // An endpoint that does not know `stream_options` rejects the
        // request that carries it; the retry without the field must stream.
        wiremock::Mock::given(wiremock::matchers::method("POST"))
            .and(wiremock::matchers::path("/chat/completions"))
            .and(wiremock::matchers::body_string_contains("stream_options"))
            .respond_with(wiremock::ResponseTemplate::new(400).set_body_string(
                r#"{"error":{"message":"Unrecognized request argument supplied: stream_options"}}"#,
            ))
            .mount(&server)
            .await;
        wiremock::Mock::given(wiremock::matchers::method("POST"))
            .and(wiremock::matchers::path("/chat/completions"))
            .respond_with(wiremock::ResponseTemplate::new(200).set_body_raw(
                sse_body(&[delta(serde_json::json!({ "content": "still works" }))]).into_bytes(),
                "text/event-stream",
            ))
            .mount(&server)
            .await;
        let provider = OpenAiCompatibleProvider::new_no_responses_fallback(
            "mock-reasoner",
            &server.uri(),
            Some("test-key"),
            AuthStyle::Bearer,
        );
        let messages = [ChatMessage::user("read it")];
        let (tx, _rx) = tokio::sync::mpsc::channel::<String>(64);
        let response = provider
            .chat_stream(
                ProviderChatRequest {
                    messages: &messages,
                    tools: None,
                },
                "mock-model",
                0.0,
                tx,
            )
            .await
            .expect("the stream still works without stream_options");
        assert_eq!(response.text.as_deref(), Some("still works"));
        assert!(response.usage.is_none());
    }

    fn streamed_tool_call() -> serde_json::Value {
        delta(serde_json::json!({
            "tool_calls": [{
                "index": 0,
                "id": "call_1",
                "type": "function",
                "function": { "name": "lookup", "arguments": "{\"q\":\"x\"}" }
            }]
        }))
    }

    #[tokio::test]
    async fn stream_drops_reasoning_deltas_when_the_stream_ends_in_a_tool_call() {
        let response = stream_once(&[
            delta(serde_json::json!({ "content": "", "reasoning_content": "The user asked " })),
            delta(serde_json::json!({ "content": "", "reasoning_content": "me to read." })),
            streamed_tool_call(),
        ])
        .await;

        assert_eq!(response.tool_calls.len(), 1, "response was {response:?}");
        assert_eq!(response.text, None, "reasoning became text: {response:?}");
    }

    /// The consumer going away ends the read at the first piece of text, so a
    /// tool call that arrived in the same event is the only one there is. The
    /// reasoning in that event must still not become the reply.
    #[tokio::test]
    async fn stream_drops_reasoning_when_the_consumer_hangs_up_next_to_a_tool_call() {
        let response = stream_once_with(
            &[delta(serde_json::json!({
                "content": "",
                "reasoning_content": "The user asked me to read.",
                "tool_calls": [{
                    "index": 0,
                    "id": "call_1",
                    "type": "function",
                    "function": { "name": "lookup", "arguments": "{\"q\":\"x\"}" }
                }]
            }))],
            true,
        )
        .await;

        assert_eq!(response.tool_calls.len(), 1, "response was {response:?}");
        assert_eq!(response.text, None, "reasoning became text: {response:?}");
    }

    #[tokio::test]
    async fn stream_keeps_content_written_next_to_a_tool_call_and_drops_reasoning() {
        let response = stream_once(&[
            delta(serde_json::json!({ "reasoning_content": "Thinking. " })),
            delta(serde_json::json!({ "content": "Checking that." })),
            streamed_tool_call(),
        ])
        .await;

        assert_eq!(response.tool_calls.len(), 1);
        assert_eq!(response.text.as_deref(), Some("Checking that."));
    }

    #[tokio::test]
    async fn stream_reply_has_no_reasoning_in_front_of_the_answer() {
        let response = stream_once(&[
            delta(serde_json::json!({ "content": "", "reasoning_content": "Thinking it over." })),
            delta(serde_json::json!({ "content": "1 " })),
            delta(serde_json::json!({ "content": "line." })),
        ])
        .await;

        assert!(response.tool_calls.is_empty());
        assert_eq!(response.text.as_deref(), Some("1 line."));
    }

    #[tokio::test]
    async fn stream_still_answers_with_reasoning_when_there_is_nothing_else() {
        let response = stream_once(&[
            delta(serde_json::json!({ "content": "", "reasoning_content": "Only " })),
            delta(serde_json::json!({ "content": "", "reasoning_content": "thinking." })),
        ])
        .await;

        assert!(response.tool_calls.is_empty());
        assert_eq!(response.text.as_deref(), Some("Only thinking."));
    }

    /// The pieces sent to the consumer are the reply: reasoning that streamed
    /// ahead of the answer is never among them.
    #[tokio::test]
    async fn stream_sends_only_the_content_when_reasoning_came_first() {
        let streamed = stream_collecting(
            &[
                delta(
                    serde_json::json!({ "content": "", "reasoning_content": "Thinking it over." }),
                ),
                delta(serde_json::json!({ "content": "1 " })),
                delta(serde_json::json!({ "content": "line." })),
            ],
            false,
        )
        .await;

        assert_eq!(
            streamed.pieces_joined(),
            "1 line.",
            "pieces: {:?}",
            streamed.pieces
        );
        assert_eq!(streamed.response.text.as_deref(), Some("1 line."));
    }

    /// A stream with only reasoning has no reply in `content`, so the reasoning
    /// is the reply. It is sent once, at the end, not as it arrived.
    #[tokio::test]
    async fn stream_sends_the_reasoning_once_when_there_is_nothing_else() {
        let streamed = stream_collecting(
            &[
                delta(serde_json::json!({ "content": "", "reasoning_content": "Only " })),
                delta(serde_json::json!({ "content": "", "reasoning_content": "thinking." })),
            ],
            false,
        )
        .await;

        assert_eq!(
            streamed.pieces_joined(),
            "Only thinking.",
            "pieces: {:?}",
            streamed.pieces
        );
        assert_eq!(streamed.response.text.as_deref(), Some("Only thinking."));
    }

    #[tokio::test]
    async fn stream_sends_nothing_when_reasoning_ends_in_a_tool_call() {
        let streamed = stream_collecting(
            &[
                delta(serde_json::json!({ "content": "", "reasoning_content": "The user asked " })),
                delta(serde_json::json!({ "content": "", "reasoning_content": "me to read." })),
                streamed_tool_call(),
            ],
            false,
        )
        .await;

        assert!(streamed.pieces.is_empty(), "pieces: {:?}", streamed.pieces);
        assert_eq!(streamed.response.text, None);
        assert_eq!(streamed.response.tool_calls.len(), 1);
    }

    #[tokio::test]
    async fn stream_sends_the_content_written_next_to_a_tool_call() {
        let streamed = stream_collecting(
            &[
                delta(serde_json::json!({ "reasoning_content": "Thinking. " })),
                delta(serde_json::json!({ "content": "Checking that." })),
                streamed_tool_call(),
            ],
            false,
        )
        .await;

        assert_eq!(streamed.pieces_joined(), "Checking that.");
        assert_eq!(streamed.response.text.as_deref(), Some("Checking that."));
    }

    /// The consumer hangs up before the first piece: the reply still comes back
    /// as the content, and the reasoning does not come back with it.
    #[tokio::test]
    async fn stream_returns_only_the_content_when_the_consumer_hangs_up_mid_stream() {
        let streamed = stream_collecting(
            &[
                delta(
                    serde_json::json!({ "content": "", "reasoning_content": "Thinking it over." }),
                ),
                delta(serde_json::json!({ "content": "1 line." })),
            ],
            true,
        )
        .await;

        assert_eq!(streamed.response.text.as_deref(), Some("1 line."));
    }
}

/// A mock OpenAI-compatible endpoint that behaves like a reasoning model, for
/// tests of the layers above the provider (the tool loop, the channel
/// dispatcher). The first request is answered with a tool call whose
/// `content` is empty and whose `reasoning_content` carries
/// [`REASONING_MARKER`]; every later request is answered with a plain
/// `final_answer` (and more reasoning). A test then reads the requests the mock
/// received and asserts the marker never came back to the model.
#[cfg(test)]
pub(crate) mod reasoning_endpoint {
    use super::{AuthStyle, OpenAiCompatibleProvider};
    use std::sync::atomic::{AtomicUsize, Ordering};

    pub(crate) const REASONING_MARKER: &str = "REASONING-MARKER-never-the-assistants-words";

    struct Script {
        requests_seen: AtomicUsize,
        tool_name: String,
        tool_arguments: serde_json::Value,
        final_answer: String,
    }

    impl wiremock::Respond for Script {
        fn respond(&self, request: &wiremock::Request) -> wiremock::ResponseTemplate {
            let streaming = serde_json::from_slice::<serde_json::Value>(&request.body)
                .ok()
                .and_then(|body| body["stream"].as_bool())
                .unwrap_or(false);
            let message = if self.requests_seen.fetch_add(1, Ordering::SeqCst) == 0 {
                serde_json::json!({
                    "role": "assistant",
                    "content": "",
                    "reasoning_content": format!("{REASONING_MARKER}: I should call the tool."),
                    "tool_calls": [{
                        "id": "call_1",
                        "type": "function",
                        "function": {
                            "name": self.tool_name,
                            "arguments": self.tool_arguments.to_string(),
                        }
                    }],
                })
            } else {
                serde_json::json!({
                    "role": "assistant",
                    "content": self.final_answer,
                    "reasoning_content": format!("{REASONING_MARKER}: now I can answer."),
                })
            };
            if streaming {
                // The same turn as SSE: the reasoning as one delta, then the
                // content or tool call as its own event.
                return wiremock::ResponseTemplate::new(200)
                    .set_body_raw(sse_for(&message).into_bytes(), "text/event-stream");
            }
            wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "choices": [{ "index": 0, "message": message, "finish_reason": "stop" }]
            }))
        }
    }

    /// The streamed form of one assistant `message`: its reasoning, then its
    /// content, then its tool calls, as separate SSE deltas.
    fn sse_for(message: &serde_json::Value) -> String {
        let mut body = String::new();
        let mut push = |delta: serde_json::Value| {
            let event = serde_json::json!({ "choices": [{ "index": 0, "delta": delta }] });
            body.push_str("data: ");
            body.push_str(&event.to_string());
            body.push_str("\n\n");
        };
        if let Some(reasoning) = message["reasoning_content"].as_str() {
            push(serde_json::json!({ "reasoning_content": reasoning }));
        }
        if let Some(content) = message["content"].as_str().filter(|c| !c.is_empty()) {
            push(serde_json::json!({ "content": content }));
        }
        if let Some(calls) = message["tool_calls"].as_array() {
            for (index, call) in calls.iter().enumerate() {
                push(serde_json::json!({ "tool_calls": [{
                    "index": index,
                    "id": call["id"],
                    "type": "function",
                    "function": call["function"],
                }] }));
            }
        }
        body.push_str("data: [DONE]\n\n");
        body
    }

    pub(crate) struct ReasoningEndpoint {
        server: wiremock::MockServer,
    }

    impl ReasoningEndpoint {
        pub(crate) async fn start(
            tool_name: &str,
            tool_arguments: serde_json::Value,
            final_answer: &str,
        ) -> Self {
            let server = wiremock::MockServer::start().await;
            wiremock::Mock::given(wiremock::matchers::method("POST"))
                .and(wiremock::matchers::path("/chat/completions"))
                .respond_with(Script {
                    requests_seen: AtomicUsize::new(0),
                    tool_name: tool_name.to_string(),
                    tool_arguments,
                    final_answer: final_answer.to_string(),
                })
                .mount(&server)
                .await;
            Self { server }
        }

        pub(crate) fn provider(&self) -> OpenAiCompatibleProvider {
            OpenAiCompatibleProvider::new_no_responses_fallback(
                "mock-reasoner",
                &self.server.uri(),
                Some("test-key"),
                AuthStyle::Bearer,
            )
        }

        /// The JSON body of every request the endpoint received, oldest first.
        pub(crate) async fn requests(&self) -> Vec<serde_json::Value> {
            self.server
                .received_requests()
                .await
                .expect("wiremock records requests")
                .iter()
                .map(|request| {
                    serde_json::from_slice(&request.body).expect("the request body is JSON")
                })
                .collect()
        }
    }
}
