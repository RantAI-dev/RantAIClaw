//! `rig-core` adapter — replaces the hand-rolled Anthropic, OpenAI,
//! and Gemini provider files with one `Provider` impl that delegates
//! all SSE parsing, request shaping, and per-provider quirk handling
//! to [`rig_core`].
//!
//! ## Why this exists
//!
//! Before v0.6.39-alpha, every provider in `src/providers/` carried
//! its own request/response Serde structs, its own SSE parser, and
//! its own state machine for tool-call accumulation. Two of those
//! ten files actually streamed (OpenRouter and the OpenAI-compatible
//! shim used by Groq/MiniMax/xAI/etc.); three of them — Anthropic,
//! OpenAI native, Gemini — sat without streaming because their wire
//! formats diverge from OpenAI's and we hadn't written parsers for
//! the event-typed Anthropic SSE / Gemini SSE-with-`\n\n`-blocks
//! shapes.
//!
//! `rig-core` (MIT, 0xPlaygrounds/rig) already implements native
//! streaming for 22 providers including all three of those gaps. The
//! v0.6.0 sprint's `Feature: Per-Provider SSE Streaming` task closes
//! by routing those three through `rig` and gaining a dozen extra
//! providers as a side effect (cohere/deepseek/perplexity/etc.).
//!
//! ## What this file does
//!
//! Exposes `RigProvider` — one type, three variants under the hood,
//! one `Provider` trait impl. The variant is chosen at construction
//! time from the canonical provider name string we get from
//! `create_provider()`. After that the trait method dispatch is
//! uniform.
//!
//! ## What it doesn't do (yet)
//!
//! - Doesn't touch OpenRouter or the OpenAI-compatible shim. Those
//!   already stream correctly via our hand-rolled SSE; replacing
//!   them is v0.6.x cleanup, not v0.6.0 sprint scope.
//! - Doesn't touch Bedrock, Ollama. Those
//!   use specialized paths (AWS SDK shape,
//!   local NDJSON) that are out of scope for
//!   this PR.
//! - Doesn't expose every rig knob — we wire the fields the agent
//!   loop actually uses (messages, tools, model, temperature) and
//!   skip the rest until they're needed.
//!
//! ## Fallback
//!
//! Build with `--features legacy-providers` to route Anthropic/
//! OpenAI/Gemini back through the hand-rolled files. The factory in
//! `mod.rs` chooses at compile time; the three modules are gated out
//! of default builds but retained in tree pending maintainer approval
//! to delete them (see `plans/016-legacy-providers-sunset.md`).

use anyhow::{anyhow, Context, Result};
use async_trait::async_trait;
use futures_util::StreamExt;
use rig_core::client::CompletionClient;
use rig_core::completion::message::{
    AssistantContent, DocumentSourceKind, Image, ImageDetail, ImageMediaType, ToolFunction,
    UserContent,
};
use rig_core::completion::{
    CompletionModel, CompletionRequest, GetTokenUsage, Message as RigMessage, ToolDefinition,
};
use rig_core::one_or_many::OneOrMany;
use rig_core::providers::{anthropic, gemini, openai};
use rig_core::streaming::StreamedAssistantContent;
use tokio::sync::mpsc;

use super::traits::{
    ChatMessage, ChatRequest, ChatResponse, Provider, ProviderCapabilities, ToolCall, ToolsPayload,
};
use crate::multimodal;
use crate::tools::ToolSpec;

/// Inner client dispatch — one concrete `rig_core` client per supported
/// provider. We can't `Box<dyn CompletionClient>` because the trait has
/// an associated type for its model, so we enum-dispatch instead. Each
/// variant is cheap to construct and `Clone` — the underlying
/// `reqwest::Client` is `Arc`-wrapped internally.
///
/// `Missing` carries no client at all: the provider built without a key,
/// and every request that reaches it fails with the typed missing-key
/// error naming `setting` for the provider id `provider` (the id the
/// operator typed, which for an `anthropic-custom:<url>` is the full
/// endpoint, not `anthropic`).
enum RigClient {
    Anthropic(anthropic::Client),
    OpenAi(openai::CompletionsClient),
    Gemini(gemini::Client),
    Missing {
        provider: String,
        setting: &'static str,
    },
}

/// `Provider` impl backed by `rig_core`.
///
/// Construct via [`RigProvider::for_provider`]. The resulting struct
/// satisfies our `Provider` trait and routes every method through the
/// appropriate `rig` client.
pub struct RigProvider {
    inner: RigClient,
    /// Canonical name used in tracing + error messages
    /// (`"anthropic"`, `"openai"`, `"gemini"`).
    canonical_name: &'static str,
}

#[allow(
    clippy::missing_fields_in_debug,
    reason = "`inner: RigClient` carries the upstream rig HTTP client which embeds an `Arc<HeaderMap>` that may contain provider auth headers; printing it would risk logging a credential"
)]
impl std::fmt::Debug for RigProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RigProvider")
            .field("provider", &self.canonical_name)
            .finish_non_exhaustive()
    }
}

impl RigProvider {
    /// Construct a `RigProvider` for one of the supported native
    /// providers. Returns `Err` if the name isn't on our adopt list
    /// — caller should fall back to a different factory branch (or
    /// the legacy hand-rolled file under
    /// `--features legacy-providers`).
    pub fn for_provider(canonical_name: &'static str, api_key: Option<&str>) -> Result<Self> {
        Self::for_provider_with_url(canonical_name, api_key, None)
    }

    /// Same as [`Self::for_provider`] but lets the caller override the
    /// provider's default API base URL. Used for OpenAI (compat endpoints
    /// like MiniMax, Together, xAI when the user prefers `openai` as the
    /// canonical name) and Anthropic (e.g. `anthropic-custom:` endpoints).
    /// Ignored for Gemini — rig's Gemini client doesn't support arbitrary
    /// base URLs.
    pub fn for_provider_with_url(
        canonical_name: &'static str,
        api_key: Option<&str>,
        api_url: Option<&str>,
    ) -> Result<Self> {
        Self::for_provider_with_url_and_id(canonical_name, canonical_name, api_key, api_url)
    }

    /// Same as [`Self::for_provider_with_url`], but the caller also names
    /// the provider id the operator typed (`anthropic-custom:<url>`), used
    /// when the request-time missing-key refusal has to name it instead of
    /// the canonical name.
    ///
    /// A missing key is NOT a construction failure: with no key the provider
    /// builds as a keyless arm that answers every request with the typed
    /// missing-key error naming `setting`, the same error the builder used
    /// to return from here. Every other construction failure (a bad base
    /// URL, an unsupported name) stays at construction, because no key can
    /// repair it.
    pub fn for_provider_with_url_and_id(
        canonical_name: &'static str,
        provider_id: &str,
        api_key: Option<&str>,
        api_url: Option<&str>,
    ) -> Result<Self> {
        let inner = match canonical_name {
            "anthropic" => match api_key {
                Some(key) => {
                    let mut builder = anthropic::Client::builder().api_key(key);
                    if let Some(url) = api_url {
                        builder = builder.base_url(url);
                    }
                    let client = builder.build().context("rig anthropic client build")?;
                    RigClient::Anthropic(client)
                }
                None => RigClient::Missing {
                    provider: provider_id.to_string(),
                    setting: "ANTHROPIC_API_KEY",
                },
            },
            "openai" => match api_key {
                Some(key) => {
                    let mut builder = openai::CompletionsClient::builder().api_key(key);
                    if let Some(url) = api_url {
                        builder = builder.base_url(url);
                    }
                    let client = builder.build().context("rig openai client build")?;
                    RigClient::OpenAi(client)
                }
                None => RigClient::Missing {
                    provider: provider_id.to_string(),
                    setting: "OPENAI_API_KEY",
                },
            },
            "gemini" => match api_key {
                Some(key) => {
                    let client = gemini::Client::builder()
                        .api_key(key)
                        .build()
                        .context("rig gemini client build")?;
                    RigClient::Gemini(client)
                }
                None => RigClient::Missing {
                    provider: provider_id.to_string(),
                    setting: "GEMINI_API_KEY",
                },
            },
            other => {
                return Err(anyhow!(
                    "RigProvider doesn't support `{other}` yet — add the variant or use legacy"
                ));
            }
        };
        Ok(Self {
            inner,
            canonical_name,
        })
    }

    /// The refusal for a provider built without a key: every request
    /// answers with the typed missing-key error, so the retry wrapper and
    /// the gateway classify it by type, and nothing is sent upstream.
    fn require_present_key(&self) -> Result<()> {
        if let RigClient::Missing { provider, setting } = &self.inner {
            return Err(anyhow::Error::new(
                super::provider_key_missing::ProviderKeyMissing::new(provider, setting),
            ));
        }
        Ok(())
    }
}

/// OpenAI reasoning models (the `gpt-5*` family and the `o1`/`o3`/`o4` series)
/// reject any `temperature` other than the default of `1` — sending `0.7` yields
/// `400 unsupported_value`. Detect them by id prefix so we omit `temperature`
/// instead of failing the completion. Other providers (claude-*, gemini-*) are
/// unaffected. Tolerates an optional `provider/` prefix on the id.
fn model_locks_temperature(model: &str) -> bool {
    let id = model.trim().to_ascii_lowercase();
    let id = id.rsplit('/').next().unwrap_or(id.as_str());
    id.starts_with("gpt-5") || id.starts_with("o1") || id.starts_with("o3") || id.starts_with("o4")
}

/// Rebuild an assistant turn from the agent loop's native-mode JSON envelope
/// (`{"content": <str|null>, "tool_calls": [{"id","name","arguments"}]}`) into a
/// structured rig message carrying real `AssistantContent::ToolCall`s. Without
/// this the tool_calls collapse into plain text and the follow-up completion has
/// no assistant tool call for the tool result to pair with — which strict
/// providers (OpenAI) reject. Falls back to a plain text assistant message when
/// `content` is not that envelope. Mirrors the `convert_messages` decode the
/// native providers already perform.
fn assistant_message_from(content: &str) -> RigMessage {
    let parsed = serde_json::from_str::<serde_json::Value>(content).ok();
    let Some(calls) = parsed
        .as_ref()
        .and_then(|v| v.get("tool_calls"))
        .and_then(|v| serde_json::from_value::<Vec<ToolCall>>(v.clone()).ok())
    else {
        return RigMessage::assistant(content.to_string());
    };

    let mut blocks: Vec<AssistantContent> = Vec::new();
    if let Some(text) = parsed
        .as_ref()
        .and_then(|v| v.get("content"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|t| !t.is_empty())
    {
        blocks.push(AssistantContent::text(text));
    }
    for call in calls {
        // `arguments` is a JSON string in our shape; rig wants a `Value`.
        let arguments = serde_json::from_str::<serde_json::Value>(&call.arguments)
            .unwrap_or_else(|_| serde_json::Value::String(call.arguments.clone()));
        blocks.push(AssistantContent::tool_call(call.id, call.name, arguments));
    }

    match OneOrMany::many(blocks) {
        Ok(content_blocks) => RigMessage::Assistant {
            id: None,
            content: content_blocks,
        },
        // Envelope had no text and no tool calls — keep the raw text.
        Err(_) => RigMessage::assistant(content.to_string()),
    }
}

/// Rebuild a tool-result turn from the agent loop's JSON envelope
/// (`{"tool_call_id": <id>, "content": <result>}`), preserving the real id so it
/// pairs with the assistant tool call. The previous hardcoded `"unknown"` id
/// caused OpenAI to 400 on every post-tool-call completion.
fn tool_result_message_from(content: &str) -> RigMessage {
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(content) {
        if let Some(id) = value.get("tool_call_id").and_then(|v| v.as_str()) {
            let result = value
                .get("content")
                .and_then(|v| v.as_str())
                .unwrap_or(content);
            return RigMessage::tool_result(id, result);
        }
    }
    // Non-conforming tool message (no envelope): best-effort passthrough.
    RigMessage::tool_result("unknown", content.to_string())
}

/// Build the `CompletionRequest` shape `rig` expects from our
/// `ChatRequest` + per-call (model, temperature). System messages are
/// flattened to the `preamble` field for compatibility with all three
/// providers — rig also accepts a leading `Message::System` in
/// `chat_history` but mixing the two confuses some providers.
/// Anthropic's Messages API rejects a completion with no `max_tokens`
/// ("max_tokens must be set for Anthropic"), and rig only auto-defaults the
/// claude-4 tiers — so a claude-3.x request built with `max_tokens: None`
/// errors before it is ever sent (the request never reaches the network).
/// Fill a per-model default: mirror rig's own claude-4 values, and fall back to
/// 4096 — the claude-3 output cap and the legacy `AnthropicProvider` default —
/// for everything else. 4096 never exceeds any Anthropic model's cap, so it is
/// always accepted. Only applied for the Anthropic backend; OpenAI/Gemini keep
/// `None` (their APIs treat it as "model default").
fn with_anthropic_max_tokens(mut req: CompletionRequest, model: &str) -> CompletionRequest {
    if req.max_tokens.is_none() {
        req.max_tokens = Some(anthropic_max_tokens(model));
    }
    req
}

/// Output-token budget for an Anthropic model.
///
/// This used to enumerate the *high* tier (`claude-opus-4-7`, `claude-opus-4-6`)
/// and let everything else fall to a lower one, which meant every model released
/// after the list was written was silently down-tiered. `claude-opus-4-8` — the
/// flagship in our own curated table — matched the generic `claude-opus-4` arm
/// and got 64k instead of 128k; the Claude 5 family matched nothing at all and
/// got 4096, a 16x undershoot. Both fail the same way: a long generation stops
/// early and the operator sees a short answer, not an error.
///
/// So the polarity is inverted. Known-lower models are enumerated; anything else
/// in a family takes that family's current top value. Guessing high produces an
/// API error the operator can act on; guessing low truncates invisibly.
fn anthropic_max_tokens(model: &str) -> u64 {
    // Opus tiers that genuinely cap below 128k. Everything else in the Opus
    // family — including versions that do not exist yet — takes the high tier.
    const OPUS_MID_TIER: [&str; 3] = ["claude-opus-4-0", "claude-opus-4-1", "claude-opus-4-5"];

    if model == "claude-opus-4" || OPUS_MID_TIER.iter().any(|p| model.starts_with(p)) {
        return 64_000;
    }
    if model.starts_with("claude-opus-") {
        return 128_000;
    }
    if model.starts_with("claude-sonnet-")
        || model.starts_with("claude-haiku-")
        || model.starts_with("claude-fable-")
    {
        return 64_000;
    }

    // claude-3.x and anything unrecognized. 4096 never exceeds an Anthropic
    // model's cap, so it is always accepted — but for a model we simply do not
    // know, that acceptance is bought with silent truncation. Say so.
    if model.starts_with("claude-") && !model.starts_with("claude-3") {
        tracing::warn!(
            target: "rig_native",
            model = %model,
            "unrecognized Anthropic model; defaulting max_tokens to 4096, which may truncate long responses"
        );
    }
    4_096
}

/// A user message as rig sends it: its text parts in order, each
/// `[IMAGE:data:…]` marker as an image part, never as marker text.
///
/// The multimodal step has already rewritten local paths to data URIs, so a
/// marker here is a data URI. A marker whose data URI does not parse as a
/// base64 image is left in the text, as before this change.
fn user_message_from(content: &str) -> RigMessage {
    let (cleaned, refs) = multimodal::parse_image_markers(content);
    let mut parts: Vec<UserContent> = Vec::new();
    if !cleaned.is_empty() || refs.is_empty() {
        parts.push(UserContent::text(cleaned));
    }
    for reference in refs {
        match split_data_uri(&reference) {
            Some((media_type, data)) => parts.push(UserContent::Image(Image {
                data: DocumentSourceKind::Base64(data.to_string()),
                media_type: Some(media_type),
                detail: Some(ImageDetail::Auto),
                additional_params: None,
            })),
            None => parts.push(UserContent::text(format!("[IMAGE:{reference}]"))),
        }
    }
    let content = OneOrMany::many(parts).expect("a user message always has at least one part");
    RigMessage::User { content }
}

/// `data:image/png;base64,XYZ` → (`PNG`, `XYZ`). `None` for anything else.
fn split_data_uri(reference: &str) -> Option<(ImageMediaType, &str)> {
    let rest = reference.strip_prefix("data:")?;
    let (header, data) = rest.split_once(',')?;
    let mime = header.strip_suffix(";base64")?;
    let media_type = match mime {
        "image/png" => ImageMediaType::PNG,
        "image/jpeg" => ImageMediaType::JPEG,
        "image/gif" => ImageMediaType::GIF,
        "image/webp" => ImageMediaType::WEBP,
        _ => return None,
    };
    Some((media_type, data))
}

fn build_rig_request(
    request: ChatRequest<'_>,
    model: &str,
    temperature: f64,
) -> Result<CompletionRequest> {
    let mut preamble: Option<String> = None;
    let mut history: Vec<RigMessage> = Vec::new();
    for m in request.messages {
        match m.role.as_str() {
            "system" => {
                // Concatenate multiple system messages (rare but
                // legal) into one preamble block.
                preamble = Some(match preamble.take() {
                    Some(prev) => format!("{prev}\n\n{}", m.content),
                    None => m.content.clone(),
                });
            }
            "user" => history.push(user_message_from(&m.content)),
            "assistant" => history.push(assistant_message_from(&m.content)),
            "tool" => history.push(tool_result_message_from(&m.content)),
            other => {
                tracing::warn!(target: "rig_native", role = %other, "unknown role; treating as user");
                history.push(user_message_from(&m.content));
            }
        }
    }
    let chat_history = OneOrMany::many(history)
        .map_err(|e| anyhow!("rig_native: chat history must have at least one message: {e}"))?;

    let tools: Vec<ToolDefinition> = request
        .tools
        .map(|specs| {
            specs
                .iter()
                .map(|s| ToolDefinition {
                    name: s.name.clone(),
                    description: s.description.clone(),
                    parameters: s.parameters.clone(),
                })
                .collect()
        })
        .unwrap_or_default();

    Ok(CompletionRequest {
        model: Some(model.to_string()),
        preamble,
        chat_history,
        documents: Vec::new(),
        tools,
        // Reasoning models only accept the default temperature; omit ours for them.
        temperature: if model_locks_temperature(model) {
            None
        } else {
            Some(temperature)
        },
        max_tokens: None,
        tool_choice: None,
        additional_params: None,
        output_schema: None,
    })
}

/// Collapse rig's `AssistantContent` enum into our `ChatResponse`
/// shape. Text → ChatResponse.text (concatenated), ToolCall →
/// pushed to tool_calls. Reasoning blocks are the reply only when the
/// response has neither text nor a tool call (see [`reply_text`]); Image
/// content is ignored. We don't expose reasoning blocks through the agent
/// loop yet.
fn flatten_assistant(choice: OneOrMany<AssistantContent>) -> (Option<String>, Vec<ToolCall>) {
    let mut text = String::new();
    let mut reasoning = String::new();
    let mut tool_calls: Vec<ToolCall> = Vec::new();
    for part in choice {
        match part {
            AssistantContent::Text(t) => text.push_str(&t.text),
            AssistantContent::ToolCall(tc) => tool_calls.push(rig_tool_to_ours(tc.id, tc.function)),
            AssistantContent::Reasoning(r) => {
                // `r.content` is a `Vec<ReasoningContent>`; we extract the
                // text variant of each block.
                for block in r.content {
                    if let rig_core::completion::message::ReasoningContent::Text {
                        text: t, ..
                    } = block
                    {
                        reasoning.push_str(&t);
                    }
                }
            }
            AssistantContent::Image(_) => {
                tracing::debug!(target: "rig_native", "ignoring image content in chat response");
            }
        }
    }
    let text = reply_text(text, reasoning, !tool_calls.is_empty());
    (text, tool_calls)
}

/// The text of a response. Reasoning is the reply only when the response has
/// no text and no tool call. Otherwise it would be stored as the assistant's
/// own message and sent back to the model on the next request, which then
/// writes its reasoning into its answers.
fn reply_text(text: String, reasoning: String, has_tool_calls: bool) -> Option<String> {
    if !text.is_empty() {
        Some(text)
    } else if has_tool_calls || reasoning.is_empty() {
        None
    } else {
        Some(reasoning)
    }
}

fn rig_tool_to_ours(id: String, f: ToolFunction) -> ToolCall {
    ToolCall {
        id,
        name: f.name,
        arguments: f.arguments.to_string(),
    }
}

/// Collapse tool calls that share an id. rig's streaming can surface one
/// logical tool call twice — once via the immediate-complete `ToolCall` event
/// and again via the delta-accumulated copy — yielding two entries with the
/// same id. OpenAI assigns a unique id per call, so duplicate ids are never
/// legitimate; sending two `tool_calls` (and two tool results) with the same id
/// makes the next completion 400. Keep first-seen order; merge a non-empty name
/// or arguments from a later duplicate over an empty start stub.
fn dedupe_tool_calls_by_id(calls: Vec<ToolCall>) -> Vec<ToolCall> {
    let mut order: Vec<String> = Vec::new();
    let mut by_id: std::collections::HashMap<String, ToolCall> = std::collections::HashMap::new();
    for call in calls {
        match by_id.get_mut(&call.id) {
            Some(existing) => {
                if existing.name.is_empty() && !call.name.is_empty() {
                    existing.name = call.name;
                }
                if existing.arguments.trim().is_empty() && !call.arguments.trim().is_empty() {
                    existing.arguments = call.arguments;
                }
            }
            None => {
                order.push(call.id.clone());
                by_id.insert(call.id.clone(), call);
            }
        }
    }
    order
        .into_iter()
        .filter_map(|id| by_id.remove(&id))
        .collect()
}

#[async_trait]
impl Provider for RigProvider {
    fn capabilities(&self) -> ProviderCapabilities {
        // All three providers we wrap have native tool calling, vision,
        // and streaming. We declare it explicitly so the agent loop
        // doesn't degrade to the prompt-guided tool path.
        ProviderCapabilities {
            native_tool_calling: true,
            vision: true,
        }
    }

    fn convert_tools(&self, tools: &[ToolSpec]) -> ToolsPayload {
        // rig accepts tools as a typed `Vec<ToolDefinition>` and we
        // build that inline in `build_rig_request`. The agent loop's
        // `convert_tools` path is only used for prompt-guided fallback
        // when `supports_native_tools()` returns false — which we
        // don't, since rig handles native tool calling for all three
        // providers. So this method is effectively dead code for the
        // rig path; the variant we return doesn't matter as long as
        // it's well-formed. Return per-provider native shape so any
        // future caller that does inspect it gets a sane payload.
        let payload: Vec<serde_json::Value> = tools
            .iter()
            .map(|t| {
                serde_json::json!({
                    "name": t.name,
                    "description": t.description,
                    "parameters": t.parameters,
                })
            })
            .collect();
        match self.canonical_name {
            "anthropic" => ToolsPayload::Anthropic { tools: payload },
            "gemini" => ToolsPayload::Gemini {
                function_declarations: payload,
            },
            _ => ToolsPayload::OpenAI { tools: payload },
        }
    }

    async fn chat_with_system(
        &self,
        system_prompt: Option<&str>,
        message: &str,
        model: &str,
        temperature: f64,
    ) -> Result<String> {
        let mut messages = Vec::new();
        if let Some(s) = system_prompt {
            messages.push(ChatMessage::system(s));
        }
        messages.push(ChatMessage::user(message));
        let response = self
            .chat(
                ChatRequest {
                    messages: &messages,
                    tools: None,
                },
                model,
                temperature,
            )
            .await?;
        Ok(response.text.unwrap_or_default())
    }

    fn supports_streaming(&self) -> bool {
        true
    }

    async fn chat(
        &self,
        request: ChatRequest<'_>,
        model: &str,
        temperature: f64,
    ) -> Result<ChatResponse> {
        self.require_present_key()?;
        let req = build_rig_request(request, model, temperature)?;
        match &self.inner {
            RigClient::Anthropic(c) => {
                // Enable Anthropic prompt caching (system prompt + messages) so
                // long contexts aren't re-billed each turn — parity with the
                // legacy provider's caching heuristic (plan 025).
                let m = c.completion_model(model).with_prompt_caching();
                let req = with_anthropic_max_tokens(req, model);
                let resp = m
                    .completion(req)
                    .await
                    .with_context(|| format!("rig anthropic completion failed (model={model})"))?;
                let usage = usage_from_rig(&resp.usage);
                let (text, tool_calls) = flatten_assistant(resp.choice);
                Ok(ChatResponse {
                    usage,
                    text,
                    tool_calls,
                })
            }
            RigClient::OpenAi(c) => {
                let m = c.completion_model(model);
                let resp = m
                    .completion(req)
                    .await
                    .with_context(|| format!("rig openai completion failed (model={model})"))?;
                let usage = usage_from_rig(&resp.usage);
                let (text, tool_calls) = flatten_assistant(resp.choice);
                Ok(ChatResponse {
                    usage,
                    text,
                    tool_calls,
                })
            }
            RigClient::Gemini(c) => {
                let m = c.completion_model(model);
                let resp = m
                    .completion(req)
                    .await
                    .with_context(|| format!("rig gemini completion failed (model={model})"))?;
                let usage = usage_from_rig(&resp.usage);
                let (text, tool_calls) = flatten_assistant(resp.choice);
                Ok(ChatResponse {
                    usage,
                    text,
                    tool_calls,
                })
            }
            // No client to dispatch to: `require_present_key` above has
            // already refused this provider's request.
            RigClient::Missing { .. } => {
                unreachable!("a keyless provider is refused before dispatch")
            }
        }
    }

    async fn chat_stream(
        &self,
        request: ChatRequest<'_>,
        model: &str,
        temperature: f64,
        text_tx: mpsc::Sender<String>,
    ) -> Result<ChatResponse> {
        self.require_present_key()?;
        let req = build_rig_request(request, model, temperature)?;
        match &self.inner {
            RigClient::Anthropic(c) => {
                let req = with_anthropic_max_tokens(req, model);
                stream_through_rig(
                    c.completion_model(model).with_prompt_caching(),
                    req,
                    text_tx,
                    self.canonical_name,
                )
                .await
            }
            RigClient::OpenAi(c) => {
                stream_through_rig(c.completion_model(model), req, text_tx, self.canonical_name)
                    .await
            }
            RigClient::Gemini(c) => {
                stream_through_rig(c.completion_model(model), req, text_tx, self.canonical_name)
                    .await
            }
            // No client to dispatch to: `require_present_key` above has
            // already refused this provider's request.
            RigClient::Missing { .. } => {
                unreachable!("a keyless provider is refused before dispatch")
            }
        }
    }

    async fn warmup(&self) -> Result<()> {
        // rig's reqwest::Client is built lazily; the first request
        // performs the TLS handshake. We could send a 1-token probe
        // here but that costs the user real money. No-op for now.
        Ok(())
    }
}

/// Translate rig's non-optional `Usage` into our optional one.
///
/// rig fills the struct with zeros when the provider omitted the block, so a
/// straight `Some(..)` would put "0 tokens" back on every surface as though it
/// were measured. `ProviderUsage::from_counts` is where that collapse lives.
fn usage_from_rig(u: &rig_core::completion::Usage) -> Option<crate::providers::ProviderUsage> {
    crate::providers::ProviderUsage::from_counts(u.input_tokens, u.output_tokens, u.total_tokens)
}

/// Generic stream handler — works for any `CompletionModel` because
/// rig normalizes `StreamedAssistantContent` across providers.
async fn stream_through_rig<M>(
    model: M,
    req: CompletionRequest,
    text_tx: mpsc::Sender<String>,
    canonical: &str,
) -> Result<ChatResponse>
where
    M: CompletionModel,
{
    let stream_resp = model
        .stream(req)
        .await
        .with_context(|| format!("rig {canonical} stream open failed"))?;

    let mut full_text = String::new();
    // Reasoning is kept apart from the text; see `reply_text`.
    let mut reasoning = String::new();
    let mut tool_calls: Vec<ToolCall> = Vec::new();
    // Pre-allocate so accumulating tool call argument fragments doesn't
    // reallocate per chunk. Most calls have <2KB of args.
    let mut tool_arg_acc: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    let mut tool_meta: std::collections::HashMap<String, (String, String)> =
        std::collections::HashMap::new();
    let mut usage: Option<crate::providers::ProviderUsage> = None;

    let mut stream = std::pin::pin!(stream_resp);
    while let Some(item) = stream.next().await {
        let item = item.with_context(|| format!("rig {canonical} stream chunk"))?;
        match item {
            StreamedAssistantContent::Text(t) => {
                if !t.text.is_empty() {
                    full_text.push_str(&t.text);
                    // Channel send error means the consumer hung up.
                    // That's fine; keep accumulating for the return
                    // value so the agent loop still gets a complete
                    // ChatResponse.
                    let _ = text_tx.send(t.text).await;
                }
            }
            StreamedAssistantContent::ToolCall {
                tool_call,
                internal_call_id: _,
            } => {
                // Complete tool call — push directly.
                tool_calls.push(rig_tool_to_ours(tool_call.id, tool_call.function));
            }
            StreamedAssistantContent::ToolCallDelta {
                id,
                internal_call_id: _,
                content,
            } => {
                // Partial tool call — `content` is an enum: either
                // `Name(String)` carrying the tool name, or
                // `Delta(String)` carrying a JSON-fragment of args.
                // Accumulate by id; we materialize into a ToolCall
                // after the stream ends.
                use rig_core::streaming::ToolCallDeltaContent;
                match content {
                    ToolCallDeltaContent::Name(name) => {
                        tool_meta
                            .entry(id.clone())
                            .and_modify(|(n, _)| {
                                if n.is_empty() {
                                    n.clone_from(&name);
                                }
                            })
                            .or_insert((name, id.clone()));
                    }
                    ToolCallDeltaContent::Delta(args) => {
                        tool_arg_acc.entry(id.clone()).or_default().push_str(&args);
                    }
                }
            }
            StreamedAssistantContent::Reasoning(r) => {
                for block in r.content {
                    if let rig_core::completion::message::ReasoningContent::Text {
                        text: t, ..
                    } = block
                    {
                        reasoning.push_str(&t);
                    }
                }
            }
            StreamedAssistantContent::ReasoningDelta {
                reasoning: delta, ..
            } => {
                reasoning.push_str(&delta);
            }
            StreamedAssistantContent::Final(response) => {
                // The provider's final response carries the turn's usage.
                usage = response.token_usage().and_then(|u| usage_from_rig(&u));
            }
        }
    }

    // Finalize delta-accumulated tool calls (OpenAI-style).
    for (id, args) in tool_arg_acc {
        let name = tool_meta
            .get(&id)
            .map(|(n, _)| n.clone())
            .unwrap_or_default();
        if !name.is_empty() {
            tool_calls.push(ToolCall {
                id,
                name,
                arguments: args,
            });
        }
    }

    let tool_calls = dedupe_tool_calls_by_id(tool_calls);
    let text = reply_text(full_text.clone(), reasoning, !tool_calls.is_empty());
    // Reasoning is never streamed, so when it is the reply nothing was sent
    // yet (`full_text` is empty: only `Text` items are sent). Send it once, so
    // the pieces on `text_tx` equal the returned text.
    if full_text.is_empty() {
        if let Some(reply) = text.as_deref() {
            let _ = text_tx.send(reply.to_string()).await;
        }
    }
    Ok(ChatResponse {
        usage,
        text,
        // rig may surface a tool call via both the immediate-complete event and
        // the delta path; collapse same-id duplicates before they reach the
        // next request (OpenAI 400s on duplicate tool_call ids).
        tool_calls,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::traits::ToolSpec;

    /// A tool in the shape the agent loop actually hands the provider, so the
    /// wire assertion is against a real payload and not a hand-shrunk one.
    fn probe_tool() -> ToolSpec {
        ToolSpec {
            name: "get_weather".into(),
            description: "Look up the weather for a city".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": { "city": { "type": "string" } },
                "required": ["city"]
            }),
        }
    }

    async fn first_request_body(server: &wiremock::MockServer) -> serde_json::Value {
        let reqs = server
            .received_requests()
            .await
            .expect("wiremock records requests");
        assert_eq!(reqs.len(), 1, "expected exactly one upstream request");
        serde_json::from_slice(&reqs[0].body).expect("request body is JSON")
    }

    // ── Wire-shape fixtures (plan 310) ──────────────────────────────────────
    //
    // One fixture per wire shape, not per provider. What these assert that the
    // construction tests above cannot: the bytes that leave the process, and
    // the `ChatResponse` parsed back out of the bytes that return. `chat` is
    // the default path for Anthropic, OpenAI and Gemini and had no
    // response-shape coverage at all.

    #[tokio::test]
    async fn anthropic_wire_sends_tool_definitions_and_parses_tool_use() {
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::method("POST"))
            .and(wiremock::matchers::path("/v1/messages"))
            .respond_with(
                wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "type": "message",
                    "id": "msg_wire",
                    "model": "claude-3-haiku-20240307",
                    "role": "assistant",
                    "content": [
                        {"type": "text", "text": "checking that"},
                        {"type": "tool_use", "id": "toolu_1", "name": "get_weather",
                         "input": {"city": "Jakarta"}}
                    ],
                    "stop_reason": "tool_use",
                    "usage": {"input_tokens": 4, "output_tokens": 9}
                })),
            )
            .expect(1)
            .mount(&server)
            .await;

        let provider =
            RigProvider::for_provider_with_url("anthropic", Some("k"), Some(&server.uri()))
                .expect("construct");
        let messages = vec![ChatMessage::user("weather in Jakarta?")];
        let tools = vec![probe_tool()];
        let resp = provider
            .chat(
                ChatRequest {
                    messages: &messages,
                    tools: Some(&tools),
                },
                "claude-3-haiku-20240307",
                0.2,
            )
            .await
            .expect("chat against the mock");

        let body = first_request_body(&server).await;
        let sent = body["tools"]
            .as_array()
            .unwrap_or_else(|| panic!("no tools on the wire: {body}"));
        let tool = sent
            .iter()
            .find(|t| t["name"] == "get_weather")
            .unwrap_or_else(|| panic!("tool definition missing: {body}"));
        assert_eq!(tool["input_schema"]["properties"]["city"]["type"], "string");

        assert_eq!(resp.text.as_deref(), Some("checking that"));
        let usage = resp.usage.expect("anthropic reported usage in the fixture");
        assert_eq!(usage.input_tokens, 4);
        assert_eq!(usage.output_tokens, 9);
        assert_eq!(
            usage.total_tokens, 13,
            "derived when the wire omits a total"
        );
        assert_eq!(resp.tool_calls.len(), 1, "resp was {resp:?}");
        assert_eq!(resp.tool_calls[0].id, "toolu_1");
        assert_eq!(resp.tool_calls[0].name, "get_weather");
        let args: serde_json::Value =
            serde_json::from_str(&resp.tool_calls[0].arguments).expect("arguments are JSON");
        assert_eq!(args["city"], "Jakarta");
    }

    /// The rule the whole change rests on: a provider that reports nothing must
    /// yield `None`, not `Some(0)`. rig models usage as a non-optional struct
    /// left at zero when the block is absent, so without the collapse in
    /// `ProviderUsage::from_counts` this fixture would put "0 tokens" back on
    /// every surface as though it had been measured.
    #[tokio::test]
    async fn a_response_with_no_usage_block_reports_none_not_zero() {
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::method("POST"))
            .and(wiremock::matchers::path("/v1/messages"))
            .respond_with(
                wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "type": "message",
                    "id": "msg_no_usage",
                    "model": "claude-3-haiku-20240307",
                    "role": "assistant",
                    "content": [{"type": "text", "text": "no usage here"}],
                    "stop_reason": "end_turn",
                    "usage": {"input_tokens": 0, "output_tokens": 0}
                })),
            )
            .expect(1)
            .mount(&server)
            .await;

        let provider =
            RigProvider::for_provider_with_url("anthropic", Some("k"), Some(&server.uri()))
                .expect("construct");
        let messages = vec![ChatMessage::user("hi")];
        let resp = provider
            .chat(
                ChatRequest {
                    messages: &messages,
                    tools: None,
                },
                "claude-3-haiku-20240307",
                0.2,
            )
            .await
            .expect("chat against the mock");

        assert_eq!(resp.text.as_deref(), Some("no usage here"));
        assert!(
            resp.usage.is_none(),
            "an all-zero report means unknown, not zero: {:?}",
            resp.usage
        );
    }

    #[tokio::test]
    async fn openai_wire_sends_tool_definitions_and_parses_tool_calls() {
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::method("POST"))
            .and(wiremock::matchers::path("/chat/completions"))
            .respond_with(
                wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "id": "chatcmpl_wire",
                    "object": "chat.completion",
                    "created": 1_700_000_000_u64,
                    "model": "gpt-4o-mini",
                    "choices": [{
                        "index": 0,
                        "message": {
                            "role": "assistant",
                            "content": "checking that",
                            "tool_calls": [{
                                "id": "call_1",
                                "type": "function",
                                "function": {
                                    "name": "get_weather",
                                    "arguments": "{\"city\":\"Jakarta\"}"
                                }
                            }]
                        },
                        "finish_reason": "tool_calls"
                    }],
                    "usage": {"prompt_tokens": 4, "completion_tokens": 9, "total_tokens": 13}
                })),
            )
            .expect(1)
            .mount(&server)
            .await;

        let provider = RigProvider::for_provider_with_url("openai", Some("k"), Some(&server.uri()))
            .expect("construct");
        let messages = vec![ChatMessage::user("weather in Jakarta?")];
        let tools = vec![probe_tool()];
        let resp = provider
            .chat(
                ChatRequest {
                    messages: &messages,
                    tools: Some(&tools),
                },
                "gpt-4o-mini",
                0.2,
            )
            .await
            .expect("chat against the mock");

        let body = first_request_body(&server).await;
        let sent = body["tools"]
            .as_array()
            .unwrap_or_else(|| panic!("no tools on the wire: {body}"));
        let tool = sent
            .iter()
            .find(|t| t["function"]["name"] == "get_weather")
            .unwrap_or_else(|| panic!("tool definition missing: {body}"));
        assert_eq!(tool["type"], "function");
        assert_eq!(
            tool["function"]["parameters"]["properties"]["city"]["type"],
            "string"
        );

        assert_eq!(resp.text.as_deref(), Some("checking that"));
        let usage = resp.usage.expect("openai reported usage in the fixture");
        assert_eq!(usage.input_tokens, 4);
        assert_eq!(usage.output_tokens, 9);
        assert_eq!(usage.total_tokens, 13);
        assert_eq!(resp.tool_calls.len(), 1, "resp was {resp:?}");
        assert_eq!(resp.tool_calls[0].id, "call_1");
        assert_eq!(resp.tool_calls[0].name, "get_weather");
        let args: serde_json::Value =
            serde_json::from_str(&resp.tool_calls[0].arguments).expect("arguments are JSON");
        assert_eq!(args["city"], "Jakarta");
    }

    /// `chat_stream` is the path every interactive surface takes and had no
    /// wire coverage. The text is deliberately multibyte and split across two
    /// deltas: the reassembled result must be the whole string, not a
    /// replacement character.
    ///
    /// A *byte-level* split mid-codepoint cannot be forced here — on this path
    /// the SSE decoder is rig's, and wiremock does not control chunk
    /// boundaries. Where the decoder is ours it is asserted directly:
    /// `providers::openrouter::push_decoded` +
    /// `utf8_split_across_chunks_not_lost`.
    #[tokio::test]
    async fn anthropic_stream_reassembles_multibyte_text_across_deltas() {
        let sse = concat!(
            "event: message_start\n",
            r#"data: {"type":"message_start","message":{"id":"msg_s","type":"message","role":"assistant","model":"claude-3-haiku-20240307","content":[],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":4,"output_tokens":1}}}"#,
            "\n\n",
            "event: content_block_start\n",
            r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#,
            "\n\n",
            "event: content_block_delta\n",
            r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"cuaca cerah — "}}"#,
            "\n\n",
            "event: content_block_delta\n",
            r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"30°C ☕"}}"#,
            "\n\n",
            "event: content_block_stop\n",
            r#"data: {"type":"content_block_stop","index":0}"#,
            "\n\n",
            "event: message_delta\n",
            r#"data: {"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},"usage":{"output_tokens":7}}"#,
            "\n\n",
            "event: message_stop\n",
            r#"data: {"type":"message_stop"}"#,
            "\n\n",
        );

        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::method("POST"))
            .and(wiremock::matchers::path("/v1/messages"))
            .respond_with(
                // `set_body_string` would stamp text/plain and rig's SSE
                // client rejects it; the raw form sets the content type.
                wiremock::ResponseTemplate::new(200)
                    .set_body_raw(sse.as_bytes(), "text/event-stream"),
            )
            .expect(1)
            .mount(&server)
            .await;

        let provider =
            RigProvider::for_provider_with_url("anthropic", Some("k"), Some(&server.uri()))
                .expect("construct");
        let messages = vec![ChatMessage::user("cuaca?")];
        let (tx, mut rx) = mpsc::channel::<String>(16);

        let resp = provider
            .chat_stream(
                ChatRequest {
                    messages: &messages,
                    tools: None,
                },
                "claude-3-haiku-20240307",
                0.2,
                tx,
            )
            .await
            .expect("stream against the mock");

        let mut streamed = String::new();
        while let Some(chunk) = rx.recv().await {
            streamed.push_str(&chunk);
        }

        assert_eq!(
            streamed, "cuaca cerah — 30°C ☕",
            "chunks delivered to the caller"
        );
        assert_eq!(
            resp.text.as_deref(),
            Some("cuaca cerah — 30°C ☕"),
            "final response text"
        );
        assert!(resp.tool_calls.is_empty(), "resp was {resp:?}");
    }

    // ── Reasoning blocks are never the text of a tool-call or answered step ──

    fn reasoning_block(text: &str) -> AssistantContent {
        AssistantContent::Reasoning(rig_core::completion::message::Reasoning::new(text))
    }

    #[test]
    fn flatten_assistant_drops_reasoning_when_the_response_has_a_tool_call() {
        let choice = OneOrMany::many(vec![
            reasoning_block("The user wants the weather. I should call the tool."),
            AssistantContent::tool_call(
                "call_1",
                "get_weather",
                serde_json::json!({ "city": "Jakarta" }),
            ),
        ])
        .expect("two blocks");

        let (text, tool_calls) = flatten_assistant(choice);

        assert_eq!(text, None);
        assert_eq!(tool_calls.len(), 1);
        assert_eq!(tool_calls[0].name, "get_weather");
    }

    #[test]
    fn flatten_assistant_drops_reasoning_when_the_response_has_text() {
        let choice = OneOrMany::many(vec![
            reasoning_block("Thinking about how to answer."),
            AssistantContent::text("It is sunny."),
        ])
        .expect("two blocks");

        let (text, tool_calls) = flatten_assistant(choice);

        assert_eq!(text.as_deref(), Some("It is sunny."));
        assert!(tool_calls.is_empty());
    }

    #[test]
    fn flatten_assistant_keeps_text_written_next_to_a_tool_call() {
        let choice = OneOrMany::many(vec![
            reasoning_block("Thinking."),
            AssistantContent::text("Checking that."),
            AssistantContent::tool_call("call_1", "get_weather", serde_json::json!({})),
        ])
        .expect("three blocks");

        let (text, tool_calls) = flatten_assistant(choice);

        assert_eq!(text.as_deref(), Some("Checking that."));
        assert_eq!(tool_calls.len(), 1);
    }

    #[test]
    fn flatten_assistant_still_answers_with_reasoning_when_there_is_nothing_else() {
        let choice = OneOrMany::one(reasoning_block("Only thinking."));

        let (text, tool_calls) = flatten_assistant(choice);

        assert_eq!(text.as_deref(), Some("Only thinking."));
        assert!(tool_calls.is_empty());
    }

    async fn anthropic_stream_of(sse: &str) -> ChatResponse {
        anthropic_stream_collecting(sse, false).await.response
    }

    /// One streamed call: what it returned, and every piece it sent on
    /// `text_tx`, in order. `hang_up` drops the receiving end first.
    #[derive(Debug)]
    struct Streamed {
        response: ChatResponse,
        pieces: Vec<String>,
    }

    impl Streamed {
        fn pieces_joined(&self) -> String {
            self.pieces.concat()
        }
    }

    async fn anthropic_stream_collecting(sse: &str, hang_up: bool) -> Streamed {
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::method("POST"))
            .and(wiremock::matchers::path("/v1/messages"))
            .respond_with(
                wiremock::ResponseTemplate::new(200)
                    .set_body_raw(sse.as_bytes(), "text/event-stream"),
            )
            .expect(1)
            .mount(&server)
            .await;

        let provider =
            RigProvider::for_provider_with_url("anthropic", Some("k"), Some(&server.uri()))
                .expect("construct");
        let messages = vec![ChatMessage::user("weather in Jakarta?")];
        let tools = vec![probe_tool()];
        let (tx, rx) = mpsc::channel::<String>(16);
        let mut rx = (!hang_up).then_some(rx);

        let response = provider
            .chat_stream(
                ChatRequest {
                    messages: &messages,
                    tools: Some(&tools),
                },
                "claude-3-haiku-20240307",
                0.2,
                tx,
            )
            .await
            .expect("stream against the mock");
        let mut pieces = Vec::new();
        if let Some(rx) = rx.as_mut() {
            while let Ok(piece) = rx.try_recv() {
                pieces.push(piece);
            }
        }
        Streamed { response, pieces }
    }

    /// Anthropic SSE for one `thinking` block with `thinking` as its text,
    /// optionally followed by a `text` block with `answer`, or by a tool call.
    fn anthropic_thinking_sse(thinking: &str, after: &str) -> String {
        let start = r#"{"type":"message_start","message":{"id":"msg_r","type":"message","role":"assistant","model":"claude-3-haiku-20240307","content":[],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":4,"output_tokens":1}}}"#;
        format!(
            concat!(
                "event: message_start\ndata: {start}\n\n",
                "event: content_block_start\n",
                r#"data: {{"type":"content_block_start","index":0,"content_block":{{"type":"thinking","thinking":"","signature":""}}}}"#,
                "\n\n",
                "event: content_block_delta\n",
                r#"data: {{"type":"content_block_delta","index":0,"delta":{{"type":"thinking_delta","thinking":"{thinking}"}}}}"#,
                "\n\n",
                "event: content_block_stop\n",
                r#"data: {{"type":"content_block_stop","index":0}}"#,
                "\n\n",
                "{after}",
                "event: message_delta\n",
                r#"data: {{"type":"message_delta","delta":{{"stop_reason":"end_turn","stop_sequence":null}},"usage":{{"output_tokens":7}}}}"#,
                "\n\n",
                "event: message_stop\n",
                r#"data: {{"type":"message_stop"}}"#,
                "\n\n",
            ),
            start = start,
            thinking = thinking,
            after = after,
        )
    }

    /// A text block with `text`, as the Anthropic stream sends it at index 1.
    fn anthropic_text_block_sse(text: &str) -> String {
        format!(
            concat!(
                "event: content_block_start\n",
                r#"data: {{"type":"content_block_start","index":1,"content_block":{{"type":"text","text":""}}}}"#,
                "\n\n",
                "event: content_block_delta\n",
                r#"data: {{"type":"content_block_delta","index":1,"delta":{{"type":"text_delta","text":"{text}"}}}}"#,
                "\n\n",
                "event: content_block_stop\n",
                r#"data: {{"type":"content_block_stop","index":1}}"#,
                "\n\n",
            ),
            text = text,
        )
    }

    /// A tool call block at index 1, as the Anthropic stream sends it.
    fn anthropic_tool_block_sse() -> String {
        concat!(
            "event: content_block_start\n",
            r#"data: {"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_1","name":"get_weather","input":{}}}"#,
            "\n\n",
            "event: content_block_delta\n",
            r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"city\":\"Jakarta\"}"}}"#,
            "\n\n",
            "event: content_block_stop\n",
            r#"data: {"type":"content_block_stop","index":1}"#,
            "\n\n",
        )
        .to_string()
    }

    #[tokio::test]
    async fn anthropic_stream_sends_only_the_text_when_thinking_came_first() {
        let streamed = anthropic_stream_collecting(
            &anthropic_thinking_sse("Thinking it over.", &anthropic_text_block_sse("1 line.")),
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

    /// Thinking with no text: the thinking is the reply, and it is sent once.
    /// `rig_native` sent only `Text` items, so before the fix nothing was sent.
    /// The assertion is the invariant itself: the pieces equal the returned
    /// text, whatever that text is.
    #[tokio::test]
    async fn anthropic_stream_sends_the_thinking_once_when_there_is_nothing_else() {
        let streamed =
            anthropic_stream_collecting(&anthropic_thinking_sse("Only thinking.", ""), false).await;

        let reply = streamed.response.text.clone().unwrap_or_default();
        assert!(
            reply.contains("Only thinking."),
            "the thinking is the reply: {streamed:?}"
        );
        assert_eq!(
            streamed.pieces_joined(),
            reply,
            "pieces: {:?}",
            streamed.pieces
        );
    }

    #[tokio::test]
    async fn anthropic_stream_sends_nothing_when_thinking_ends_in_a_tool_call() {
        let streamed = anthropic_stream_collecting(
            &anthropic_thinking_sse(
                "The user wants the weather. I should call the tool.",
                &anthropic_tool_block_sse(),
            ),
            false,
        )
        .await;

        assert!(streamed.pieces.is_empty(), "pieces: {:?}", streamed.pieces);
        assert_eq!(streamed.response.text, None);
        assert_eq!(streamed.response.tool_calls.len(), 1);
    }

    #[tokio::test]
    async fn anthropic_stream_sends_the_text_written_next_to_a_tool_call() {
        let streamed = anthropic_stream_collecting(
            &anthropic_thinking_sse(
                "Thinking.",
                &format!(
                    "{}{}",
                    anthropic_text_block_sse("Checking that."),
                    anthropic_tool_block_sse()
                ),
            ),
            false,
        )
        .await;

        assert_eq!(streamed.pieces_joined(), "Checking that.");
        assert_eq!(streamed.response.text.as_deref(), Some("Checking that."));
    }

    #[tokio::test]
    async fn anthropic_stream_returns_only_the_text_when_the_consumer_hangs_up() {
        let streamed = anthropic_stream_collecting(
            &anthropic_thinking_sse("Thinking it over.", &anthropic_text_block_sse("1 line.")),
            true,
        )
        .await;

        assert_eq!(streamed.response.text.as_deref(), Some("1 line."));
    }

    /// The rig stream surfaces the provider's final usage, so a streamed turn
    /// counts like a non-streamed one. The Anthropic fixture carries input
    /// tokens on `message_start` and output tokens on `message_delta`.
    #[tokio::test]
    async fn anthropic_stream_reports_the_usage_the_endpoint_sent() {
        let sse = concat!(
            "event: message_start\n",
            r#"data: {"type":"message_start","message":{"id":"msg_u","type":"message","role":"assistant","model":"claude-3-haiku-20240307","content":[],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":4,"output_tokens":1}}}"#,
            "\n\n",
            "event: content_block_start\n",
            r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#,
            "\n\n",
            "event: content_block_delta\n",
            r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"ok"}}"#,
            "\n\n",
            "event: content_block_stop\n",
            r#"data: {"type":"content_block_stop","index":0}"#,
            "\n\n",
            "event: message_delta\n",
            r#"data: {"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},"usage":{"output_tokens":7}}"#,
            "\n\n",
            "event: message_stop\n",
            r#"data: {"type":"message_stop"}"#,
            "\n\n",
        );

        let response = anthropic_stream_of(sse).await;
        let usage = response.usage.expect("the stream reports usage");
        assert_eq!(usage.input_tokens, 4);
        assert_eq!(usage.output_tokens, 7);
        assert_eq!(usage.total_tokens, 11);
    }

    /// The streaming twin of `flatten_assistant`: a thinking block followed by
    /// a tool call must come back as the tool call alone.
    #[tokio::test]
    async fn anthropic_stream_drops_thinking_when_the_response_has_a_tool_call() {
        let resp = anthropic_stream_of(concat!(
            "event: message_start\n",
            r#"data: {"type":"message_start","message":{"id":"msg_t","type":"message","role":"assistant","model":"claude-3-haiku-20240307","content":[],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":4,"output_tokens":1}}}"#,
            "\n\n",
            "event: content_block_start\n",
            r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}}"#,
            "\n\n",
            "event: content_block_delta\n",
            r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"The user wants the weather. I should call the tool."}}"#,
            "\n\n",
            "event: content_block_stop\n",
            r#"data: {"type":"content_block_stop","index":0}"#,
            "\n\n",
            "event: content_block_start\n",
            r#"data: {"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_1","name":"get_weather","input":{}}}"#,
            "\n\n",
            "event: content_block_delta\n",
            r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"city\":\"Jakarta\"}"}}"#,
            "\n\n",
            "event: content_block_stop\n",
            r#"data: {"type":"content_block_stop","index":1}"#,
            "\n\n",
            "event: message_delta\n",
            r#"data: {"type":"message_delta","delta":{"stop_reason":"tool_use","stop_sequence":null},"usage":{"output_tokens":7}}"#,
            "\n\n",
            "event: message_stop\n",
            r#"data: {"type":"message_stop"}"#,
            "\n\n",
        ))
        .await;

        assert_eq!(resp.tool_calls.len(), 1, "resp was {resp:?}");
        assert_eq!(resp.tool_calls[0].name, "get_weather");
        assert_eq!(resp.text, None, "thinking became text: {resp:?}");
    }

    /// A stream with only a thinking block and no tool call still answers with
    /// the thinking, as it did before reasoning was kept out of the text.
    #[tokio::test]
    async fn anthropic_stream_still_answers_with_thinking_when_there_is_nothing_else() {
        let resp = anthropic_stream_of(concat!(
            "event: message_start\n",
            r#"data: {"type":"message_start","message":{"id":"msg_t","type":"message","role":"assistant","model":"claude-3-haiku-20240307","content":[],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":4,"output_tokens":1}}}"#,
            "\n\n",
            "event: content_block_start\n",
            r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}}"#,
            "\n\n",
            "event: content_block_delta\n",
            r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"Only thinking."}}"#,
            "\n\n",
            "event: content_block_stop\n",
            r#"data: {"type":"content_block_stop","index":0}"#,
            "\n\n",
            "event: message_delta\n",
            r#"data: {"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},"usage":{"output_tokens":7}}"#,
            "\n\n",
            "event: message_stop\n",
            r#"data: {"type":"message_stop"}"#,
            "\n\n",
        ))
        .await;

        assert!(resp.tool_calls.is_empty(), "resp was {resp:?}");
        let text = resp.text.as_deref().unwrap_or_default();
        assert!(text.contains("Only thinking."), "resp was {resp:?}");
    }

    #[test]
    fn for_provider_rejects_unknown() {
        let err = RigProvider::for_provider("nonexistent", Some("k")).unwrap_err();
        assert!(err.to_string().contains("doesn't support"));
    }

    /// A keyless rig provider still constructs — the gateway must bind with
    /// an unkeyed default provider — and the first request fails with the
    /// typed missing-key error naming the environment variable, the same
    /// type the factory used to return from the builder.
    #[tokio::test]
    async fn for_provider_defers_a_missing_key_to_the_first_request() {
        let provider =
            RigProvider::for_provider("anthropic", None).expect("a keyless provider must build");
        let messages = vec![ChatMessage::user("hello")];
        let err = provider
            .chat(
                ChatRequest {
                    messages: &messages,
                    tools: None,
                },
                "claude-3-haiku-20240307",
                0.0,
            )
            .await
            .expect_err("a missing API key must fail the request");
        assert_eq!(
            crate::providers::provider_key_missing::provider_key_missing(&err)
                .map(|e| e.sentence()),
            Some(
                "provider anthropic: API key not set; set ANTHROPIC_API_KEY or store a key in config"
                    .to_string()
            ),
            "the refusal must be the typed missing-key error: {err:?}"
        );
    }

    #[test]
    fn for_provider_constructs_anthropic_with_key() {
        let p = RigProvider::for_provider("anthropic", Some("sk-fake")).expect("ctor");
        assert_eq!(p.canonical_name, "anthropic");
    }

    /// `for_provider_with_url("anthropic", ..)` is the reroute target for
    /// the `anthropic-custom:` factory branch in `mod.rs`. The `Provider`
    /// trait has no base-URL getter and `Box<dyn Provider>` isn't
    /// downcastable, so `is_ok()` on construction can't prove the custom
    /// URL was actually threaded through to rig's HTTP client — a naive
    /// reroute could silently drop it and still construct fine. Instead,
    /// point the custom base URL at a wiremock server and prove the
    /// client actually sent its request there: if `.base_url(url)` weren't
    /// wired up, rig would fall back to the real `api.anthropic.com` and
    /// this mock would never see a request.
    #[tokio::test]
    async fn for_provider_with_url_anthropic_honors_custom_base_url() {
        let mock_server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::method("POST"))
            .and(wiremock::matchers::path("/v1/messages"))
            .respond_with(
                wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "type": "message",
                    "id": "msg_test",
                    "model": "claude-3-haiku-20240307",
                    "role": "assistant",
                    "content": [{"type": "text", "text": "hello from mock"}],
                    "usage": {"input_tokens": 1, "output_tokens": 1}
                })),
            )
            .expect(1)
            .mount(&mock_server)
            .await;

        let provider = RigProvider::for_provider_with_url(
            "anthropic",
            Some("test-key"),
            Some(&mock_server.uri()),
        )
        .expect("construct anthropic provider with custom base url");

        let result = provider
            .chat_with_system(None, "hi", "claude-3-haiku-20240307", 0.5)
            .await;

        // The core assertion: exactly one request landed on the mock. This
        // is what proves the custom base URL was honored, independent of
        // whether the mocked response happens to parse cleanly.
        mock_server.verify().await;

        assert_eq!(
            result.expect("chat should succeed against the mock server"),
            "hello from mock"
        );
    }

    #[test]
    fn for_provider_constructs_openai_with_key() {
        let p = RigProvider::for_provider("openai", Some("sk-fake")).expect("ctor");
        assert_eq!(p.canonical_name, "openai");
    }

    #[test]
    fn for_provider_constructs_gemini_with_key() {
        let p = RigProvider::for_provider("gemini", Some("AIza-fake")).expect("ctor");
        assert_eq!(p.canonical_name, "gemini");
    }

    #[test]
    fn capabilities_declare_native_tools_and_vision_and_streaming() {
        let p = RigProvider::for_provider("anthropic", Some("sk")).unwrap();
        let caps = p.capabilities();
        assert!(caps.native_tool_calling);
        assert!(caps.vision);
        assert!(p.supports_streaming());
    }

    #[test]
    fn build_rig_request_flattens_system_to_preamble() {
        let messages = vec![ChatMessage::system("be brief"), ChatMessage::user("hi")];
        let req = build_rig_request(
            ChatRequest {
                messages: &messages,
                tools: None,
            },
            "test-model",
            0.5,
        )
        .unwrap();
        assert_eq!(req.preamble.as_deref(), Some("be brief"));
        assert_eq!(req.model.as_deref(), Some("test-model"));
        assert_eq!(req.temperature, Some(0.5));
        // System extracted; only the user message remains in history.
        assert_eq!(req.chat_history.len(), 1);
    }

    #[test]
    fn model_locks_temperature_flags_reasoning_models_only() {
        for m in [
            "gpt-5-mini",
            "gpt-5.5",
            "gpt-5.5-codex",
            "o1",
            "o3-mini",
            "o4-mini",
            "openai/gpt-5-nano",
        ] {
            assert!(model_locks_temperature(m), "{m} should lock temperature");
        }
        for m in [
            "gpt-4o",
            "gpt-4o-mini",
            "claude-sonnet-4-6",
            "gemini-2.0-flash",
        ] {
            assert!(!model_locks_temperature(m), "{m} should allow temperature");
        }
    }

    #[test]
    fn build_rig_request_omits_temperature_for_reasoning_models() {
        let messages = vec![ChatMessage::user("hi")];
        let req = build_rig_request(
            ChatRequest {
                messages: &messages,
                tools: None,
            },
            "gpt-5-mini",
            0.7,
        )
        .unwrap();
        assert_eq!(
            req.temperature, None,
            "gpt-5 models reject a custom temperature; it must be omitted"
        );
    }

    #[test]
    fn build_rig_request_concatenates_multiple_system_messages() {
        let messages = vec![
            ChatMessage::system("be brief"),
            ChatMessage::system("also formal"),
            ChatMessage::user("hi"),
        ];
        let req = build_rig_request(
            ChatRequest {
                messages: &messages,
                tools: None,
            },
            "m",
            0.0,
        )
        .unwrap();
        let preamble = req.preamble.expect("preamble");
        assert!(preamble.contains("be brief"));
        assert!(preamble.contains("also formal"));
    }

    #[test]
    fn build_rig_request_carries_tools() {
        let tools = vec![ToolSpec {
            name: "shell".into(),
            description: "Run a shell command".into(),
            parameters: serde_json::json!({"type": "object"}),
        }];
        let messages = vec![ChatMessage::user("hi")];
        let req = build_rig_request(
            ChatRequest {
                messages: &messages,
                tools: Some(&tools),
            },
            "m",
            0.0,
        )
        .unwrap();
        assert_eq!(req.tools.len(), 1);
        assert_eq!(req.tools[0].name, "shell");
    }

    #[test]
    fn build_rig_request_rebuilds_assistant_tool_calls() {
        // The agent loop stores an assistant tool turn as JSON in `content`:
        // {"content": <str|null>, "tool_calls": [{"id","name","arguments"}]}.
        // It must be rebuilt as a structured AssistantContent::ToolCall (id
        // preserved), not flattened into plain text.
        let assistant_json = serde_json::json!({
            "content": serde_json::Value::Null,
            "tool_calls": [{
                "id": "call_1",
                "name": "glob_search",
                "arguments": "{\"pattern\":\"**/*\"}"
            }]
        })
        .to_string();
        let messages = vec![
            ChatMessage::user("find files"),
            ChatMessage {
                role: "assistant".into(),
                content: assistant_json,
            },
        ];
        let req = build_rig_request(
            ChatRequest {
                messages: &messages,
                tools: None,
            },
            "gpt-5-mini",
            0.0,
        )
        .unwrap();

        let found = req.chat_history.clone().into_iter().any(|m| match m {
            RigMessage::Assistant { content, .. } => content.into_iter().any(|c| {
                matches!(
                    c,
                    AssistantContent::ToolCall(tc)
                        if tc.id == "call_1" && tc.function.name == "glob_search"
                )
            }),
            _ => false,
        });
        assert!(
            found,
            "assistant tool_calls must be rebuilt as AssistantContent::ToolCall with id preserved"
        );
    }

    #[test]
    fn build_rig_request_uses_real_tool_call_id() {
        // The tool result is stored as {"tool_call_id": <id>, "content": <result>}.
        // The real id must reach rig's ToolResult — never the "unknown" placeholder,
        // which OpenAI rejects as an unmatched tool message.
        let assistant_json = serde_json::json!({
            "content": serde_json::Value::Null,
            "tool_calls": [{"id": "call_1", "name": "glob_search", "arguments": "{}"}]
        })
        .to_string();
        let tool_json = serde_json::json!({
            "tool_call_id": "call_1",
            "content": "3 files found"
        })
        .to_string();
        let messages = vec![
            ChatMessage::user("find files"),
            ChatMessage {
                role: "assistant".into(),
                content: assistant_json,
            },
            ChatMessage {
                role: "tool".into(),
                content: tool_json,
            },
        ];
        let req = build_rig_request(
            ChatRequest {
                messages: &messages,
                tools: None,
            },
            "gpt-5-mini",
            0.0,
        )
        .unwrap();

        let ids: Vec<String> = req
            .chat_history
            .clone()
            .into_iter()
            .filter_map(|m| match m {
                RigMessage::User { content } => content.into_iter().find_map(|c| match c {
                    rig_core::completion::message::UserContent::ToolResult(tr) => Some(tr.id),
                    _ => None,
                }),
                _ => None,
            })
            .collect();
        assert!(
            ids.contains(&"call_1".to_string()),
            "tool result must carry the real tool_call_id; got {ids:?}"
        );
        assert!(
            !ids.iter().any(|id| id == "unknown"),
            "tool result must not use the 'unknown' placeholder id"
        );
    }

    #[test]
    fn build_rig_request_keeps_plain_assistant_text() {
        // Regression guard: a plain (non-JSON) assistant message must still
        // become a text block, not be mistaken for a tool turn.
        let messages = vec![
            ChatMessage::user("hi"),
            ChatMessage::assistant("just text, no tools"),
        ];
        let req = build_rig_request(
            ChatRequest {
                messages: &messages,
                tools: None,
            },
            "m",
            0.0,
        )
        .unwrap();
        let has_text = req.chat_history.clone().into_iter().any(|m| match m {
            RigMessage::Assistant { content, .. } => content
                .into_iter()
                .any(|c| matches!(c, AssistantContent::Text(t) if t.text == "just text, no tools")),
            _ => false,
        });
        assert!(has_text, "plain assistant text must remain a text block");
    }

    #[test]
    fn dedupe_tool_calls_collapses_same_id() {
        // rig's streaming can surface one logical tool call twice (the
        // immediate-complete event plus the delta-accumulated copy). OpenAI
        // assigns a unique id per call, so two entries sharing an id are a
        // duplicate and must collapse — otherwise the next request 400s.
        let calls = vec![
            ToolCall {
                id: "call_1".into(),
                name: "glob_search".into(),
                arguments: "{\"pattern\":\"**/*\"}".into(),
            },
            ToolCall {
                id: "call_1".into(),
                name: "glob_search".into(),
                arguments: "{\"pattern\":\"**/*\"}".into(),
            },
        ];
        let deduped = dedupe_tool_calls_by_id(calls);
        assert_eq!(deduped.len(), 1, "same-id duplicates must collapse to one");
        assert_eq!(deduped[0].id, "call_1");
        assert_eq!(deduped[0].arguments, "{\"pattern\":\"**/*\"}");
    }

    #[test]
    fn dedupe_tool_calls_prefers_complete_args() {
        // If the duplicate carries the full args and the first was an empty
        // start stub, keep the complete arguments.
        let calls = vec![
            ToolCall {
                id: "call_1".into(),
                name: "glob_search".into(),
                arguments: String::new(),
            },
            ToolCall {
                id: "call_1".into(),
                name: String::new(),
                arguments: "{\"pattern\":\"src/**\"}".into(),
            },
        ];
        let deduped = dedupe_tool_calls_by_id(calls);
        assert_eq!(deduped.len(), 1);
        assert_eq!(deduped[0].name, "glob_search", "non-empty name retained");
        assert_eq!(
            deduped[0].arguments, "{\"pattern\":\"src/**\"}",
            "complete args retained over empty stub"
        );
    }

    #[test]
    fn dedupe_tool_calls_keeps_distinct_ids_in_order() {
        let calls = vec![
            ToolCall {
                id: "call_a".into(),
                name: "shell".into(),
                arguments: "{}".into(),
            },
            ToolCall {
                id: "call_b".into(),
                name: "file_read".into(),
                arguments: "{}".into(),
            },
        ];
        let deduped = dedupe_tool_calls_by_id(calls);
        assert_eq!(deduped.len(), 2, "distinct ids must all survive");
        assert_eq!(deduped[0].id, "call_a", "order preserved");
        assert_eq!(deduped[1].id, "call_b");
    }

    // ── Anthropic max_tokens tiers ───────────────────────────────

    #[test]
    fn anthropic_max_tokens_gives_the_current_opus_flagship_the_high_tier() {
        // The defect: `claude-opus-4-8` is the "best quality" entry in our own
        // curated table, matched the generic `claude-opus-4` arm, and got half
        // the budget of its two predecessors.
        assert_eq!(anthropic_max_tokens("claude-opus-4-8"), 128_000);
        assert_eq!(anthropic_max_tokens("claude-opus-4-7"), 128_000);
        assert_eq!(anthropic_max_tokens("claude-opus-4-6"), 128_000);
    }

    #[test]
    fn anthropic_max_tokens_does_not_down_tier_models_that_do_not_exist_yet() {
        // This is the assertion that encodes the lesson. Pinning `4-8` alone
        // would pass again the day `4-9` ships and regress in exactly the same
        // way, because the bug was the shape of the match, not one missing arm.
        assert_eq!(anthropic_max_tokens("claude-opus-4-99"), 128_000);
        assert_eq!(anthropic_max_tokens("claude-opus-5"), 128_000);
        assert_eq!(anthropic_max_tokens("claude-sonnet-5"), 64_000);
        assert_eq!(anthropic_max_tokens("claude-fable-5"), 64_000);

        for model in [
            "claude-opus-4-99",
            "claude-opus-5",
            "claude-sonnet-5",
            "claude-fable-5",
        ] {
            assert_ne!(
                anthropic_max_tokens(model),
                4_096,
                "{model} fell to the floor, which truncates silently"
            );
        }
    }

    #[test]
    fn anthropic_max_tokens_preserves_the_known_lower_tiers() {
        // The fix must not move anything that was already correct.
        assert_eq!(anthropic_max_tokens("claude-opus-4"), 64_000);
        assert_eq!(anthropic_max_tokens("claude-opus-4-1"), 64_000);
        assert_eq!(anthropic_max_tokens("claude-opus-4-5"), 64_000);
        assert_eq!(anthropic_max_tokens("claude-sonnet-4-6"), 64_000);
        assert_eq!(anthropic_max_tokens("claude-sonnet-4-5-20250929"), 64_000);
        assert_eq!(anthropic_max_tokens("claude-haiku-4-5-20251001"), 64_000);

        // claude-3.x keeps the 4096 floor — it is that family's real output cap,
        // not a fallback, and rig does not default it.
        assert_eq!(anthropic_max_tokens("claude-3-5-sonnet-20241022"), 4_096);
        assert_eq!(anthropic_max_tokens("claude-3-opus-20240229"), 4_096);
    }

    /// A 1×1 PNG, base64, as `normalize_data_uri` leaves it after the
    /// multimodal step: the marker carries a data URI, never a path.
    const PNG_B64: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

    fn marked_user_message() -> ChatMessage {
        ChatMessage::user(format!(
            "look at this picture\n\n[IMAGE:data:image/png;base64,{PNG_B64}]"
        ))
    }

    #[tokio::test]
    async fn anthropic_wire_sends_the_image_as_an_image_part() {
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::method("POST"))
            .and(wiremock::matchers::path("/v1/messages"))
            .respond_with(
                wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "type": "message", "id": "msg_img", "model": "claude-3-haiku-20240307",
                    "role": "assistant", "content": [{"type": "text", "text": "ok"}],
                    "stop_reason": "end_turn", "usage": {"input_tokens": 1, "output_tokens": 1}
                })),
            )
            .expect(1)
            .mount(&server)
            .await;
        let provider =
            RigProvider::for_provider_with_url("anthropic", Some("k"), Some(&server.uri()))
                .expect("construct");
        let messages = vec![marked_user_message()];
        provider
            .chat(
                ChatRequest {
                    messages: &messages,
                    tools: None,
                },
                "claude-3-haiku-20240307",
                0.2,
            )
            .await
            .expect("chat against the mock");

        let body = first_request_body(&server).await;
        let content = body["messages"][0]["content"].to_string();
        assert!(
            content.contains(r#""type":"image""#) && content.contains(PNG_B64),
            "anthropic must receive an image part with the data: {content}"
        );
        assert!(
            content.contains("look at this picture"),
            "text part kept: {content}"
        );
        assert!(
            !content.contains("[IMAGE:"),
            "no marker text may reach the wire: {content}"
        );
    }

    #[tokio::test]
    async fn openai_wire_sends_the_image_as_an_image_url_part() {
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::method("POST"))
            .and(wiremock::matchers::path("/chat/completions"))
            .respond_with(
                wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "id": "c", "object": "chat.completion", "created": 1_700_000_000_u64,
                    "model": "gpt-4o-mini",
                    "choices": [{"index": 0, "finish_reason": "stop",
                        "message": {"role": "assistant", "content": "ok"}}],
                    "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}
                })),
            )
            .expect(1)
            .mount(&server)
            .await;
        let provider = RigProvider::for_provider_with_url("openai", Some("k"), Some(&server.uri()))
            .expect("construct");
        let messages = vec![marked_user_message()];
        provider
            .chat(
                ChatRequest {
                    messages: &messages,
                    tools: None,
                },
                "gpt-4o-mini",
                0.2,
            )
            .await
            .expect("chat against the mock");

        let body = first_request_body(&server).await;
        let content = body["messages"][0]["content"].to_string();
        assert!(
            content.contains(r#""type":"image_url""#)
                && content.contains(&format!("data:image/png;base64,{PNG_B64}")),
            "openai must receive an image_url part with the data URI: {content}"
        );
        assert!(
            content.contains("look at this picture"),
            "text kept: {content}"
        );
        assert!(!content.contains("[IMAGE:"), "no marker text: {content}");
    }

    #[test]
    fn gemini_native_content_carries_the_image_as_inline_data() {
        // gemini has no base-URL hook (for_provider_with_url ignores it), so
        // the wire is checked at the rig conversion the gemini client runs.
        let req = build_rig_request(
            ChatRequest {
                messages: &[marked_user_message()],
                tools: None,
            },
            "gemini-2.0-flash",
            0.0,
        )
        .unwrap();
        let contents: Vec<rig_core::providers::gemini::completion::gemini_api_types::Content> = req
            .chat_history
            .clone()
            .into_iter()
            .map(|m| m.try_into().expect("gemini converts the user message"))
            .collect();
        let wire = serde_json::to_string(&contents).unwrap();
        assert!(
            wire.contains("inlineData") && wire.contains(PNG_B64),
            "gemini must receive the image as inline data: {wire}"
        );
        assert!(wire.contains("look at this picture"), "text kept: {wire}");
        assert!(!wire.contains("[IMAGE:"), "no marker text: {wire}");
    }
}
