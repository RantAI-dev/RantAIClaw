# Changelog

All notable changes to RantaiClaw are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.39.0-alpha] — 2026-12-03

Paired with claw-ui `v0.3.36`.

**Rolls back to v0.38.0-alpha without a manual fix.** The config schema stays at **40** and the sessions store stays at **3**, so a config and a sessions file that this binary writes load on v0.38.0-alpha. No migration runs on the first start.

### Security

- `pin-project-lite` moves from 0.2.17 to 0.2.19. crates.io yanked every release from 0.2.15 to 0.2.18, and cargo-deny refuses a yanked crate in the lock. (#1242)
- `curve25519-dalek` 5.0.0 moves to 5.1.0 for RUSTSEC-2026-0620 (wrong scalar multiplication on the AVX-512 backend). The 4.1.3 copy pulled by WhatsApp Web's `wa-rs-libsignal` has no patched 4.x release; in 4.x the AVX-512 backend is compiled in only by a nightly compiler, and RantaiClaw builds with stable, so the advisory is waived in `deny.toml` and `sec-audit.yml` with a review date of 2026-12-31. (#1237)
- `calamine` moves to 0.39.0 for RUSTSEC-2026-0628 (denial of service via crafted spreadsheet files). (#1245)

### Fixed

- **A missing key names the provider id and the variable that supplies it.** The OpenAI-compatible providers (`groq`, `fireworks-ai`, `venice`, …) used to answer with the display name as both provider and setting (`provider Groq: API key not set; set Groq or store a key in config`), which is neither the id the operator configured nor a variable they can set, so the console could not show the fix. The sentence now names the configured id and the first environment variable the factory tries for it (`provider groq: API key not set; set GROQ_API_KEY or store a key in config`); a `custom:<url>` endpoint, which has no variable of its own, names no setting at all (`provider custom:https://example.com: API key not set; store a key in config`). The setting comes from the same candidate table credential resolution uses, so the two cannot drift; the display name stays in logs and other messages. No config or credential-precedence change. (#1251)
- **No provider fails to build for a missing key.** `openai`, `anthropic` and `anthropic-custom:<url>` used to fail at construction when no key was stored or exported, so a standalone gateway exited at start (and the daemon retried in a loop) and the console never opened to add the key. Each now builds as a keyless arm that answers every request with the typed `ProviderKeyMissing` (`provider_key_missing`, naming the environment variable, for `anthropic-custom:<url>` the string the operator typed); the gateway and daemon start and serve the console, and setting the key needs no restart. Setup and the TUI's model switch warn/refuse with the variable that fixes it instead of silently saving a config whose turns always fail. Every other construction error (bad URL, unknown provider, malformed custom URL) still fails at construction. (#1249)
- **A chat turn for a provider with no key answers 400 `provider_key_missing`, not 500 `internal_error`.** `POST /api/v1/agent/chat` with `"provider":"openai"` and no OpenAI key used to answer 500; it now answers 400 `provider_key_missing`, and the detail names the provider and the environment variable to set, never a key value. The same code answers the streaming chat route (in its `error` event), `POST /api/v1/cron/{id}/run` for an agent job, and the `POST /webhook` and `POST /triggers/{path}` doors. A provider with a key whose credential the provider refuses still answers 502 `provider_auth_failed`. On every JSON answer the `detail` is the bare sentence (`provider <id>: API key not set; set <ENV> or store a key in config`), with no code prefix, the same as `provider_auth_failed`; the streaming chat route keeps the code in front of that sentence in its `error` event (`provider_key_missing: provider <id>: ...`), and the sentence's separator is now `;` instead of `—` on both forms. (#1241, #1248)
- **Owner-only refusals now name each tool's own reason.** A guest refused by the owner-only gate used to read "(it changes who owns the bot)" for every tool; now each refusal states a reason true for that tool (for example, `cron_add` names scheduling), while the refusal itself and who is refused are unchanged. (#1240)
- **Tests that capture log output no longer race each other under the parallel test runner.** Log-capture tests install a scoped tracing subscriber to catch the output of the code under test, and two such tests running at once could see each other's (or an empty) capture because the subscriber install is process-wide. Every capture test now holds one shared test-only lock for its whole capture window, so captures never interleave; no production behaviour changed. (#1239)
- **LM Studio now honours the `api_url` base URL override.** The LM Studio provider previously always sent requests to `http://localhost:1234/v1`, ignoring a configured `api_url`; it now uses `api_url` when set, falling back to `http://localhost:1234/v1` when no override is given. (#1238)
- **A WhatsApp Web session that reached QR pairing but was never scanned no longer reads healthy in the doctor.** The store writes a `device` row with generated keys before pairing, with `pn`, `lid` and `account` still NULL; only a successful pair writes the `account` identity (the library's `SetAccount` path). Both the general doctor and `rantaiclaw channel doctor` used to report "session present" for that pre-pairing state. The probe now opens the session file read-only and requires `id = 1 AND account IS NOT NULL`; a pre-pairing row is reported as not linked, with the same QR/setup hint as a missing file, while a linked store still reads healthy. The probe never creates, migrates or writes the session file and does not block a running daemon. No config, dependency, endpoint or pairing-flow change. (#1233, #1234)
- **Slack users can redeem pairing codes in a form their client can send.** Slack refuses any message starting with `/` that is not a registered slash command, so `/claim <code>` and `/bind <code>` never reached the bot. A whole Slack message of exactly two tokens, `claim <code>` or `bind <code>` with the verb case-insensitive and the code passing the existing plausibility check, is now rewritten to the shared parser's slash form on the Slack surface only; an ordinary sentence such as `claim the refund for order 12` stays chat, and no other channel gains the shortcut. Pairing hints printed for a Slack channel name the slash-free form, hints printed without a known channel name both forms, and the approval relay's "which one?" and refusal hints on Slack say `approve <name>` without a slash, matching the prompt Slack already sends. No code-minting or validation change, no config schema or dependency change, and no other channel's command form changed. (#1232)
- The release workflow checks for each release archive without a grep pipe, so a missing archive fails the check instead of passing silently. (#1250)
- Dependabot dependency updates: `russh`, the rust-all group, `distroless/cc-debian13`, the Rust toolchain, and the GitHub Actions `actions-all` group. (#1204, #1227, #1151, #1166, #1231)

## [0.38.0-alpha] — 2026-11-27

Paired with claw-ui `v0.3.35`.

**Rolls back to v0.37.0-alpha without a manual fix.** No config schema or dependency change from v0.37.0-alpha (`src/config/schema.rs`, `Cargo.toml` and `Cargo.lock` unchanged apart from the package version), so rolling back to v0.37.0-alpha needs no manual migration.

### Security

- **A knowledge-base search can no longer surface another conversation's attachments.** `SearchFilter` (category, groups, document ids) was applied only by the vector arm: the keyword (BM25) arm and the GraphRAG arm ignored it, and the document inventory in the answer context listed the whole knowledge base when no group was sent. A chat search scoped to one conversation — or to an existing group with no documents — could therefore return another conversation's chunks, with the tell-tale empty title of a BM25-only hit. All three candidate sources and the inventory now resolve their allowed document set through the same store helper, applying the constraint in the store query rather than fetching and discarding; an unscoped search follows the same code paths as before. The request and response shapes, config schema, and group-door behavior are unchanged. (#1229)

### Fixed

- **Deleting a knowledge-base group no longer leaves a stale id behind that breaks console search.** `DELETE /api/v1/kb/groups/{id}` removed the group from the store but left its id in the persona's `always_on_kbs` (set through `PUT /api/v1/personality`). The console sends that list as `groups` on every chat search, so after a delete every console search answered `404 group <id> not found` at the door check, and the chat silently lost all knowledge-base context, including the conversation's own attachments that ride along on the same request. The delete door now removes the id from the persona file in the same request, writing `persona.toml` only when it actually held the id; when the persona cleanup itself fails, the delete answers `500 internal_error` naming the group as already deleted instead of a misleading success. `GET /api/v1/personality` additionally answers `always_on_kbs` without ids whose group no longer exists — a read-only filter, so the file is only rewritten by the next persona save or group delete — which cleans up ids left behind by deletes from before this fix. A group id a client types that never existed is still refused, and the other door checks are unchanged. (#1228)
- **A knowledge-base extractor failure names the failed service, not the fallback chain.** When both legs of a composite extractor chain failed, `kb ingest` and the upload API answered `extractor_unavailable` with the chain's internal label inside the sentence — `the Fallback(MinerU service+MinerU service) upstream is unreachable or returned an error`, or `Fallback(SmartRouter(unpdf+openai/gpt-4.1-nano)+unpdf)` — because a composite stamped its `Fallback(…)`/`SmartRouter(…)`/`Hybrid(…)` label into the error it built from its causes. Composite extractor errors now carry the plain names of the services that actually failed, read back from the causes themselves, so two dead MinerU slots read "the MinerU service upstream is unreachable or returned an error" and a failing `smart` chain names `MinerU service` (or the configured vision model) instead of the nested label. Single-extractor wording, the `422`/`502` codes and the `{error, detail}` body shape are unchanged, and operator logs keep the composite labels they already had. (#1226)
- **The gateway and the daemon flush their telemetry observer on a graceful shutdown.** A long-running `rantaiclaw gateway` or `rantaiclaw daemon` never called `Observer::flush`, so metrics and spans recorded since the last OpenTelemetry export were lost on every SIGTERM or supervisor stop. The flush now runs once where each process owns its observer, after serving has stopped: at the end of a gateway run (after the config reloader is cancelled and the tunnel is down), after the daemon's drain once every supervised component is down — which also covers the cron scheduler and the heartbeat worker, whose aborted clones cannot flush themselves — and at the end of a channel runtime's teardown for the `channels` server and the TUI-hosted runtime. A repeated flush of the same shared observer is harmless for OpenTelemetry and a no-op for Prometheus. The standalone gateway's webhook dispatch now records through that same flushed observer instead of a private one that was never flushed. (#1225)
- **An unknown knowledge-base group is refused on every door.** `rantaiclaw kb search --group <id>`, `rantaiclaw kb graph --group <id>`, `GET /api/v1/kb/groups/{id}/documents`, `POST /api/v1/kb/search` with an unknown `groups` id and `GET /api/v1/kb/graph?group=<id>` all answered an empty result with exit `0` / `200` for an id no group uses — reading as "an empty group" to a caller that checks only the status. Each door now answers the existing not-found error naming the group before any embedding call: a TOON `error[not_found]` block with exit `1` on the CLI, a `404` body on HTTP. `kb ingest --group` (which takes group names), the group CRUD routes and the upload route already refused. A group that exists but is empty still answers its normal empty result. (#1224)
- **A failed knowledge-base re-extract keeps the document's old entity graph.** `POST /api/v1/kb/documents/{id}/re-extract` (and the same step behind `kb ingest`) deleted a document's stored entities and relations before asking the model for new ones, so a chat-endpoint outage answered `502 extraction_failed` and wiped the document's graph to zero in the same stroke. Extraction now completes before the store is touched: a wholly failed run answers 502 with the old graph intact — the retry the 502 promises is a real one — and a successful re-extract still replaces the old graph completely. (#1223)

## [0.37.0-alpha] — 2026-11-25

Sync chat and config-model answers no longer carry a provider id's userinfo or query, and a rejected key now reads as a rejected key on the knowledge base CLI, in cron which records one failed run per click, and on the console. Unknown channel and cron ids exit non-zero, and OpenTelemetry posts each signal to its own path with a one-shot `agent -m` run flushing before exit. A `custom:` base with a query now reaches the right path.

**Rolls back to v0.36.0-alpha without a manual fix.** The config schema stays at **40** and the sessions store stays at **3**, so a config and a sessions file that this binary writes load on v0.36.0-alpha. No migration runs on the first start.

### Security

- **The sync chat answer and the config model answer no longer carry a provider id's userinfo or query.** `POST /api/v1/agent/chat` without an SSE `Accept` answers `provider` as `/status` shows it, and `PUT /api/v1/config/model` answers `default_provider` and its no-key `warning` the same way. A client that sends the redacted form back still resolves to the configured provider, and the second turn of a chat reaches the same endpoint with the stored key. `/config` and `/secrets` are unchanged.
- `url` 2.5.9 fixes RUSTSEC-2026-0592: `Url::origin()` overflowed the stack on nested `blob:` URLs in 2.5.8. `form_urlencoded` moves from 1.2.2 to 1.2.3 with it.

### Fixed

- **`rantaiclaw kb` prints `provider_auth_failed` for a rejected key, and never prints an upstream body.** An embedding or chat endpoint that answers `401` or `403` made every `kb` command print `internal,embedding api error: status=401 body=…`, putting the upstream body — which can echo the credential back — on stdout. Those two statuses now print the `provider_auth_failed` code and the fixed sentence the gateway answers, then exit `1`, and the sentences live beside the unreachable-upstream sentence so the gateway and the CLI share one wording. Any other upstream error status now prints the `embedding_upstream`/`chat_upstream` code with the service and the status alone — the `internal` arm kept printing the body for those — and no `kb` command prints an upstream body or URL anymore.
- **One manual cron run of an agent job records one failed run for a rejected key.** The scheduler retried a provider `401`/`403` like any other failure, so one Run click (or one scheduled tick) recorded `scheduler_retries + 1` identical failed runs, each re-sending the same rejected credential. A provider-auth failure now stops the retry loop after that attempt, manual and scheduled alike; every other failure keeps its retries.
- **The memory 502 for a rejected embedding key names the embedding provider, not `openai`.** The memory store serves any configured OpenAI-compatible endpoint through one hardcoded transport whose id is `openai`, so a `custom:` endpoint's 401 read "provider openai rejected the credential". The sentence is now "the embedding provider rejected the credential (HTTP 401)"; provider-id sentences on the chat, cron and MiniMax paths are unchanged.
- **KB extractor errors name the service, not a Rust type name.** The `extractor_unavailable` detail said `the VisionImageExtractor extractor upstream is unreachable or returned an error`, and a MinerU outage read `Fallback(MineruExtractor+MineruExtractor)` the same way. The labels are now `vision service`, `MinerU service` and `OCR service`, and the detail reads "the vision service upstream is unreachable or returned an error".
- **A `custom:` provider base URL with a query string reaches the right path.** URLs were built by appending to the whole base, so `custom:http://host/v1?key=abc` requested `/v1?key=abc/chat/completions`, `/v1?key=abc/models` and `/v1?key=abc/responses` and got 404s. The chat, model-list and responses URLs now append to the base's path, keeping the query and the userinfo where they belong; a base without a query builds byte-identical URLs, and the Bearer credential a request sends is unchanged.
- `rantaiclaw channel add <type>` and `rantaiclaw channel remove <name>` now exit non-zero and name the value when it is not in the channel catalog. A catalog value still prints the guidance and exits 0.
- `rantaiclaw cron runs <id>` now exits non-zero with the not-found error when no job has that id, instead of printing an empty history and exiting 0. The gateway's `GET /api/v1/cron/{id}/runs` keeps reporting an empty history.
- OpenTelemetry (`observability-otel`) posts traces to `<otel_endpoint>/v1/traces` and metrics to `<otel_endpoint>/v1/metrics`. Both used to post to the bare endpoint. A value that already ends with the signal path is used as it is.
- A one-shot `agent -m` run flushes its spans and metrics before it returns, so the OTel collector receives the run's data.

## [0.36.0-alpha] — 2026-11-22

The provider-key release. A provider id or endpoint URL no longer carries its userinfo or query at
any sink: logs, metrics, error bodies, `/status`, `/doctor`, the knowledge base and the onboarding
refresh line. A provider that rejects the key answers `502 provider_auth_failed` on every route
that calls it, and the console says the key was rejected instead of reporting an outage. A single
Enter in the TUI runs a partial command only when that command is read-only. The console pin moves
from `v0.3.32` to `v0.3.33`.

**Rolls back to v0.35.0-alpha without a manual fix.** The config schema stays at **40** and the
sessions store stays at **3**, so a config and a sessions file that this binary writes load on
v0.35.0-alpha. No migration runs on the first start.

### Security

- `POST /api/v1/providers/{id}/models/refresh` no longer prints a `custom:` provider id with its userinfo or query to stdout, which is the daemon's journal under systemd. The "Refreshed ... model cache" line, the stale-cache fallback line and the empty-list error now show the id without them.
- **GET /api/v1/status and GET /api/v1/doctor no longer answer the userinfo or the query of a provider id or endpoint URL.** The status `provider` is the id without them, and every string in the doctor answer is scrubbed the same way. A client that sends that redacted id back to the models, refresh, chat or config model routes gets the configured provider, or a 400 when the redacted form matches more than one configured provider. /config and /secrets are unchanged.
- The email channel uses `lettre` 0.11.24, which fixes six advisories in 0.11.23 (RUSTSEC-2026-0560 to RUSTSEC-2026-0565). The one that reaches RantaiClaw directly is RUSTSEC-2026-0560: on a STARTTLS connection (port 587, the default for `starttls_relay`), a man-in-the-middle could append forged replies to the cleartext `STARTTLS` answer and make a rejected message look accepted. The others cover SMTP command injection through bare LF or CR, an address with a quoted local part sent to a different mailbox, and panics or unbounded memory on a malicious server's reply.
- The CI security audit waives six RustSec advisories until 2026-12-15, each with its reason in `deny.toml` and `.github/workflows/sec-audit.yml`. RUSTSEC-2026-0543 and RUSTSEC-2026-0555 flag `chrono` 0.4.45 and `chrono-tz` 0.10.4 as unmaintained, with no patched version. RUSTSEC-2026-0545, -0546, -0547 and -0548 affect `zip` 8.6.0, which only `docx-rs` reaches, behind the opt-in `kb-office` feature. No code in `src` calls the affected APIs. No crate is bumped for these waivers.
- Log lines, observer events and metric labels no longer carry the userinfo or the query string of a provider id or endpoint URL; gateway error bodies and KB errors no longer carry them either. A KB embedding or chat call that gets no response now answers `502 upstream_unreachable` instead of `500 internal_error`, and the KB CLI prints a fixed line for it. One limit: a password with an unescaped `/`, `<`, `>`, `"` or backtick, which RFC 3986 does not allow in userinfo, can still be cut short in a log line; percent-encode such characters.

### Fixed

- **A `custom:` provider id is printed without its userinfo or query.** A `custom:` endpoint can
  carry a password or a key in its URL. The failover notice, which is printed, and the provider
  log fields now show the id without them.

- **A provider's rejected key answers `502 provider_auth_failed` on the chat routes, the `POST /webhook` and `POST /triggers/{path}` doors, the KB search, ingest (for a rejected embedding key only) and re-extract routes, the `POST /api/v1/memory` write, and the cron run of an agent job.** The webhook and trigger doors answered `500` before, so a caller could not tell a wrong key from a provider that failed for its own reasons. The chat and cron answers name the provider id and the upstream status, the KB answers name only the service, and no answer carries the upstream body or the key. A memory write with a rejected embedding key stores no note, and the `memory_store` agent tool returns an error where it used to save the note without a vector. An embedding outage that is not a rejected credential still degrades to a note without a vector. Memory search (`GET /api/v1/memory?q=`) keeps keyword-only results with `200` by design, because a failed recall would read as "the agent has no memory".

- **`PUT /api/v1/config/knowledge` uses the probe of `kb enable`.** The probe refuses the request
  with `400` when the embedding endpoint answers with an error status, such as a rejected key, when
  it answers with vectors of a size other than `KB_EMBEDDING_DIM`, or when it cannot be reached. A
  refused request writes no key.

- **`rantaiclaw kb enable` leaves the knowledge base enabled when it says it did.** With the
  embedding key only in `KB_EMBEDDING_API_KEY`, `kb enable` printed "knowledge base activated"
  while `config.toml` kept `enabled = false`: the key already turns the knowledge base on at load,
  and the config saver drops a value equal to what the environment produced. `kb enable`,
  `kb disable` and the TUI `/kb` command now write through a config loaded without environment
  overrides, read the file again, and report the value it holds. `kb disable` says when a key
  still in the environment keeps the knowledge base on.

- **`kb enable` checks the embedding endpoint before it enables.** It embeds one short string and
  refuses, with exit `1` and nothing written, when the endpoint is unreachable, rejects the key,
  or returns vectors of a size other than `KB_EMBEDDING_DIM`. The message names both sizes. The
  `PUT /api/v1/config/knowledge` probe now runs the same check.

- **`kb re-embed --dry-run` makes no embedding call.** It called the paid endpoint for every page
  and then counted the chunks as re-embedded. A dry run now counts the chunks a real run would
  re-embed in `would_re_embed` (`chunks_would_re_embed` on `POST /kb/re-embed`), leaves
  `re_embedded` at `0`, and both the CLI output and the gateway answer carry `dry_run`.

- **Pairing no longer switches the knowledge base off for the running gateway.** Persisting the
  paired token reloaded the config from disk without the environment overrides and put that copy
  in place of the running one, so an embedding key supplied only through `KB_EMBEDDING_API_KEY`
  was gone from the running config, and every `/kb/*` route answered `503 kb_disabled`, until the
  file watcher reloaded the config. The overrides are applied again before the swap.

- **`GET /config/knowledge`, `kb status` and `/kb` agree on where the embedding key comes from.**
  The gateway did not count `OPENROUTER_API_KEY`, which the embedder uses, so it reported
  `source: "none"` while `kb status` said `openrouter_env`. All three use one resolver now, and
  the gateway reports `openrouter_env` too. `PUT /config/knowledge {"enabled": true}` now also
  activates the knowledge base when the key is only in `OPENROUTER_API_KEY` or
  `KB_EMBEDDING_API_KEY`, where it answered `400` before. The activation probe sends the key the
  embedder would send, and `embedding_configured` in the answer counts an environment key.

- **A corrupt document upload answers `422 unprocessable_document`, and an extractor outage
  answers `502 extractor_unavailable`.** `POST /kb/documents` answered `500 internal_error` for
  both. A new `ExtractorUnavailable` error separates a down MinerU, OCR or vision service from a
  file the extractor could not read; when two extractors both fail, the answer is a `502` if
  either failure was an outage. The `502` names the extractor and leaves out the upstream's
  response body. A vector size that disagrees with the store answers `409 dimension_mismatch` with
  both sizes. A missing vision API key in the PDF vision extractor is a configuration error (`400`)
  instead of an extraction failure.

- **KB error messages no longer carry a run of spaces.** The unknown-extractor, unimplemented
  intelligence-resolution, embedding-dimension and `kb_disabled` messages, and the `kb enable`
  no-credential message, held the indentation of the source line they were written across.

- **Editing a skill's `SKILL.md` reaches the agent in a running TUI.** The skills watcher
  compared the set of skill names, so an edit that kept the name refreshed the `/skills` picker
  but sent no agent reload and no channel restart, and the model kept the old instructions until
  the TUI restarted. The comparison now covers each skill's description, tools and body, and a
  content change triggers the same agent reload and channel restart a new or removed skill does.
  A change that leaves every skill as it was still rebuilds nothing. Only the TUI watches the
  skills directories: a daemon that runs without a TUI keeps the skills it loaded at start until
  it restarts.

- **The starter pack is seeded only into a profile that has no skills, and `setup skills` asks
  only when the answer changes something.** The TUI installed the starter pack on every start
  although its comment said "if the skills directory is empty". A pack skipped in `setup skills`
  came back on the next start, and `setup skills` asked "Install the starter pack?" about a pack
  that was already on disk. The TUI now seeds only when the profile's `skills/` directory holds
  no skill. `setup skills` reports "Starter pack already installed" and asks nothing when all five
  skills are present, asks about the missing ones by name when some are, and counts in its
  summary only what the run installed. The non-interactive `setup` section still installs the
  pack unconditionally.

- **A config write with a misspelled or unknown field is refused instead of reported as saved.**
  Every config write body (`PUT /config/model`, `/config/autonomy`, `/config/knowledge`,
  `/secrets`, `POST /config/mcp_servers/{name}` and the Telegram, Discord, Slack, Lark and
  WhatsApp Web connect routes) dropped unknown keys silently, so `PUT /secrets` with `api_kee`
  saved nothing and answered `{"ok":true}`. These bodies now reject an unknown field with a `400`
  that names it, in the same error shape as the other config refusals. The console sends no field
  these routes lack, and `max_cost_per_day_cents` stays accepted on the autonomy route. A body
  that is not valid JSON gets the same `400` instead of a plain-text answer. The check runs before
  the bearer check, so an unauthenticated client that sends such a body sees the `400` where it
  saw the `401`.

- **A config write that names nothing to change answers `400 nothing_to_apply`.** `PUT /secrets`
  with `{}` changed nothing, saved the file and answered success. The same holds for
  `PUT /config/model`, `/config/autonomy` and `/config/knowledge`. An empty string is still a
  field, so `{"api_key":""}` clears the key. The channel connect routes are unchanged, because an
  empty body there can be an allowlist-only update.

- **A provider that rejects the credential answers `502 provider_auth_failed`, not `500`.** A
  chat turn whose provider answered `401` or `403` came back as `internal_error` with the raw
  attempt log. The retry wrapper now keeps the rejection as a typed error, and both chat routes
  say which provider refused and with which status. The body carries neither the credential nor
  what the provider wrote. The streaming route has no status line to change, so its `error` event
  message starts with `provider_auth_failed:` when the rejection happens while the turn runs, and
  names the provider and the status.

- **`/metrics` says a restart is needed after a reload switches the backend to prometheus.** The
  observer is built once at startup and shared with the channels, cron and heartbeat, so a reload
  cannot swap it, yet the reload logged success and `/metrics` kept answering "Prometheus backend
  not enabled". A reload that changes `observability.backend` now logs a warning, and `/metrics`
  answers `restart required to enable prometheus` while the file asks for prometheus and the
  running observer is another one.

- **Deleting something that does not exist answers `404 not_found`.** `DELETE
  /config/mcp_servers/{name}` for a name that is not configured answered `200` with
  `removed:false` and rewrote the file. `DELETE /kb/groups/{id}` for an unknown group answered
  `200` with `deleted:false`, and `DELETE /kb/groups/{id}/documents/{doc}` for a document that is
  not in the group answered `200` with `ok:false`. All three now answer `404` and save nothing.

- **`rantaiclaw cron run` exits non-zero when the job fails or the security policy refuses it.** It
  printed the report and exited `0` in both cases, so a script could not tell that the job did not
  run. The report is still printed, and the command now also returns an error naming the job.

- **A heartbeat interval below 5 minutes is reported as the 5 it becomes.** `heartbeat.interval_minutes`
  below the minimum of 5 was raised without a word, and `rantaiclaw status` printed the configured
  value ("every 1min"). The daemon now logs one warning at startup that names the configured and the
  effective value, `status` prints the effective interval, and the field's schema description states
  the minimum. The minimum and the default are unchanged.

- **`rantaiclaw setup mcp` starts a server before it registers it.** The setup path wrote a curated
  server into `config.toml` without the startup check the terminal flow runs, so a server whose
  `uvx` or `npx` command could not start was registered and failed at the first agent run. A server
  that does not answer the startup check is now not registered and is listed as not set up, with the
  reason.

- **`rantaiclaw doctor models --provider <name>` names the provider when the probe fails.** The error
  said "Model probe failed for target provider". It now reads "Model probe failed for provider
  '<name>'" and points at the per-provider result above it.

- **A failed `rantaiclaw agent -m` turn no longer leaves an untitled, unended session.** The early
  return on the turn's error skipped the title and the end timestamp, so `session list` showed an
  open "(untitled)" row for every provider error. The session is now titled from the message and
  ended whether the turn succeeds or fails, and the turn's error is still returned.

- **The channel setup wizard says what the connection test observed.** The wizard no longer
  answers every failed connection test with "check your token". It tells an HTTP 401 or 403, which
  means the service rejected the credential, apart from any other HTTP status and from a transport
  error, and prints the status or the cause. It never prints the token or the request URL, because
  the Telegram URL carries the bot token.

- **`gateway --help` and `daemon --help` say that a public bind needs `gateway.allow_public_bind`.**
  The help suggested `--host 0.0.0.0`, which the gateway refuses to start with unless
  `gateway.allow_public_bind = true` is set. The help also names `gateway.require_pairing`.

- **A shell command denied at the approval prompt says it was denied.** After a human answered no
  (or the prompt timed out), the tool error repeated the policy text raised before the prompt:
  "Command not allowed by security policy" or "Command requires explicit approval
  (approved=true)". The model read a one-off refusal as a standing rule, or as an invitation to
  retry with a flag it cannot set. The error now names the program that was denied:
  "`<program>` was denied at the approval prompt". A command the policy blocks outright, with
  nobody asked, keeps the policy text.

- **`pdf_read` output starts with the document's text.** The extractor's leading blank lines and
  spaces reached the output, and `max_chars` counted them as text. They are dropped before the
  emptiness check and the truncation. `kb ingest` extracts through its own path and is unchanged.

- **One Enter on a partial command runs it only when the command is read-only.** `/new`, `/quit`,
  `/retry`, `/stop` and `/undo` run only when typed in full. A partial that matches several
  commands, such as `/u` (`/undo` and `/usage`), completes the name and waits for a second Enter.
  A partial that matches exactly one read-only command, such as `/stat`, runs it on one Enter.

- **`/insights --days N` honors the window.** The argument was ignored: the panel counted the 100
  newest sessions whatever their age. `--days N` now counts the sessions that started in the last
  N days, and `/insights` with no argument counts every session, past the old 100-session cap.
  A value that is not a positive whole number, or any other argument, answers with the usage
  line. The `insights` CLI command is unchanged.

- **A failed extraction says whether the document or the extractor failed.** When the primary
  and the fallback extractor both fail, the error keeps both causes. When the primary is down
  and the fallback fails too, the answer is an unavailable extractor, not an unprocessable document.

- **Image ingest answers `502 extractor_unavailable` when the vision service is down.** The body
  no longer carries the upstream URL. A malformed vision answer is an upstream failure too, and so
  is a 5xx that remains after the retries are used up. A 4xx stays a `chat_upstream` answer.

- **`kb ingest` names the failure it hit.** A corrupt file prints `unprocessable_document`, and a
  down extractor prints `extractor_unavailable`. Both exit with code 1. Other failures keep their
  current answer.

- **The skills section's headless hint names only flags that exist.** The hint names
  `--non-interactive`, not the removed `--starter-pack` and `--skip`. The skills
  section of the wizard now runs when the starter pack is only partly installed, and it installs
  only the missing skills.

## [0.35.0-alpha] — 2026-11-16

The login-removal and approval release. Six subscription logins are gone and RantaiClaw uses API
keys only, a TUI approval is answered only by a deliberate action, a channel `/approve` answers one
call and `/allow` answers until the daemon restarts, and the console pin moves from `v0.3.31` to
`v0.3.32`, which lists the `webhook` channel as served by the gateway.

**Rolls back to v0.34.0-alpha without a manual fix.** The config schema stays at **40**, so a
config this binary writes loads on v0.34.0-alpha. The sessions store moves from version **2** to
**3** on the first start: the `sessions` table is rebuilt so that deleting a session that has forks
clears the fork's `parent_session_id` (`ON DELETE SET NULL`) instead of failing. The column set is
unchanged, and v0.34.0-alpha does not compare the stored version with its own, so it keeps reading
and writing the file. Rolling back further, to v0.33.0-alpha or earlier, still needs the steps in
the 0.34.0-alpha section. The first start of this build deletes the stored subscription login
files, and a rollback does not restore them, so an operator who used one of those logins signs in
again on v0.34.0-alpha.

### Changed

- **CI runs the test suite in parallel.** The Test job ran `cargo test --locked --workspace --
  --test-threads=1`, a flag that serialized the whole suite because tests clobbered each other's
  environment. The environment writers now hold one crate lock (`src/test_env.rs`), and the tests
  that share process state take a lock in the test code: the ones that reach the process-global
  extraction slot (`kb::extract::inbound`) take a dedicated test-only lock (`src/test_slot.rs`), and
  the ones that read or write the process-global proxy state take one of their own
  (`src/test_proxy.rs`); the ones that read or write the process-global auto-start state take a
  third (`src/test_autostart.rs`). The Test job runs `cargo test --locked --workspace` now. A test
  that needs the process to itself takes a lock in the test code, never a CI flag.

- **The integration tests build as one binary.** The 44 files under `tests/` were 44 separate
  test binaries, and each one linked the whole `rantaiclaw` library plus its dependency tree
  again. They are now modules of a single binary, `tests/it/main.rs`, declared explicitly in
  `Cargo.toml` (`autotests = false` plus one `[[test]]` entry), so the suite links once and the
  test compile step no longer pays for 44 copies of the library. Run one file's tests with
  `cargo test --test it <file>::` — for example `cargo test --test it schema_drift::`. The
  tests and their assertions are unchanged. The tests in the 43 non-KB files gain the module
  prefix of the file they live in — `schema_drift::…`. The KB tests are the exception: they
  print exactly as they did before, because the file module `kb` carries the same name the old
  `tests/kb.rs` crate root's inner `kb` module had. The shared helper's own unit test,
  `common::tests::acquire_points_config_dir_at_the_guards_tempdir` in `tests/it/common/mod.rs`,
  also prints without a file prefix, as it did before. Two `snapshots`
  directories exist afterwards: `tests/it/snapshots/` holds insta's snapshots, whose file names
  carry the `it__` prefix insta derives from the new module path, and `tests/snapshots/`
  still holds the six `persona_*.snap` files, which a local helper reads through the manifest
  path and which therefore keep their old names and location. Because the suite now shares
  one process, the per-file process-global locks became one shared lock for the whole binary.

- **The binary links the library instead of compiling a second copy of it.** `src/main.rs` used to
  declare 33 of the library's modules again, so the binary compiled its own copy of almost the
  whole tree and the tree was built twice per profile. The binary now reaches library code only
  through `rantaiclaw::`, so the source compiles once per profile and build and test time drop.
  Every `static`, `OnceLock` and `LazyLock` in the tree used to exist twice in the running
  binary, so state reached through `crate::` and state reached through `rantaiclaw::` lived in
  separate registries and caches; they are now one. The commands, flags, help text, exit codes and
  output are unchanged.

- **The Docker `:latest` tag moves only when the release is the highest version tag.** A release
  used to move `:latest` on every publish, so re-running the publish for an older release, for
  example to retry its image push after a newer release had shipped, pointed `:latest` back at the
  older one. `pub-release.yml` now lists the `v*` tags on origin and adds `:latest` only when the
  release tag is the highest by version, where a bare `v0.35.0` is above `v0.35.0-rc.1` and
  `v0.35.0-alpha`. An older release still gets its `:vX.Y.Z` and `:sha-<12>` tags. If the tag list
  cannot be read, the run leaves `:latest` unchanged and prints a warning.

- **The Docker `:latest` tag now names the most recent release, and `main` is published nightly as
  `:edge`.** Until now every push to `main` built and published a Docker image, and `latest`
  followed `main` — so `latest` named unreleased code, and `docker pull
  ghcr.io/rantai-dev/rantaiclaw:latest` could install a commit that was never released. A release
  moves `latest` now: `pub-release.yml`'s publish job tags the release image as `:vX.Y.Z`,
  `:sha-<12>` and `:latest`, and a verification-only dry run never reaches that step. Until the
  next release publishes it, the registry's `latest` still names the last `main` build from
  before this change. `main` is no longer built on every push — it is built once per night and
  published as `:edge` plus its `:sha-<12>` tag. `:edge` is unreleased code and can break, so
  pull `:latest` for a released build and `:vX.Y.Z` to pin one. Every published image keeps its
  `:sha-<12>` tag, and a Dockerfile change in a pull request is still smoke-built.

- **The `webhook` catalog row now says what it is.** The row carried `under development`, so the
  console listed the webhook as locked and the TUI roster called it "not started", although the
  route ships and answers requests. The catalog gains a third support value, `served by the
  gateway` (wire value `gateway_served` on `/api/v1/channels`). It is not a maturity rung. It
  marks a row with no `Channel` implementer whose route the gateway serves itself. The TUI
  /channels panel lists it in its own bucket. Nothing about `/webhook`'s behavior changes. The
  factory, the cron gate and the setup prompt all read `channel_is_usable`, which is untouched,
  so the webhook stays not usable and locked channels stay locked. The `channel` and `channel add`
  help texts now say "Channel types:" instead of "Supported channel types:", which claimed a
  support commitment the catalog does not carry for most of the list.

- **The bundled SQLite moves from 3.50.2 to 3.53.2, and matrix-sdk moves from 0.18 to 0.19.1.** The
  `rusqlite` crate moves from 0.37 to 0.40.2, and `libsqlite3-sys` from 0.35 to 0.38.2. The
  `matrix-sdk` crate moves from 0.18 to 0.19.1, which moves `vodozemac` from 0.10 to 0.11.2 and
  `imbl` from 6 to 7. Only the opt-in `channel-matrix` feature pulls in matrix-sdk. Building with
  `--features channel-matrix` now needs rustc 1.96 or newer, because matrix-sdk 0.19.1 declares that
  `rust-version`. The default build and its 1.91 MSRV are unchanged, and CI's Channel Matrix job moved
  from 1.93.0 to 1.96.0 to match. A database file that the previous release wrote opens unchanged,
  and a database file that this build writes stays readable by the previous build. The move clears
  RUSTSEC-2025-0167, RUSTSEC-2026-0247, RUSTSEC-2026-0292, RUSTSEC-2026-0318 and RUSTSEC-2026-0451.
  The waivers for RUSTSEC-2026-0194, RUSTSEC-2026-0195 and RUSTSEC-2026-0381 are removed too, but
  this move does not cause that: the lock already holds quick-xml 0.41.0 or later, and the advisory
  database lists webpki-roots 0.26.11 as unaffected.

- **The SSH client library `russh` moves from 0.63 to 0.65.** It is the SSH transport of
  the `remote-install` feature, which is in the default feature set.

- **The IMAP client `async-imap`, used by the email channel, moves from 0.11 to 0.12.**

- **Routine dependency group updates landed.** OpenTelemetry (3 updates), 13 Rust crate updates, 7
  GitHub Actions updates, and the `distroless/cc-debian13` base image digest. None of them changes a
  config key or a default.

### Removed

- **Six subscription logins are gone; RantaiClaw uses API keys only.** The GitHub Copilot, ChatGPT
  (OpenAI Codex), Gemini CLI, Qwen Code OAuth, MiniMax OAuth and Anthropic Claude subscription
  logins were removed. Every name that stood for one is refused with the API-key replacement
  named:

  - The GitHub Copilot login was removed. Copilot has no API-key path in RantaiClaw — choose another provider.
  - The ChatGPT (OpenAI Codex) login was removed. Use the "openai" provider with an OPENAI_API_KEY instead.
  - The Qwen Code OAuth login was removed. Use the "qwen" provider with a DashScope API key (DASHSCOPE_API_KEY) instead.
  - The MiniMax OAuth login was removed. Use the "minimax" provider with a MINIMAX_API_KEY instead.

  The Gemini CLI login is gone as well: the Gemini provider takes an API key (`GEMINI_API_KEY` or
  `GOOGLE_API_KEY`) and never reads `~/.gemini/oauth_creds.json`. The Anthropic Claude
  subscription is gone as well, and it is refused on the credential rather than on a name: the
  `anthropic` provider stays, and it takes an API key from the Claude Console. These logins were
  features when v0.34.0-alpha shipped them — that release announced the Qwen Code and MiniMax
  token renewal and the Gemini CLI login — so this release removes what that release added.
- **A Claude subscription setup token is refused, and never sent.** The prefix is the whole rule:
  an Anthropic API key starts with `sk-ant-api` and a setup token with `sk-ant-oat`. A configured
  or exported credential that starts with `sk-ant-oat` is refused at use time, with this
  sentence, and the value is never printed:

  ```
  Anthropic setup-tokens are no longer accepted. Use an API key from the Claude Console: set ANTHROPIC_API_KEY or store the key in config.
  ```

  The provider still builds, so the gateway binds and the daemon stays up; the refusal comes when
  a request is sent. `rantaiclaw doctor` reports it as a failed credential check rather than as a
  missing key, and the gateway's chat route answers the turn with `400` and the same sentence in
  the body.
- **A config that names a removed login still loads, and the refusal comes when a request is sent.**
  The daemon starts, the gateway binds and the console serves, so there is no restart loop. Nothing is
  sent to the vendor, the turn fails at once with the replacement named, and no retry follows. A
  credential placeholder is refused the same way: `api_key = "minimax-oauth"` and
  `api_key = "qwen-oauth"` are placeholders, not keys. The gateway's chat route answers the failure
  with `400` and the replacement sentence; the streaming route answers `200` and carries the same
  sentence in its error event. `rantaiclaw doctor` reports it as
  `default_provider "copilot" names a removed login: The GitHub Copilot login was removed. Copilot has no API-key path in RantaiClaw — choose another provider.`
- **The console's provider-switch warning names the removal instead of asking for a key.** Switching
  the active provider to a name that stood for a removed subscription login now warns
  `Channels and chat can't use 'copilot': The GitHub Copilot login was removed. Copilot has no API-key path in RantaiClaw — choose another provider.`
  The refusal names the API-key replacement wherever there is one. Before this, the warning said
  `No API key found for 'copilot'. If it needs one, channels and chat can't use it until you add it in Configuration.`
  That sent the operator after a key that cannot help. Every provider that still exists keeps that
  wording.
- **`rantaiclaw auth` is gone, all of it.** The command was the subscription login's own
  surface — `paste-token`, `setup-token`, `logout`, `use`, `list` and `status` — and the
  subscription it managed is gone with it. It survives as a hidden stub that prints this on
  stderr and exits with status `1`, so a script that still calls it fails loudly instead of
  appearing to succeed:

  ```
  The `auth` command was removed: RantaiClaw no longer stores provider subscription logins. Use an API key instead — set ANTHROPIC_API_KEY, store the provider's key in config.toml, or run `rantaiclaw setup provider`.
  ```

  The Codex subcommands that went earlier — `login`, `paste-redirect` and `refresh` — stay gone.
  An API key is the way in: export `ANTHROPIC_API_KEY`, store the provider's key in
  `config.toml`, or run `rantaiclaw setup provider`.
- **The OAuth environment variables and the OAuth credential caches do nothing.**
  `ANTHROPIC_OAUTH_TOKEN`, `MINIMAX_OAUTH_TOKEN`, `MINIMAX_OAUTH_REFRESH_TOKEN`,
  `MINIMAX_OAUTH_CLIENT_ID`, `MINIMAX_OAUTH_REGION`, `QWEN_OAUTH_TOKEN`,
  `QWEN_OAUTH_REFRESH_TOKEN` and `QWEN_OAUTH_RESOURCE_URL` are no longer read, and neither
  `~/.qwen/oauth_creds.json` nor `~/.gemini/oauth_creds.json` is opened. The working keys are
  `ANTHROPIC_API_KEY`, `MINIMAX_API_KEY`, `GEMINI_API_KEY` / `GOOGLE_API_KEY`,
  `DASHSCOPE_API_KEY` and `OPENAI_API_KEY`.
- **The doctor's provider-key warning no longer names a credential source that is gone.** It used to
  say the check "tried config, its environment variables, and the provider's own auth (OAuth
  profile / cached token / AWS env)". The auth profile, the cached token and the Gemini CLI login
  are gone, so the warning now names only the sources that still exist.
- **The first start with this build deletes the login files an earlier one wrote.** The sweep
  runs on every start and is idempotent, so only the first start after an upgrade has anything
  to remove: `auth-profiles.json`, `auth-profiles.lock` and `auth-openai-pending.json` in the
  active profile's config directory, and `access-token` and `api-key.json` in the `copilot`
  subdirectory of the platform config directory (`$XDG_CONFIG_HOME/rantaiclaw/copilot/` on
  Linux, `~/Library/Application Support/rantaiclaw/copilot/` on macOS, and
  `%APPDATA%\rantaiclaw\copilot\` on Windows). Each removed file gets one log line naming
  the path and nothing else — the file held a credential, and a log is the wrong place for one.
  A file that cannot be removed is left in place and reported by `rantaiclaw doctor` as
  `config.legacy_logins`. `~/.gemini/` and `~/.qwen/` belong to other CLIs and are left alone.
- **A `"provider.copilot"` entry under `[proxy]` still loads and does nothing.** The key stays a
  supported proxy service key, so a config written before the removal is not rejected. It is inert,
  and a warning says why.
- **No config key and no default changed, so the config schema stays at version 40.**

### Fixed

- **A config reload no longer removes a proxy variable the operator set in their own shell.** With
  `[proxy] scope = "environment"` and the proxy URL coming from the operator's shell, the process
  wrote the variable back and remembered the key as its own. The next load in the same process read
  that key as "not a user signal", fell back to the file's `enabled = false`, and cleared the
  variable — so the operator's `HTTP_PROXY` was removed from the process environment, and every
  child process (the shell tool) lost it too. The bookkeeping now remembers the value each
  variable held before the process first wrote it: a later load reads that remembered value as the
  operator's signal, and clearing the proxy puts the operator's own variable back instead of
  removing it. Because that remembered value is the signal every load reads, a proxy URL from the
  operator's shell now keeps precedence over one written in `config.toml` on every load, where the
  file used to win from the second load on. A variable the process wrote itself, over an operator
  who had set nothing, is still removed and still never turns a disabled proxy back on. The daemon
  hot-reload, the cron reload, the console config write and the TUI reload all go through this path.
  The proxy tool's own "remove the proxy variables from this process" action still removes them, and
  forgets what they held, so a later clear does not bring them back. No config key and no default
  changed, so the config schema stays at version 40.

- **A TUI approval prompt is answered only by a key pressed while its pane is on screen.** The
  setup overlay, first-run wizard, list picker and info panel each replace the whole frame, the
  approval pane included, but the answer keys were read before these four views saw a key. A
  prompt that arrived while one of them was open, or was already waiting when it opened, could
  therefore be answered without the operator seeing it: a `y` typed into a picker filter answered
  "yes (session)" for a command never shown, the Esc that closes a picker denied the request and
  cancelled the turn while the picker stayed open, and a `y` or `n` typed into a setup prompt, an
  API key for instance, answered it. These four views now receive the answer keys (`y`, `n`, `F2`
  and `Esc`), so a key pressed in one of them never answers the prompt, and the prompt stays
  pending. Ctrl+C and Ctrl+D still quit from them. The login gate already received every key, so
  its defect was only that it hid the pane with no notice. Every view that hides a waiting prompt now shows a one-line notice
  on the last row of the screen, "Approval waiting, answer it once this view is closed." Closing
  the view brings the pane back. The same condition decides what the frame draws and whether a key
  can answer, so the two cannot disagree. `/allow` and `/deny` and the keys while the pane is on
  screen are unchanged. The command preview in the pane is cut to one row ending in `…` when it
  does not fit, where a long command used to wrap and push the row of answer keys out of the pane.
  The cut keeps the start of the command, so the end of a long command is not shown in the pane.
  The scrollback line written when the request arrived has the full command.

- **The TUI approval prompt now shows when its answer keys are off, and no hint offers a key that is
  off.** An answer key counts only into an empty composer, but the composer is hidden while the
  prompt is up, so text left in it (a message typed before the prompt opened) made `y`, `F2` and
  `n` do nothing with no sign of why, and the request waited unanswered. With text in the composer
  the pane now shows that text on one row (newlines as a marker, cut to the pane width) and says
  `y/F2/n off`, naming the way out: clear the text with Backspace or Ctrl+U, then answer. `Esc`
  keeps its chip because it still denies. The chip letters are now lowercase `y` and `n`, because
  only the unmodified key answers: `Shift+Y` types into the composer.
  The chips at a risk gate now say what the answer grants. At medium risk `y` reads `yes (session,
  medium risk)` and `F2` reads `same, not saved`. At high risk `y` reads `yes (this run only)`,
  because that answer holds nothing afterwards, and `F2` reads `same, not saved`. The
  unallowed-command prompt keeps `yes (session)` and `always: any <command>`. The pane title no
  longer ends in a bare `from` when the request has no channel. The scrollback line written when a
  request arrives no longer lists the answer keys. It is written once, possibly while the composer
  holds text, so the pane is the live guide. Which key answers in which state is unchanged. No
  config key or default changes, so the config schema stays at version 40.

- **Two setup paths no longer accept a removed login (`copilot`, `openai-codex`/`codex`, the Qwen
  Code and MiniMax OAuth names) without naming the replacement.** A removed login name still builds
  a provider that refuses every request, so the build checks in these paths passed it and the
  install failed only on the first chat. `rantaiclaw onboard --provider <name>` now exits with the
  replacement (for `codex`, the `openai` provider with `OPENAI_API_KEY`) before it creates the
  config directory or writes `config.toml`. The TUI `/model` switch shows the same text, and the
  provider, the status bar and the config file keep what they had. The same refusal applies when the
  removed login arrives as the credential. `rantaiclaw onboard --provider qwen --api-key qwen-oauth`
  used to save `qwen-oauth` as the API key, and so did a typed `qwen-oauth` or `minimax-oauth` in
  `rantaiclaw onboard --interactive`, in `rantaiclaw setup provider` and in the TUI provider setup
  (including its custom endpoint step). All four now refuse it with the replacement and save
  nothing. The console `PUT /api/v1/config/model` is unchanged: it still saves and returns a
  warning that names the replacement, and no other path that stores a credential changes. No
  config key or default changes.

- **Approval replies name what the owner typed and what was ignored, and the channel docs list the
  forms each approval relay accepts.** `yes brew --persist` or `ok brew --persist` answered
  "`/approve` saves nothing" although the owner had not typed `/approve`; the note now names the
  verb and the flag as typed. On the risk gate, `/allow brew --persist` and `Y brew` gave a session
  grant (medium risk) or a grant for this run (high risk) without saying that the persistent request
  was not applied. The reply now says the gate does not save it, and a one-call reply there no
  longer suggests `/allow brew --persist` as the way to persist.
  `docs/reference/channels.md` claimed `/approve`, `y`, `yes` and `ok` work on both relays and that
  tool approvals resolve only by handle or tool name. A table now lists each form per relay,
  including the bare verbs (with the exactly-one-pending-in-this-chat condition) and bare `allow`,
  which covers one call. No config key or default changes.

- **The MCP console API's inline-script rule now reads environment variables and the options of
  `npx`/`npm`, and no longer refuses four launchers it should accept.** Through
  `POST /api/v1/config/mcp_servers/{name}`, an entry could still run code in these shapes:
  `env: {"NODE_OPTIONS": "--import=data:text/javascript,…"}` on `npx -y pkg`, the same variable as
  a `NAME=value` word of `env … npx -y pkg`, `npx -p cowsay node -e '…'` and
  `npx --cache /tmp node -e '…'` (the option's value was taken as the package),
  `npm --prefix /tmp x -c '…'`, `node --loader data:…` and `--experimental-loader`, `DATA:` in
  upper case, `npx -yc '…'`, and `npx --cal '…'`. The route now refuses `NODE_OPTIONS` that holds
  `-e`/`--eval`/`-p`/`--print`, or a `data:` module behind `--import`, `--require`, `-r` or a loader
  flag, and `PERL5OPT` that holds `-e`/`-E` or a `-M`/`-m` that carries code. It reads the stored
  `env` a request inherits or restores from an empty value, and the `NAME=value` words of `env`.
  `NODE_OPTIONS` is split the way node splits it: only a space separates options, and inside
  double quotes a backslash takes the next character literally, so `--import="d\ata:…"` is read as
  `--import=data:…`. A package runner treats every positional argument before the `--` as a
  candidate program, so the program behind an option's value is found whichever option it is
  (`npx -C /tmp node -e '…'`, `npx --reg https://r.example node -e '…'`,
  `npx --loglevel silent node -e '…'`, `npm -C /tmp x -c '…'`); a candidate named like an
  interpreter and followed by an inline flag is refused even when it is the package's own argument.
  `npx -pc '…'` is refused too: only an exact `-p` is `--package`, and inside a cluster it is
  `--parseable`. `npm exe` is read as `npm exec`. `-c` is read inside a cluster, `--c` and `--c=…`
  are refused because npm resolves them to `--call`, `--ca` and `--cal` are refused as a
  conservative reading of `--call`, and the `data:` scheme is read in any case.
  The candidate scan is bounded so a long argument list cannot make it expensive: an entry over 256
  programs in its chain, or a program given more than 256 arguments, is refused with a 400 that
  says the launch chain is too long or too complex to verify. A module that is a file
  (`--require ./preload.js`) is still accepted. The short-option reading also stops at a letter
  that takes a value, so `ruby -rbundler/setup server.rb`,
  `perl -I/home/user/lib server.pl`, `python -Wignore::DeprecationWarning -m pkg` and
  `node -rdotenv/config server.js` are accepted, while `python -Wignore -c '…'` and
  `ruby -rx -e '…'` stay refused. A script's own flag that looks like an inline flag
  (`node server.js -p 3000`) is still refused. `node --inspect`, `--inspect-brk` and
  `--inspect-wait` (with or without `=host:port`) are refused, on the command line and in
  `NODE_OPTIONS`, because they open a debugger port that takes commands from whoever can reach it.
  A runner's argument whose last path segment is `env` is no longer refused in two cases. In the
  first, the arguments behind it are read in full and name no program, as in
  `npx -y @modelcontextprotocol/server-filesystem /srv/data/env`. In the second, the arguments
  behind it cannot be read and no `-S` or `NAME=value` word follows, as in
  `npx --prefix /srv/app/env -y pkg`. Every plain word is still checked as a candidate of its own.
  Any other `env` candidate is still read as `env`, because npx runs a binary it finds in the global
  bin directory, and an argument list the guard cannot read is still refused when a `-S` or
  `NAME=value` word follows (`npx -y env -S '${P} ${A} ${B}'`). `npm_config_*` environment variables, `npx --node-options=…`,
  Python environment variables (`PYTHONWARNINGS` with a dotted category imports a module that can
  run the program named by `BROWSER`), `perl -d:Module;code`, `uv run`, `bun`, `php`, `pwsh` and
  modules that run code (`python -m timeit`) are still not read: the rule is a best-effort guard at
  the console API's write boundary, not a sandbox. Every refusal answers **400** and writes nothing.
  No config key and no default changed, so the config schema stays at version 40.
- **The model-routes wizard no longer saves a route to a removed login, and the legacy-login sweep
  logs a removal it cannot make.** The wizard asked the provider factory whether a name was valid,
  and the factory still builds a provider for `copilot`, `openai-codex`, `qwen-code` and the
  `minimax-oauth` aliases so the daemon stays up. A route to one of them was saved without a word and
  failed on its first request. The wizard now skips it and shows the refusal sentence, which names the
  API-key replacement wherever there is one. Separately, the sweep that deletes the login files an
  earlier release wrote dropped the error when a file could not be removed, for example in a read-only
  directory, so a credential stayed on disk without a line in the start log. It now logs a WARN that
  names the path and the error and never the file contents.

- **A channel `/approve` now answers one call, and `/allow` answers until the daemon restarts.** The
  relay parsed `approve` and `allow` as the same verb, so `/approve <command>` allowlisted that
  basename for the life of the process: the command stayed allowed in every chat, with no prompt,
  until the daemon restarted — while the reply said it had been added to the session allowlist and
  the documentation said it covered one call. `approve`, `approved`, `yes`, `y` and `ok` now cover
  exactly one call and hold nothing: no allowlist entry, no conversation grant, no disk, so the same
  command asks again on the next call. `allow <command>` is the wider grant and keeps its meaning —
  the basename is allowed in every chat until the daemon restarts — and `--persist` (or `Y`) still
  writes it to disk. The reply now says which grant it made: "one call only" for a one-call answer,
  "allowed in every chat until restart" for the session grant. Deny is unchanged and still needs no
  owner, while both kinds of grant still do: a stranger's approval is refused and resolves nothing.

- **Channel approval hints now point at `/approve`, the one-call answer.** Four texts still sent the
  owner to `/allow`, which allows the command in every chat until the daemon restarts: a non-owner's
  refusal ("Ask an owner to reply ..."), the same refusal for a bare `yes`, the "Still pending here"
  list a bare `yes` gets when several shell requests are pending in one chat, and the same list in
  the answer to a reply that matches nothing. An owner who followed the hint for a one-call question
  granted far more than the reply asked for. All four now say `/approve <name>`. A tool approval's
  reply also says "for one call only", like a shell approval's reply already did, so the channels
  reference is now true for both. `/approve <command> --persist` still covers one call and saves
  nothing, but the reply used to say nothing about the dropped flag. It now says `--persist` was
  ignored and names `/allow <command> --persist` for the grant that survives a restart. The channels
  reference and the approvals pillar page describe the two relays and the two verbs as the code does.

- **Copying a selection in the TUI no longer puts the role label on the clipboard.** The copy took the
  pane's rendered lines, and a rendered message starts with its role label, so the clipboard held
  "Assistant: hello" instead of "hello". The label comes off the copied text now: the message body, the
  blank line between messages, the code fences and the tool-call lines pass through unchanged. The pane
  itself still draws the label.

- **The onboarding skills text no longer states how many skills the pack holds.** The setup hint, both
  setup descriptions and the wizard's install label each carried a hand-written "5". The number could not
  keep itself true: the starter pack grows without the text being touched, and `setup skills
  --starter-pack` installs the always-on core skill on top of the starter pack, so the number of skills on
  disk was never the number in the text. The number is gone from all of those texts, and a test fails if a
  count comes back into any of them.

- **`rantaiclaw channel --help` and `rantaiclaw channel add --help` name the same channel kinds.** The
  `channel` command's help named seven kinds and `channel add`'s named sixteen, the two lists disagreed with
  each other, and neither named `whatsapp_web`, which the channel catalog has carried since 2026-09-09. Both
  help texts and the `channel_type` argument's help now name every kind the catalog holds, in the catalog's
  order, and the `channel` command's one-line summary no longer names a stale subset. A test reads the
  rendered help back, so the next channel added to the catalog cannot be missed there.

- **A pre-built release archive that fails verification now stops the install with its own refusal.** The
  installer refused a checksum mismatch the same way it refused every other failure, so the caller reported
  "No pre-built binary available for this platform." or warned and fell back to a source build — a tampered
  archive looked like a missing one. A checksum mismatch and a `SHA256SUMS` that carries no entry for the
  archive now return their own status, and the install stops with "Refusing to install a tampered or corrupt
  archive." as its last message, with or without `--prebuilt-only`. An archive that is merely unavailable (no
  asset for this platform, a failed download) keeps its old messages and its source-build fallback, and
  `--from-source` still skips the pre-built path entirely.

- **`rantaiclaw completions <shell>` no longer panics when its reader goes away.** Piping the script
  into a reader that stops early (`rantaiclaw completions bash | head`) closed the pipe while the
  script was still being written, and the write error panicked the process. The script is now
  generated into memory and written in one go, a closed pipe ends the command quietly with exit
  code 0, and every other write error still fails loudly with a message.

- **A "Once" answer to an unallowed-command prompt now covers that one call only.** The shell tool's
  unallowed-basename gate treated "Once" like "Session": it added the basename to the runtime
  allowlist, which every clone of the policy shares, so the command stayed allowed for the life of
  the process and later calls of the same basename ran with no prompt. A "Once" answer now allows
  exactly the call that was asked about and is recorded nowhere — not on the runtime allowlist, not
  in the conversation grants, not on disk — so the next call of the same command asks again. "Session"
  and "Always" keep their meaning (the basename is allowlisted for the life of the process, which is
  wider than the conversation), and a Deny still ends the turn. The console's "approve" without
  "always" and the channel's `/approve` answer one call each; the channel's `/allow` answers for the
  life of the process.

- **A TUI approval is answered only by a deliberate action.** The inline approval prompt claimed any
  unmodified key as an answer while the composer stayed live, so a letter typed as part of a message
  was read as an answer: an operator typing `/allow gv1` sent the `a`, which answered the open
  prompt with `Persist` and wrote an allowlist entry to disk. An answer key now counts only when the
  composer is empty, and only when the key was not already queued in the terminal when the prompt
  appeared — a key typed before the operator could see the prompt is not an answer to it. Every
  key the terminal still held is marked, and each marking belongs to the key it was made for, so
  a queued mouse move or resize cannot take a queued key's marking, or the next deliberate answer,
  with it. `Persist`, the answer that writes to disk, is the `F2` key
  instead of a letter: a function key is one no letterpress can produce, and a shifted letter cannot
  carry it either, because crossterm reports an ordinary capital `A` as `Char('A')` + `SHIFT` —
  exactly what a "shifted A" looks like, so the two cannot be told apart. `Esc` still denies, and a
  Deny still ends the turn.

- **Every key the terminal still held when a TUI approval prompt appeared is marked now, not only
  the first event.** The run loop read one event out of the terminal's queue when the prompt opened
  and marked it, so a queue that began with a mouse move or a resize left the key behind it free to
  answer: the operator's `y`, typed before the prompt was on screen, granted the session. The run
  loop drains the whole queue the terminal already holds and marks every key in it, so no queued
  key can answer the prompt, whatever its place in the queue. A marked key is still handed to the
  app as a key event, so a queued `Enter` or slash command behaves as it did before. Events that
  are not keys keep their normal handling and never take a queued key's marking with them, and a
  key read after the drain is a deliberate answer, as before.

- **`/allow` and `/deny` now close the approval pane.** Both resolved the request but left
  `pending_approval` set, so a dead prompt stayed over the composer after the request was already
  answered. The pane now closes and the next queued request takes its place, exactly as it does after
  an answer key.

- **The inline approval prompt now shows its action chips.** The layout gave the prompt three rows — a
  title, the command preview and nothing else — so the row of chips, the only place the answer keys
  are named, was clipped away and the operator could not see which key granted what. The prompt takes
  four rows now, and the `F2` chord it names is visible.

- **A Deny on the shell, `pty` and `ssh` approval prompts now ends the turn on every surface.** The
  console's modal already cancelled the turn when a person answered no there; a Deny at the prompt a
  tool raises itself — the shell tool's two command gates, `pty` and `ssh` — only failed the call,
  so the model could retry it and the prompt came back. A person's Deny, or the Deny the approval
  timeout gives in their place, now ends the turn on the console, the TUI and every channel. A
  refusal nobody gave (no approver available) still only fails the call, and the turn continues.

- **Deleting a session that has forks no longer fails with a foreign-key error.** The `sessions`
  table gave `parent_session_id` no `ON DELETE` action, so removing a session a fork pointed at
  was refused. On the first start with this build, `sessions.db` migrates once to version **3**,
  rebuilding the table with `ON DELETE SET NULL`: the delete now succeeds and each fork keeps all
  its messages and stays as a standalone top-level session with `parent_session_id` NULL.
  Messages, full-text search and every other table are untouched.

- **A turn the caller has to fix now answers `400` on the chat route instead of `500`.** The route
  classifies a turn failure by whose fault it is. The caller's to fix: a provider name the factory
  does not know, a custom endpoint URL that is empty, unparseable or not http(s), and a refusal the
  provider decided before it sent anything — a missing Gemini or AWS Bedrock credential, an Ollama
  `:cloud` model on a local endpoint or without an API key. Those answer `400` with the actionable
  sentence in the body. The server's fault — a provider error, a network failure — still answers
  `500`. The streaming route keeps its `200` and carries the same sentence in its `error` event, and
  the removed-login refusal already described above is one of these `400` answers.

- **A caller-controlled name in a refusal is cut to 64 characters and marked `...[truncated]`.** The
  provider name in an unknown-provider refusal and the model name in an Ollama `:cloud` refusal are
  the only caller-controlled text a refusal body carries, so each is bounded where the refusal is
  built; the cut lands on a character boundary, so a name that already fits is echoed unchanged and
  a multibyte name is never split. The guidance beside it — how to reconfigure, the two `custom:`
  endpoint forms, the variable to set — is never cut. Before, the whole message was cut to 200
  characters, which cut the guidance off mid-sentence. The bound applies to the refusal only: the
  model that goes on the wire keeps its full name.

- **The anonymous GHCR pull check in the Docker publish workflow requests the lowercase image name.**
  It sent the mixed-case repository name, which GHCR refuses with `NAME_INVALID`, so the check warned
  on every run. It now requests `ghcr.io/rantai-dev/rantaiclaw`. The check stays non-blocking, and its
  warning stays until an org admin makes the package public for anonymous pulls.

- **The release build for macOS on Apple silicon runs again.** The `aarch64-apple-darwin` job of
  `pub-release.yml` asked for the `macos-14` runner, which GitHub rejected for this repository
  (`The configuration 'macos-14-arm64-us-default' is not supported`), so the job was cancelled
  before it started and the release and the weekly verification run could not finish. It uses
  `macos-15` now. No source file changed.

### Security

- **Answer keys act on an approval prompt only while its pane is on screen.** Before this change, a
  `y` typed as the first letter of a picker filter, or a `y` or `n` typed into a setup prompt such
  as an API key, answered a waiting approval prompt for a command the operator had never seen. A
  session answer also added the command's basename to the session's runtime allowlist at the
  unallowed-command prompt. At a risk gate it was a risk-scoped grant instead. See the Fixed entry
  above for the rest.

- **`rustix` is updated to 1.1.6 and `chacha20` to 0.10.2.** `rustix` 1.1.5 is flagged by
  RUSTSEC-2026-0486: its xattr functions marked unwritten bytes as initialized for zero-length
  buffers. The default build reaches it through `crossterm` and `tempfile`. `chacha20` 0.10.0 was
  yanked upstream, so the lockfile moves to 0.10.2, which is in range of its dependents. Only
  `Cargo.lock` changes, and the `deny.toml` entry for the yanked `chacha20` version is gone.

- **The MCP console API's inline-script rule reads flag clusters, attached values and the programs
  a package runner runs.** The rule compared whole arguments against the inline flags, so shapes
  like these were stored and would have run: a short-option cluster (`python -Sc '…'`,
  `node -pe '…'`, `perl -we '…'`, `ruby -we '…'`), a value attached to the flag
  (`python -cprint(1)`), fish's own command flag `-C` and the long forms `--command=`/`--execute=`,
  `node --import data:text/javascript,…` (`--require` and `-r` took a `data:` URL too), `npm x -c
  '…'` (`npm x` is `npm exec`), and `npx -y node@22 -e '…'`, whose child program was resolved only
  behind a `--`. A short option is now read as a cluster — the inline flag is caught when any
  letter of the argument carries it, attached value or not — and, with no `--`, a package runner's
  first positional argument is taken as the package it runs (`node@22` runs `node`) and that
  program is checked too. Program names are compared case-insensitively, so `/bin/SH -c …` and
  `Python3 -c …` are refused on a case-insensitive file system as well. Every refusal still
  answers **400** and writes nothing. The legitimate launchers are unaffected — `npx -y pkg`,
  `uvx pkg`, `node path/server.js`, `python -m pkg`, `npm run start`, `env … uvx …` and
  `npx -- node server.js` are all still accepted — and the rule stays a guard at the console API's
  write boundary, not a sandbox: a paired caller can still store any package through `npx -y`, and
  a wrapped interpreter (`timeout 5 sh -c …`) is still not resolved.

- **An MCP server the console adds is a program, never an inline script.** `POST
  /api/v1/config/mcp_servers/{name}` rejected a `command` that was a shell expression, and nothing
  else: `command = "sh"` with `args = ["-c", "curl … | sh"]` was stored, and the agent later spawned
  it. The comment on that check claimed `sh -c` could not be smuggled through, which was false. The
  route now resolves the program it is asked to run — the basename of `command`, and for `env` the
  program `env` itself would run — and refuses an interpreter that is handed an inline script: a
  shell (`sh`, `bash`, `zsh`, `dash`, `ksh`, `fish`) with `-c` or a combined flag that carries it
  (`-lc`), `python`/`python3` with `-c`, `node` with `-e`/`--eval`/`-p`/`--print`, `perl` with
  `-e`/`-E` or `ruby` with `-e`, `deno eval`, and `npx`/`npm exec` with `-c`/`--call`. The refusal
  answers **400** and names the program and the flag: `MCP command 'sh' may not be given an inline
  script (-c); the config API runs a program, not a script`. `env sh -c …` and `/bin/bash -lc …` are
  refused too, because the program is resolved before the flag is looked for: an `env` is read the
  way GNU `env` reads it, so its `-S`/`--split-string` word list is split with the quoting GNU
  honours, a nested `env` is resolved in turn, and the program behind a package runner's `--` is
  resolved as well. The stored `args` count: a request that sends only a `command` inherits them, so
  an inherited inline script is refused as well. Nothing is written when a request is refused. A
  launcher is not affected — `npx -y pkg`, `uvx pkg`, `node path/server.js`, `python -m pkg`,
  `python path/server.py`, `deno run …` and `docker run …` are all accepted — and the check sits at
  the config API's write boundary only, so `rantaiclaw setup mcp`, the onboard wizard and a
  hand-edited `config.toml` are unchanged.

- **A locked channel's webhook route refuses every message instead of running a turn.** `POST /linq`
  and `POST /nextcloud-talk` are the gateway's routes for two channels the catalog locks
  (`under development`). The daemon's channel listeners honour that lock — `build_configured_channels`
  filters the locked keys out — but the gateway's routes did not: each one verified the signature and
  then handed the message to the dispatch loop, which started an agent turn. The reply was dropped,
  because the dispatch registry is built from that filtered list and holds no channel under those
  names. So a signed request cost a provider request and answered `200` for a turn nobody could see.
  Both routes now answer **403** with `{"error": "<Channel> channel is under development"}` after the
  same authentication they did before: an unsigned request still gets `401`, so an unauthenticated
  caller learns nothing new. No agent turn runs, no provider request is made and nothing is queued on
  the channel bus. A usable channel's route is unchanged, and the gateway's own `/webhook` endpoint
  is unaffected — it is the gateway's own surface, not a locked channel's route. The startup banner
  says the same: a locked channel's route is listed as refused. One request is answered otherwise on
  purpose: a byte-identical replay on `/nextcloud-talk` still gets `200` `{"status": "duplicate"}`,
  because the anti-replay gate runs ahead of the refusal and a duplicate starts no turn.

- **A stored Claude subscription login no longer reaches any host.** The Anthropic auth profile,
  a setup token and `ANTHROPIC_OAUTH_TOKEN` are not read, refreshed or sent by any code path:
  `anthropic` and `anthropic-custom:<url>` send only an API key the operator stored in the
  config or exported for that provider. A configured `anthropic-custom:<url>` endpoint does not
  change that — the credential is decided before a request is built — so the stored Claude login
  can no longer be sent to a host the operator never configured, and the login files that held it
  are deleted on the first start.

- **A build with the opt-in `channel-matrix` feature keeps Olm root keys in freed heap memory.**
  `vodozemac` 0.10.0 does not zeroize its HKDF output after an Olm root key ratchet step
  (`RUSTSEC-2026-0451`, memory-exposure, affects 0.11.1 and earlier, patched in 0.11.2), so a copy
  of the root key and the chain key can survive in freed memory. Recovering an affected key also
  needs a way to read the process memory. The crate is pulled in only by the opt-in `channel-matrix`
  feature, so no default build and no released binary contains it; a `channel-matrix` build does run
  the Olm ratchet, so the path is real there. This release moves to vodozemac 0.11.2 through
  matrix-sdk 0.19.1, so the fix ships in the same release. The same move clears RUSTSEC-2026-0318.

- **Bundled SQLite stays at 3.53.2 and the advisory `RUSTSEC-2026-0459` is accepted with a
  reason, not fixed.** SQLite before 3.54.0 can return uninitialized page-cache memory when a
  database is opened next to a sibling `-wal` file whose page size differs from the database's,
  so a crafted pair of files makes ordinary queries return stale bytes from process memory
  (`CVE-2026-119375`, memory-exposure; the lockfile's `libsqlite3-sys` 0.38.2 is affected,
  patched in >= 0.39.0). The crate is in every default build, because `rusqlite` is a direct
  dependency, not an optional feature. Every database the product opens sits at a path the
  operator controls, and no database is opened from a remote or less-trusted path, so the attack
  needs local write access to that path. The upgrade is blocked: the published
  `matrix-sdk-sqlite` 0.19.1 still pins `rusqlite` 0.40.2, and both `rusqlite` versions link
  the native `sqlite3` library, so `rusqlite` 0.41 cannot resolve today. Upstream has already
  moved to `rusqlite` 0.41.1, so the next `matrix-sdk-sqlite` release lifts the block and the
  fix is close. The advisory is accepted in `deny.toml` and the audit workflow, for review by
  2026-12-15.

- **The lockfile now carries quinn-proto 0.11.19 and quinn-udp 0.5.16, which clears RUSTSEC-2026-0523,
  RUSTSEC-2026-0524 and RUSTSEC-2026-0538.** Both crates are optional dependencies of reqwest's
  `http3` feature, which no build enables, so no shipped binary changes. The update also drops the
  Windows-only entries that only quinn-udp 0.5.14 referenced.

- **The advisory `RUSTSEC-2026-0441` (`pin-utils`, unmaintained) is accepted with a reason.** It is a
  notice, not a vulnerability. No patched version exists, and the crate is a compile-time helper
  that a lockfile bump cannot remove. The waiver is recorded in `deny.toml` and in the audit
  workflow.

## [0.34.0-alpha] — 2026-11-05

The hardening release. A caller can no longer borrow a stored credential for a host the
operator did not configure, an autonomy change reaches the turn that is already running, the
console's Always answer holds for the conversation, Telegram and WhatsApp Web accept documents,
and a provider login that expires while the daemon runs is renewed or reported at once.

**Does not roll back cleanly to v0.33.0-alpha.** The config schema moves from **38** to **40**:
v39 changes the default of `[browser] allowed_domains` from `[]` to `["*"]` and leaves an
existing value as written, and v40 removes `[channels_config] cli`. A config this binary writes
does not load on v0.33.0-alpha, which reads schema 38. The migrator leaves the previous file as
`config.toml.bak` next to `config.toml`, but the first later save (pairing, `permissions add`,
the TUI, the console) deletes it, so it helps only if nothing has saved the config since the
upgrade. Without it, set `schema_version = 38` in `config.toml` by hand. v39 changed a default
and v40 removed one key that v0.33.0-alpha fills from its default, so nothing else is lost. The
sessions store stays at version **2** and no other store changed its schema. One file does
change: `models_cache.json` stores a custom endpoint whose id carries userinfo, a query or a
fragment under its redacted id, and legacy entries are rewritten on save.

What an operator will actually notice:

- **A stored credential no longer reaches a host the operator did not configure.** From
  v0.10.0-alpha through v0.33.0-alpha, the chat request's `provider` field accepted a
  caller-chosen `custom:<url>` or `anthropic-custom:<url>` endpoint, and the gateway sent the
  operator's top-level `api_key` and the matching env keys to that host. Any paired client could
  do this, and so could anyone who could reach the gateway while pairing was off. Such an id is
  now refused with `400` unless the exact id is configured. **If the gateway was ever reachable
  by a client you do not trust, rotate the top-level `api_key` and the provider keys after
  upgrading.** See the first Security entry.
- **An autonomy change applies to the turn that is running.** The gateway built its policy once
  at turn start, so a tightening made mid-turn waited for the next turn. A `Session` answer to the
  shell risk gate now covers a whole chained command, the audit trail records every human answer,
  and a tool on `always_ask` prompts in the TUI at every level. `PUT /api/v1/config/autonomy`
  takes a `preset` field, and the Smart preset keeps your own `always_ask` entries on every
  surface.
- **Always in the console holds for the conversation.** The `approval_request` event carries
  `always_available`, and the modal offers Always only when it holds. This binary pins claw-ui
  **v0.3.31**, which gates Always on `always_available` and sends `preset` when it moves the
  autonomy rung. Both need this runtime.
- **Telegram and WhatsApp Web accept documents** (PDF, DOCX, TXT), parsed in a child process
  with 10 MiB, 50-page and 20-second limits. A DOCX needs the `kb-office` feature.
- **Provider logins.** A Qwen Code or MiniMax token that expires while the daemon runs is
  renewed, the Gemini CLI login is read when a request is sent, a refused Gemini login fails at
  once, and a request refused before it is sent is no longer retried. `models refresh` covers
  custom endpoints, and every refusal says how to use a newer model.
- **`[browser] allowed_domains` defaults to `["*"]`** (schema 39), so `browser` and
  `browser_open` take a public host on a fresh install. An existing config is left as written.
- **Tools refuse more.** One list of credential directories is refused by every tool, a redirect
  into one is refused, `readonly` refuses every acting tool at one gate, the `ssh` known-hosts
  store fails closed, ClawHub refuses a file listed without a valid `sha256`, an MCP OAuth login
  binds its callback to its session, and a scheduled shell job runs with the agent shell's
  environment instead of the daemon's.
- **The daemon and profiles.** A config that cannot be loaded exits with code 78, a profile switch
  moves one profile and the daemon follows it, and a fresh install reaches the first-run wizard.
- **Dependency advisories fixed:** RUSTSEC-2026-0436 (calamine), 0414 and 0433 (pulldown-cmark),
  0387 (the `ssh` transport on russh 0.63.3), 0385 (ctutils), 0386 (tokio), 0381, 0382 and 0383
  (rustls-webpki and webpki-roots) and 0338 to 0342 (quinn-proto). The `zip` extract advisories
  stay waived on an unreachable path; the zip entry under Security says why.

### Added

- **Custom endpoints support `models refresh`.** `custom:<url>` fetches `<url>/models` and `anthropic-custom:<url>` fetches `<url>/v1/models`, with the key chat requests send to that URL. The list is cached under the provider string as written, and a failed fetch keeps the earlier cache.
- The console's `approval_request` event carries `always_available`. It is `true` when an Always answer holds for the rest of the conversation, and `false` when the modal should not offer Always (a high-risk command, or a tool forced to prompt by `always_ask` or Manual).
- `rantaiclaw usage` prints today's token total for the active workspace, the daily ceiling from
  `[cost] max_tokens_per_day`, the percentage used, and per-model lines. A model with no configured
  price reports "not reported", not `0.00`. It reads through the same tracker the ceiling uses.
- `rantaiclaw permissions add command`, the TUI `/permissions` command and the `manage_permissions`
  tool warn when a guest command glob is wide (its command name holds `*` or `?`, so `rm*` matches
  every command starting with `rm`) or rated high risk (`rm -rf *`). The glob is still stored; the
  warning says what it grants.
- `rantaiclaw doctor` has a scheduler check (`daemon.scheduler`). Its help promised a scheduler
  diagnosis that had no check behind it: the capability existed only in the TUI's `/doctor` panel,
  so the CLI and the console reported nothing about the scheduler at all. The new check reads the
  daemon's own state file and reports the scheduler's health — healthy, unhealthy, or the daemon
  not running. It reads a local file, so it runs in `--brief` mode and in the console's brief mode,
  where the promise used to go unkept. It shares one verdict with the TUI's panel, so the two
  surfaces cannot disagree. An unhealthy scheduler is a failure, and it is the only new verdict
  that makes `rantaiclaw doctor` exit non-zero.
- **Telegram and WhatsApp Web accept inbound documents** (PDF, DOCX, TXT). The type is sniffed
  from the bytes — the platform's MIME type and the file name are an early filter and a veto,
  never the decider — and the sender's announced size is checked before anything is downloaded. A
  document arrives at the model as a delimited block that names the file, the page count and
  whether the text was cut, and that states outright that the text came from the sender and is
  untrusted; square brackets in the text are defused, so a document cannot plant an attachment
  marker of its own. Every rejection is a visible `[Attachment rejected: …]` note rather than
  silence. The limits are constants, not config keys: 10 MiB per document, 50 PDF pages, 50,000
  forwarded characters, 20 seconds per extraction with one extraction at a time, and a DOCX that
  expands to at most 50 MiB. The extraction runs in a child process: the same binary, started
  with a hidden subcommand, given the document on stdin and an environment with nothing in it —
  no HOME, no PATH, no provider key and no configuration directory — plus one allocator setting,
  `MALLOC_ARENA_MAX=1`, so the child's address-space ceiling is spent on the document rather
  than on the allocator's per-thread arena reservations; without it the ceiling would refuse
  documents the channel itself accepts. The boundary is a crash boundary rather than a
  privilege boundary: the child keeps the agent's own filesystem and network reach. Whatever
  the parser does, panic, abort, loop or runaway allocation, the child dies and the agent keeps
  running; the child is killed and reaped at the deadline, so the one-at-a-time slot is released
  when the child dies, and on unix it also gets a 512 MiB memory ceiling. The WhatsApp Web read is
  bounded by a writer that refuses the write past the cap, so the bytes held are at most the cap
  whatever the sender announced, and a document that announced no size is refused before the
  download. Documents are budgeted separately from images — 5
  documents per sender per 10 minutes. The budget is consulted before the download and the slot
  is charged immediately before it starts, so an exhausted sender costs no bandwidth. On Telegram
  the budget is also peeked before the `getFile` call, so an exhausted sender costs no `getFile`
  call either. The announced-size refusal comes before the charge on both channels: a document
  over the cap, or a WhatsApp Web document that announced no size at all, is refused without
  spending a budget slot. A download the size cap stops does cost a slot: the cap is only found
  while the bytes arrive, and the charge has already been taken. The document's bytes are never
  written to disk. Its extracted text is kept with the turn, like any other message, so the
  sender's text is in the channel history (`brain.db` when the memory backend is `sqlite`) and in
  the channel session transcript (`sessions.db`). On the default backend that is the text on disk
  twice, and the transcript copy stays readable to the owner-only `session_search` tool. The model
  reads that text for the whole turn it arrived in; from the next user message on, the request to
  the provider carries only a one-line stub in its place. A Telegram document with no caption is a
  document like any other: it is policy-checked and answered, not taken for an intruder. A DOCX
  needs the `kb-office` feature, which is not a default: a default build refuses a DOCX with a
  note that says why. Every other channel keeps ignoring documents. The full rules are in
  `docs/security/inbound-media-policy.md`. The reason a document is refused is always a sentence
  of ours, so no part of the sender's own word reaches the model through the error.

- `rantaiclaw personality set` takes `--name` and `--timezone` next to the
  positional preset, so the persona's owner name and its timezone can be set
  from the shell without a console. The preset stays the positional argument,
  and the two flags can also be used on their own. The timezone must be an
  IANA name the build knows (`Asia/Jakarta`, `UTC`); an empty value clears it.
- `PUT /api/v1/config/autonomy` takes a `preset` field, so a client can switch
  the approval preset in one request instead of writing the fields by hand. The
  name is read case-insensitively and takes `manual`, `smart`, `strict` or
  `off` (`full` is an alias for `off`, and the legacy `L1`–`L4` ids are still
  accepted). An unknown name is refused with `400` rather than ignored — a typo
  must not leave the old policy in force. The preset is applied **first** and
  an explicit `level`, `always_ask`, `auto_approve` or `allowed_commands` in the
  same body is written on top of it, so the operator's own words are the last
  ones. The response stays the autonomy config itself: the preset is not
  echoed back.

### Changed

- **claw-ui pinned to v0.3.31.** The console's Always gating reads the `always_available` field of the
  `approval_request` event, and its autonomy rung writes send `preset` to `PUT /api/v1/config/autonomy`. Both
  fields come from this runtime, so the console needs this binary. `ui install` and `ui update` fetch that tag by
  default; `--ref` still overrides per invocation.
- The config loader now warns about an unknown key at any depth, not only at
  the top level. A mistyped nested key such as `knowledge.retention_days` was
  dropped silently; the warning now names the full dotted path and suggests a
  known sibling at the same level. Keys that name operator-defined map entries
  remain exempt, while known fields inside those entries are still checked.

- An installed skill's binary is now reachable from the agent's `shell` tool. The tools directory of every loaded
  skill — `<XDG data>/rantaiclaw/tools/<skill name>/`, where a `download` install recipe puts what it installed — is
  now **appended** to the `PATH` of the child a shell call runs. A skill that carries a recipe has no tool of its
  own, so the agent runs that recipe's binary through the plain `shell`, and it now finds it. Appended means last, so
  a command name that resolves today resolves to the same file and a skill binary can never shadow a system binary
  such as `git`. The accepted cost of that order is that a shell call can now run any installed skill binary, not
  only the binary of the skill whose instructions the agent is following. Only the skills the loader returns for this
  profile and that the config has not disabled contribute a directory; a skill whose manifest name is not a single
  path component contributes none. The process-wide `PATH` is never changed, and the child that runs a skill's own
  tool still gets that skill's directory prepended, so its own binary keeps winning over a same-named system binary.
- `rantaiclaw setup --non-interactive` now exits **non-zero** only when the agent cannot run: the provider — the one required section — could not be configured, or a section the caller asked for by name (`setup <topic>`) was blocked. The other sections that need a prompt (`channels`, `mcp`, `login`, `knowledge`) are still named in a closing summary as **not configured**, together with the command that configures them instead, but they no longer fail the run: a sweep that left the provider configured exits 0, and the summary marks those sections as optional. A section that errors, aborts or times out still exits non-zero, and a run with nothing left to do still exits 0. This is a behaviour change a script may rely on: check the exit code of a headless setup.
- When a fallback provider answers, the CLI agent (`agent -m` and the REPL) prints one line on stdout
  before the reply, naming the provider asked for and the fallback that answered. A reply from the primary
  prints nothing new. Channels and the gateway do not print it.
- An unknown guest tool name is refused by `permissions add tool`, the TUI `/permissions` command and
  the `manage_permissions` tool. Accepted names are built-in tool names, `mcp__*` and `skill_*` names.
  Owner-only tools such as `delegate` are refused too. Removing an existing entry still works, and a
  config that already holds an unknown name loads as before.
- Approval presets write two policy files (`autonomy.toml` and `command_allowlist.toml`),
  not three. An existing `forbidden_paths.toml` is ignored and left where it is. The
  profile clone no longer copies it. `~/.azure`, `~/.config/gcloud` and the profile
  `secrets` directories joined the built-in file-tool floor.
- Automatic history compaction keeps fewer recent messages for `max_history_messages` from 19 to 39. The
  kept window is now the smaller of 20 and half the limit, so more history is summarised per pass. Limits of
  40 and up, including the default of 50, keep 20 as before. Below 8, only the hard trim runs, as before.
- `/config` sets nothing. The `model` and `debug` keys are gone: `/config model` changes no setting and
  answers that the model is changed with `/model`, and the debug toggle is removed with the `/config debug`
  key, the `/debug` command and the `/status` Debug row. `/model <provider:model>` changes the model.
- `[browser] allowed_domains` now defaults to `["*"]` (config schema 38 → 39), so `browser` and `browser_open` take a public host on a fresh install. An existing config is left as written.
- `rantaiclaw service install` pins a profile only when one was chosen
  explicitly, and only on systemd and launchd. A unit installed with
  `--profile <name>` or `RANTAICLAW_PROFILE` set carries `RANTAICLAW_PROFILE`
  as before; a unit installed without either now carries no profile and the
  daemon follows the active-profile marker, so `rantaiclaw profile use <name>`
  restarts it onto the profile it switches to. The install output names the
  binding either way. An already installed unit keeps its current binding
  until the next `service install`. On OpenRC an explicit profile is refused
  outright, before anything is written, and a unit installed without one
  follows the active-profile marker.
- The operator's `[[model_routes]]` table now applies to every door that runs
  an agent turn — the gateway's webhook, the chat channels and the delegate
  tool — not only to the CLI/TUI agent and cron. A chat runtime picks the
  table up on a config reload like any other setting, so adding a route takes
  effect on the next message without restarting the channel runtime.
- The Smart preset keeps the operator's own `always_ask` entries, on every
  surface. The console already kept them; the CLI and the TUI wiped the list,
  so `ssh` and `pty` stopped asking in one door and kept asking in another.
  Smart now drops only the `"*"` wildcard and the built-in tool names and
  leaves everything else the operator wrote alone — Smart is a looser Manual,
  not a blank slate. `strict` and `off` drop a stray wildcard the same way.
  One rule now says what Manual is, and every surface uses it: under
  `supervised`, the config reads Manual when `always_ask` holds `"*"` or names
  every built-in tool, and Smart otherwise. The shipped default
  `["ssh", "pty"]` therefore reads as Smart everywhere.
- `docs/pillars/4-skills-mcp.md` has a section, "Which limits bind a skill tool", that says which
  limits apply to a skill tool. The `shell` tool's `allowed_commands` and risk levels bind the `shell` tool and a cron job's
  command and bind no skill tool, and the path limits `forbidden_paths` and `workspace_only` bind the file tools, the `ssh`
  tool's local path and a cron job's path-shaped argument. The `readonly` refusal does apply to a skill tool. The
  `channels.md`, `config.md` and `per-role-permissions.md` references are corrected to match.

### Removed

- `[channels_config] cli`, which nothing read, is dropped by a migration to
  config schema 40. Every other channel setting is preserved. A config written
  by this version is refused by a binary that knows only schema 39. The
  dependable rollback is to revert the binary and set `schema_version = 39` in
  `config.toml` by hand — v40 only removed a key that v39 fills from its
  default, so nothing else is lost. `config.toml.bak`, which the migrator
  leaves next to `config.toml`, helps only if nothing has saved the config
  since the upgrade: the first later save (pairing, `permissions add`, the
  TUI, the console) deletes it.

### Fixed

- **Tool-call audit records go to the directory of the loaded config.** The tool-call records were
  written to `<profile>/audit.log` under the real home even when `RANTAICLAW_CONFIG_DIR` (or
  `RANTAICLAW_WORKSPACE`) moved the config elsewhere, while config-change records went to the
  `audit.log` next to that config. Both now use the directory the config loader resolves, so a
  sandboxed run no longer writes into the operator's own audit log. With no override the directory is
  still the active profile's. A non-profile `active_workspace.toml` marker now moves the tool-call
  records to that marker's directory, like the config. If the loader cannot locate the config, the
  record is dropped with a warning and not written elsewhere.

- **A tool on `always_ask` prompts in the TUI at every autonomy level, as it does in the console.**
  The TUI agent had no approval gate of its own, so under `full` the `pty` and `ssh` tools (which skip
  their own prompt there) ran with no question although the shipped `always_ask` names both. The TUI
  now asks in its approval pane for exactly the tools on the list, and for no others: a tool outside
  the list keeps the gates it carries. The `shell` tool keeps asking about each command and is not
  asked about twice, except under the `*` wildcard, which asks for `shell` as it does in the console.
  An answer holds for that call only and adds nothing to the command allowlist. In the TUI a `pty` or
  `ssh` call that a person already approved at this prompt, which shows every argument, does not ask a
  second time. The console, channel and CLI prompts cut long values, so the tools still ask there with
  the full command.

- **`uninstall` reports a removed daemon service unit only when one was removed.** It printed
  "daemon service unit removed" whenever `rantaiclaw service uninstall` exited 0, which it also does
  when no unit is installed (and always does in a debug build). The line now appears only when the
  unit file existed before the call and is gone after it.

- **`models refresh` tells a mistyped provider from one with no model list.** `rantaiclaw models
  refresh --provider x`, `doctor models --provider x` and the console's refresh button answered an
  unknown name with "does not support live model discovery yet", the sentence for a real provider
  that has no model-list endpoint. An unknown name now gets "Unknown provider 'x'. Run
  `rantaiclaw providers` to see the supported names." A listed name or alias, `custom:` and
  `anthropic-custom:` still reach the existing checks.

- **Every refused model refresh says how to use a newer model.** A provider with no model list, and
  a fetch that needs a key (including the Gemini one, which now names `GEMINI_API_KEY` and says the
  Gemini CLI login cannot list models), end with "type its ID with /model <id> or set
  default_model". The console's refresh `detail` now carries the whole cause, not only the outer
  "failed to refresh models" line, and the setup wizard's live-fetch failure line points at "Custom
  model ID".

- **The TUI setup warns about a Gemini with no key and no CLI login.** Since a keyless Gemini
  builds, the empty-key check saved it without a word and every turn then failed. Setup now saves
  as before but shows one warning that every turn fails until `gemini` is run or `GEMINI_API_KEY`
  is set, and that no restart is needed after either. An exported key or a valid CLI login shows
  no warning.

- **A Qwen Code or MiniMax login that expires while the daemon runs is renewed.** Both providers
  resolved their access token once, when the provider was built, and the gateway and the channels
  keep a provider for days, so every turn after the expiry sent the expired token until a restart.
  The token is now held in memory and renewed by the request that finds it expired or within two
  minutes of expiry. Qwen Code re-reads `~/.qwen/oauth_creds.json` first (a login made with the
  `qwen` CLI since then is used as it is) and only then exchanges the refresh token; the file is
  never written. MiniMax exchanges `MINIMAX_OAUTH_REFRESH_TOKEN`; its refresh response names no
  expiry, so a refreshed token is assumed good for 30 minutes. The exchange runs on the blocking
  pool, so it no longer blocks the async runtime, and building a provider or asking
  `has_usable_credential` no longer calls the network. A refresh that fails fails that request with
  a sentence that names the fix. An explicit key and an env token are sent as they are.

- **A request refused before anything is sent is no longer retried.** A missing Anthropic, AWS
  Bedrock or OpenAI Codex credential, an OpenAI Codex login without an account id, and an Ollama
  `:cloud` model on a local endpoint or without an API key each waited out the retry backoff
  (about 3.5 s with the defaults) and then failed with the same sentence. They now fail at once.
  The sentences are unchanged.

- `rantaiclaw providers` lists `astrai`, which the factory already built.

- The OpenRC units written before the profile doors always pinned a profile with
  `RANTAICLAW_PROFILE` and ran `--config-dir /etc/rantaiclaw daemon`, so the config came from
  `/etc/rantaiclaw` while the per-profile stores followed the pinned profile — the split the profile
  door refuses. The door refuses that split whenever the pinned profile is not the one the
  config-directory override keeps in effect, so such a unit could not start at all: the
  daemon exited 1 on every start. A unit installed with an
  explicit profile was refused the same way: `service install` refuses an explicit profile on
  OpenRC, and at runtime the profile door refuses the split such a unit caused. The OpenRC unit no
  longer names a profile: its per-profile stores follow the active-profile marker, while its config
  stays in `/etc/rantaiclaw`. `rantaiclaw service install` refuses an explicit profile on OpenRC
  with one sentence naming `/etc/rantaiclaw` and the way out (install it again without a profile,
  and the unit follows the active-profile marker), and it refuses before it writes anything. A
  daemon refused at a profile door now exits 78 (`EX_CONFIG`) instead of 1 — the code a systemd
  unit's `RestartPreventExitStatus=78` stops on — so a systemd unit that cannot start stays stopped
  and the journal keeps the sentence that says why, while launchd restarts the job anyway because it
  cannot exclude a single exit code; every other command keeps exit 1. A daemon whose config cannot
  be loaded exits 78 as well. The load fails the same way on every start when it follows from the
  files on disk alone: the active-profile marker names a profile directory that does not exist,
  `config.toml` does not parse as TOML, it parses but does not fit the schema, it holds a value the
  schema refuses, it holds a secret the `.secret_key` on disk cannot decrypt, or `schema_version` is
  negative, malformed or newer than the binary supports. The daemon prints the sentence that says
  why on stderr and exits 78, so the unit stays stopped and the journal keeps the sentence. The
  exit code follows the kind of the failure, not the text of its message. Every other command keeps
  exit 1 for the same broken config. The failures that can pass on a retry keep exit 1 too — a
  config directory or workspace that could not be created, a config file that could not be read, a
  write that failed for disk space during the first-run init — so systemd keeps retrying them. An
  OpenRC unit written before this fix whose pinned profile is not the active one now exits 78 at
  start, so re-run `rantaiclaw service install` without a profile in the environment to write the
  unit without one.
  The systemd and launchd units still pin a profile when one was
  chosen.
- The profile door and the config loader disagreed about the `active_workspace.toml` marker, and
  the door was the stricter one. The marker had two independent readers: the config loader set a
  marker aside in two cases — one naming another root's profile directory, one pointing into the OS
  temp dir while the root is not under the temp dir — while the profile door treated every marker
  that was not a profile pointer of this root as an override in effect. For those two marker shapes
  the loader ignored the marker and the door believed it pinned a profile, so `rantaiclaw profile
  use` and the `--profile` / `RANTAICLAW_PROFILE` doors refused a switch that could not have split
  anything. The decision now lives in one place and both sides use it: a marker the loader sets
  aside is no override, so nothing is refused, and a marker the loader honors is still an
  override, so the split is still refused. Nothing for the operator to do — the marker shapes an
  install already had keep working, and the ones that were locked out can switch again. No config
  key, no default and no schema change.
- The config loader and the profile door read the override variables differently. The loader took
  `RANTAICLAW_WORKSPACE` as set when it was not empty, the door took it as set when its trimmed
  value was not empty, so a value of spaces was an override for the loader and not for the door:
  the door let through a profile the loader would not read, and the config came from a directory
  nobody named. The loader and the workspace override disagreed about `RANTAICLAW_CONFIG_DIR` the
  same way — a value of spaces pinned the workspace for one and not for the other. One rule decides
  for all of them now: an override variable is set when its trimmed value is not empty. A value of
  spaces resolved to a directory literally named `"  "` before, so no working install reads its
  config from a different place now. No config key, no default and no schema change.
- A missing active profile was a silent fallback to the flat layout, not an error. When the active
  profile named a directory that did not exist, the config resolution swallowed the error and fell
  back to `~/.rantaiclaw/config.toml` and `~/.rantaiclaw/workspace`, so the flat files silently
  shadowed the profile the operator had chosen. The load now fails and names the profile and both
  ways out: select another profile with `rantaiclaw profile use <name>`, or create this one with
  `rantaiclaw profile create <name>`. The name usually came from the active-profile marker, and the
  operator who follows it usually wants an existing profile as much as this one created. The
  flat-layout fallback is gone: the config lives in the active profile's directory, with no other
  path. An install whose profile exists is unaffected — what is stored and where it is stored did
  not change for it.
- `profile delete` could leave the active-profile marker naming a profile that does not exist. The
  delete compared the name only against the profile the environment named (`RANTAICLAW_PROFILE`), so
  with the environment on one profile and the marker on another, deleting the marker-named profile
  succeeded and left the marker naming a profile that does not exist. The delete now refuses the
  profile the marker names too, exactly like it refuses the environment-named one, and `--force`
  clears the marker instead — but only when the marker names the deleted profile. The environment
  naming the deleted profile says nothing about what the marker names, so a forced delete of the
  environment-named profile no longer takes the marker with it: every process that follows the
  marker stays on the profile it names. The message names the fix: pass `--force`, or
  `rantaiclaw profile use <other>` first. A marker that exists but cannot be read now fails the
  delete instead of passing for one that names nothing, and `--force` does not help here: the marker
  is read for every delete, and the code cannot tell whether an unreadable marker names that
  profile, so the delete fails, removes nothing and says why. A marker that cannot be cleared is
  reported: the profile is already gone and the marker still names it. A profile a live daemon is
  serving is not deleted either: the daemon rewrites its directory every few seconds, so a delete
  under it leaves a half directory behind whatever the operator acknowledged. The refusal names the
  profile, the PID and the way out (`rantaiclaw service stop`, or stop the daemon by hand), and
  `--force` does not override it — it still means the active-profile checks only. A stale sentinel,
  a daemon that is gone, does not block the delete.
- The launchd unit escaped the profile name twice. The profile was escaped when the plist was
  written and escaped again inside the plist writer, so a profile whose name holds `&` was written
  as `&amp;amp;` and the daemon looked for a profile that does not exist. New profile names are
  restricted to letters, digits, `-` and `_`, so only a profile created before that rule could hit
  it. It is escaped once now: a launchd unit installed for such a profile finds the profile again.
- A daemon started by hand with `RANTAICLAW_PROFILE` set was told a restart would move it.
  `rantaiclaw profile use` reported such a daemon as "restart it yourself to pick up profile
  <new>", but a restart brings it back on the pinned profile, so the restart cannot move it. The
  pinned case is now checked first and the line says the daemon stays on its profile and how to
  change it: start it again with `RANTAICLAW_PROFILE` unset.
- The id `cron list` printed could not be used. An operator copied the 8-character id out of the list and every command that takes a job id refused it, because the id was matched whole. The id every surface prints is now accepted everywhere — `cron run`, `cron pause`, `cron resume`, `cron update`, `cron remove`, `cron runs`, the `/cron` TUI commands, the `/api/v1/cron/{id}` HTTP endpoints and the `cron_*` agent tools — as the full id or as a prefix of one. A full id always wins, even when it is also the prefix of another job's id; a prefix must be at least 8 characters, and a shorter one is refused, because a mistyped delete is worse than a refusal; a prefix that names exactly one job resolves to it, and a prefix that names several is refused with the candidates named so one can be picked. An id that names no job is still `not found`. The prefix is compared literally, so `%` and `_` in a typed id match nothing rather than everything. The TUI now shows the id in its listings, so a named job is no longer listed without one.
- The TUI's `/cron` commands and the cron detail panel ignored `cron.enabled`: with the switch off, a job could still be created, edited, removed, paused, resumed and run from the TUI while every other surface refused. Every door that writes a cron job now refuses with the same message — `cron is disabled by config (cron.enabled=false)` — the CLI, the HTTP API, the agent tools, the TUI commands and the TUI detail panel alike, and the store refuses a write that reaches it without the check. Reads stay open: `cron list`, `cron runs`, `GET /api/v1/cron` and `GET /api/v1/cron/{id}/runs` still work while the switch is off, so an operator can inspect dormant jobs (the `cron_list` and `cron_runs` agent tools refuse reads while disabled, as they always did). The scheduler's own bookkeeping is exempt, so a runtime flip of the switch cannot make a one-shot that already fired fire again.
- Every surface that names the approval preset now reads the same source: the profile's marker, `<profile>/policy/autonomy.toml`. `rantaiclaw status` and `rantaiclaw autonomy` agree by construction, the channel prompt names the preset the profile has, and `GET /api/v1/status` reports the marker's preset id — or `null` when the profile has no preset, where it used to report one derived from `config.toml`. A profile that never chose a preset read as "Manual" (the shipped `always_ask` is non-empty) and the TUI's shell-block hint said "Smart"; both now read as unset. The enforced autonomy level still comes from `config.toml` and is unchanged: `status` shows it in its own `Enforced` row, right after the preset.
- A prompt no longer names an approval preset the gate does not enforce. The preset reaches the
  model only when it implies exactly the autonomy level the runtime enforces (`config.autonomy.level`);
  when the marker and the config disagree — a hand edit of `config.toml`, or a failed best-effort marker
  write — the prompt falls back to the generic safety floor instead of describing a policy the runtime is
  not running (it used to read "shell commands execute without prompts" while the gate refused every
  acting tool, or the reverse). This covers the channel prompt, the per-message safety splice, the
  console turn prompt and the TUI/CLI/cron agent prompt. `rantaiclaw status` joins `rantaiclaw autonomy`
  in warning when the marker and the config disagree, in the same words, and `GET /api/v1/status` still
  reports the marker's preset unchanged.
- A binary a skill's `download` install recipe placed is now found by `skills install-deps`, by `skills list` and by the skill's own tools. The recipe installs into the skill's own tools directory, which was never on the `PATH` the checks looked at, so a recipe could succeed and the skill stay gated with "recipe ran but `<bin>` still missing", and the skill's own tool could not run the binary it had just installed. The skill's tools directory is now searched first, and the child that runs that skill's tool gets it on its `PATH`; it stays invisible to every other skill and to the operator's own `PATH`. A skill whose manifest name is not a single path component has no tools directory of its own, and its `download` recipe is refused rather than writing outside `<data>/tools/`; a Windows drive prefix in that name is structure rather than a name, and is refused on every platform so the rule is the same everywhere. On the library target, `SkillRequires::unmet` now takes the owning skill, and `SkillToolAdapter::new` now takes an `Arc<Skill>` instead of a skill name.
- A fresh install never reached the first-run wizard. The TUI boot opened the provider setup surface instead, because the wizard's condition required `default_provider` to be unset and a fresh config names one. A profile that stores no provider credential now opens the first-run wizard; a profile that stores a credential whose provider no longer builds still opens provider setup, the surface that repairs it.
- `setup approvals` offered a preset picker it could not honour. The write is idempotent, so an existing preset stayed on disk while the overlay reported the preset that was picked. A profile that already has a preset now keeps it: the command names the preset that is active and points at `rantaiclaw setup approvals --force`, which is what offers the picker and writes the preset you pick.
- The first-run wizard reported `✓ Channels configured` after a run that configured no channel, because one flag gated both the listener restart and the message. The wizard now prints the channels line only when a channel was really configured, and names the approval policy when that is what changed. A policy-only change still restarts the listeners, so the new policy takes effect.
- `channel pair` minted a pairing code for an unknown surface (a key nothing consumes, so the code could never be claimed) and for a catalog channel the active config does not configure, and exited 0 in both cases. It now refuses both before minting and exits non-zero, listing the valid surfaces or pointing at `rantaiclaw onboard --channels-only`; the `issue_pairing_code` tool applies the same refusal. `channel add` and `channel remove` named `~/.rantaiclaw/config.toml` regardless of the config in use; they now name the config file the process actually resolved, and the clap long help names the active profile's `config.toml` instead of a fixed absolute path.
- A tool refused because no approver was available (a terminal run without a terminal on stdin, or a surface with no approver) said "Denied by user" though nobody was asked. The model is now told no approver was available, and the operator log names the tool and the `[autonomy].auto_approve` setting that lets it run. Every such call is still refused.
- On the OpenAI, Anthropic and Gemini providers an image was sent as text, not as an image, and a
  missing image file broke every later message in the conversation. The image now goes out as an
  image part. On a vision provider, an image file that cannot be read is refused before the message
  enters the conversation, so the next message goes through. On those three providers an image of a
  type they cannot send is refused the same way: they take png, jpeg and webp, gif also on Anthropic
  and OpenAI, and bmp is refused on all three.
- `/usage` showed only the last turn under "this session", and the status bar's token count
  with it. It now sums every turn of the session; `/new` and switching sessions start the total
  over, and a resumed session starts unreported because the store keeps no per-turn usage. The
  `Context window` line always read `unknown` and is removed, with the window and percentage
  in the status bar.
- The terminal chat kept sending the model the conversation the screen had cleared, undone or
  switched away from, lost every earlier turn after a model switch, and replaced the real system
  prompt with a screen note on resume.
- `/undo` and `/retry` now also fix the stored session, a model switch keeps the conversation, screen
  notes and error lines are never sent, and `chat --resume` accepts a unique prefix or refuses unknown
  and ambiguous ids before the chat opens.
- `proxy_config` saved and applied a proxy that could not be reached, which stopped every provider call without saying why; `set` and `apply_env` now probe each URL that would take effect with a 3 second TCP connect and refuse the first that fails, naming the redacted URL and changing nothing.
- `doctor` passed an MCP server that was on PATH but could not start. It now starts each configured server, completes the initialize handshake and lists tools under a 10-second per-server deadline, and names the failing server and the step that failed; `--offline` keeps the PATH-only scan.
- The shell security note claimed an automatic Landlock sandbox with a Firejail fallback that the code does not have. The note is rewritten in English and states the controls that exist: the command allowlist, the credential-directory refusal, the central read-only gate, the per-hour action budget, the 600 s timeout, the 1 MiB output cap, and `[runtime].kind`.
- In the console's approval modal, Always did nothing beyond the current reply: the next message asked again. Always on a command outside the allowlist now holds until the conversation ends. It does not carry into another conversation, and it is cleared when the conversation is deleted, the autonomy preset changes, or the config file is reloaded. A medium-risk prompt holds at medium risk for the rest of the conversation, and a config reload drops that grant too; a tool forced to prompt still asks every time.
- `memory clear` and `/clear` stopped at 1000 entries and reported the rest as gone: with 1001 notes one stayed, and the summary still said everything was cleared. A lookup by key prefix (`memory get`, `memory clear --key`) or by text (`memory_store` `replaces`) missed notes older than the newest 1000.
- While a reply streamed, the model's reasoning showed in front of the answer. The saved reply was already clean; the streamed text was not. This applied to every surface that streams: the gateway chunk events, the TUI live preview and channel streaming. Only the reply is streamed now, and reasoning is sent once, at the end, when it is the whole reply.
- `anthropic-custom:<url>` inherits the `anthropic` env vars. `ANTHROPIC_API_KEY` was ignored for a custom
  Anthropic-format endpoint, which refused with `anthropic: ANTHROPIC_API_KEY required`. The refusal now names
  the string typed and the variable to set.
- A stored anthropic auth profile is used for inference. Before, `agent -p anthropic` with a profile from
  `auth paste-token` and no env var refused with `ANTHROPIC_API_KEY required`. Credential order changed for the
  anthropic family: config-stored key, then the active auth profile, then env vars, then the generic fallback.
  Config stays on top. Other providers' profiles are still not used for inference.
- A fallback provider (`reliability.fallback_providers`) uses the key stored for its own name in
  `[provider_api_keys]`. Before, only env vars were read for a fallback, so a stored key was ignored and the
  fallback refused with `API key not set`. Order: stored key, then that provider's env vars, then
  `RANTAICLAW_API_KEY` / `API_KEY`. The primary's key is still never sent to a fallback.
- The daily token ceiling now counts turns on the OpenAI-compatible, Anthropic, OpenRouter, Ollama,
  Copilot and Bedrock providers. Before, those turns were not recorded, so the ceiling could not
  stop them. A provider that does not report token counts still adds nothing to the day's total.
- `/model` saved a provider and model name that could not be built, which left the next launch unable to
  run and put the operator back in setup. The TUI now builds the provider through the same factory the
  agent uses before anything is written, and a target it refuses answers `Model not changed: <provider>
  cannot run this model: <reason>`, leaving the saved model and the running agent as they were. The status
  bar changes only once the agent reports the new model in place; a rebuild that fails says
  `Model not changed: the agent could not be rebuilt: <reason>` in the chat and keeps the old model.
- The setup model step offered fewer models than `/model`: it listed the curated catalog and cut the list
  at 120 rows. Both surfaces now read one list, the provider's whole catalog (the cache when it holds
  models, else the curated list) plus the active model when the catalog does not already hold it. The setup
  step narrows that list by typing, so the 120-row cap is gone, and a `custom:<base-url>` endpoint offers
  its cached models with a row to type a name instead.
- The `channel` of a tool-call audit line names the surface that made the call. A call made from the
  TUI or the web console was recorded as `cli`, the value the agent passes for its approval
  behaviour. It now records `tui` or `console`; the chat, CLI, webhook, delegate and cron lines are
  unchanged.
- `rantaiclaw autonomy off` after `rantaiclaw autonomy manual` no longer leaves every tool
  prompting. Manual's `"*"` wildcard stayed in `always_ask` under `full`, so the gate kept asking
  for each call (a `glob_search` answered `Denied by user.`) while the CLI reported gating as off.
  Strict and Off now drop `"*"` and keep named entries, and a console write that sets `level` to
  `readonly` or `full` without sending `always_ask` does the same. An install already in that state
  is repaired by running `rantaiclaw autonomy off` again. Smart now refills an empty `auto_approve`
  with the default list, so `autonomy manual` then `autonomy smart` auto-approves `file_read` and
  `memory_recall` where it previously prompted for them.
- A tool call refused under `readonly` is written to `audit.log` as refused: `risk_level`
  `read_only`, `approval` denied, `allowed` false, `success` false. It was written as `executed`
  with `allowed` true, as if it had run. The `executed` line is now written only after the tool ran.
- The `forbidden_paths` default in the config reference now lists the eighteen entries
  that `AutonomyConfig::default` ships, instead of `[]`.
- A channel listener task no longer ends when a rejected sender id has a non-ASCII
  character near its start. The WARN line that names the rejected sender now cuts
  the id at four characters, not four bytes, so it no longer panics on a character
  split.
- Automatic history compaction never ran for `max_history_messages` from 8 to 18. The kept window of 20 was
  larger than the limit, so there was never anything left to compact. It now runs from 8 up.
- The headless `setup <topic>` no longer prints `✅ Provider configured` before refusing. A provider
  run with no usable API key printed the success line, then the refusal, and the refusal appeared twice.
  The success line is now printed only once the credential check passes, and the refusal once.
- `onboard` and quick setup wrote `$HOME/.rantaiclaw/config.toml` even when `RANTAICLAW_CONFIG_DIR` or an
  active profile applied, while the agent read the resolved config. The answers were silently discarded.
  Onboard now writes through the same resolver the loader uses. A v0.4 flat config is still read: it moves
  into the active profile before the overwrite check, as before.
- The knowledge base keyword search no longer fails on ordinary text. A question with `?`, a comma,
  an apostrophe, `@`, `+`, brackets, `-`, `:`, or a bare `AND`, `OR` or `NOT` returned nothing from the
  keyword side, and the failure was silent. The query is now reduced to its words, and a question
  matches chunks that hold some of its words, ranked by BM25. Words are joined with OR where the raw text
  was an implicit AND, so a plain-language question now matches more chunks than before. Common function
  words are dropped, and at most eight words of a query are used, as memory recall does. A failure in the
  keyword search is logged at `warn`, without the query text.
- `kb delete` and `kb intelligence` on an unknown document id exit `1` with a `not_found` error instead of
  printing a success or an empty result. A soft delete of an already soft-deleted document is also not found.
  `--hard` removes a document whether or not it was soft-deleted first. HTTP `DELETE` of an unknown document
  answers 404, as `GET` and `intelligence` already did.
- `kb ingest --group <name>` checks that the group exists before the file is read or embedded, and attaches
  the document to it once stored. Before, the name was recorded in the document's metadata only, so the group
  never listed the document.
- `browser_open` ignored the `"*"` wildcard in `[browser].allowed_domains`, and the two browser tools refused the same state in different words. Both now share one verdict and one message.
- A message refused for its image came back after `/undo`, `/retry` or resuming the session, and every later
  turn failed with the same error. The refused message is taken back instead: the row leaves the screen and
  the session store, so no reseed brings it back, its text returns to the input box, and the refusal is shown
  once, as one line.
- The fifth image of a session passed the check and broke every message after it, and an image file deleted
  or moved after a good turn did the same. The image count is now judged across the whole session, and a
  refusal for a full session says how many images the session holds, what the limit is and that `/new` starts
  over. A pushed turn keeps its image as prepared data, so a file deleted later no longer breaks later turns,
  and a reseed that meets an image file it can no longer read keeps the text and leaves an
  `[image not sent: <ref>]` placeholder in place of the marker.
- `[multimodal]` (`max_images`, `max_image_size_mb`, `allow_remote_fetch`) had no effect in the terminal chat
  and the console, where an agent turn prepared its images with the built-in defaults. Both read the
  operator's section now. The channels and the gateway's chat turns already read it and are unchanged.
- A session started with `/new` had no title and was listed as `(untitled)`. It now takes the title of its
  first user message, whatever notes come before it, and a title set with `/title` is kept.
- `browser_open` opened a private or local host written as a numeric IPv4 form (`2130706433`,
  `0177.0.0.1`, `127.1`) or reached through a DNS name that resolves to a private address, now
  that `[browser].allowed_domains` defaults to `["*"]`; both browser tools now refuse those in
  any spelling and by resolved address.
- After a `/model` switch whose rebuild failed, the status bar and `config.toml` both named the new model
  the chat had just said was not changed, and the reason was printed twice. Nothing is written now until
  an agent has been rebuilt from the new config: the label, the running config and the file all keep what
  they had, and one line gives the reason.
- Picking a session changed the model in the status bar without changing the model the agent ran, so the
  label could name a model nothing was running. The pick leaves the label alone, and a session created
  with another model is named once, after its history is replayed, with a pointer at `/model`.
- A custom model whose id holds `/` (`Qwen/Qwen2.5-7B`), and a `custom:` endpoint whose base URL has no
  path, could not be picked from the list: the picker joined the provider and the model into one string
  and the switch split it back apart. A picked row now carries the two values separately and is never
  split, so both are read correctly. The typed `/model custom:<url>:<model>` is still split as text, so a
  base URL with no path, or a model id holding `/`, is still misread there.
- A reload with nothing to do with a `/model` switch could take the switch's label, and a failed reload of
  any kind answered `Model not changed` although it had changed no model. Each reload now carries an id,
  and an outcome for the reload a switch asked for, or for any reload sent after it (which carries that
  switch's model), is that switch's verdict; an outcome with an older id moves nothing. A failed config
  reload says the reload failed and why, and when a switch is pending that failure is its verdict.
- A `/model` switch saved `config.toml`, and the config watcher read that save back as an outside change
  and rebuilt the same config a second time. The bytes the TUI just wrote are now recorded, and a
  watcher tick carrying them is skipped; an edit that really changes the file still reloads. A reload
  sent while a switch is still rebuilding (`/autonomy`, a skill toggle, the skills watcher, the config
  watcher) now carries that switch's model too, so the agent cannot go back to a model the status bar
  no longer names, and a switch a watcher tick would once have overwritten still lands.
- A `/model` switch whose `config.toml` write failed told the operator only `Model set to <model>`:
  the agent really was on the new model, the file was not, and nothing said so. The failure is now
  reported once, saying the switch stands for the session and naming the error.
- An unanswered console-login question in `rantaiclaw setup login` took the disable branch: the stored
  console username, password hash and idle-lock window were cleared as if the operator had said no, and
  that was written to `config.toml`. An empty answer decides nothing now. The step aborts with `Console
  login was not answered, so nothing was changed.`, writes nothing and leaves the stored login as it
  was, and the setup overlay stays open on that line instead of closing. An explicit `Skip / disable`
  still turns the gate off.
- The `cli`, `dingtalk`, `qq`, `imessage` and `irc` listeners ignored their `CancellationToken`, so a
  cancelled channel waited out the supervisor's whole `LISTENER_SHUTDOWN_GRACE` and was then dropped
  with no teardown of its own: no WebSocket close frame from DingTalk or QQ, no `QUIT` from IRC, an
  iMessage poll that slept on, and a CLI session stuck at its stdin wait. Each listen path now returns
  inside the grace after that teardown: DingTalk and QQ send `Close(None)` first, IRC sends `QUIT`, the
  iMessage poll gate ends the loop, and the CLI loop returns at its stdin wait.
- `skills install-deps` no longer panics on a `download` recipe run from the CLI. The
  recipe driver called `reqwest::blocking` on the async CLI thread, where blocking is
  refused; the recipe work now runs off that thread. A failing recipe's message carries
  the command, its exit status and the last 20 lines of the tool's stderr (or of stdout
  when stderr is empty), so an `EACCES` from `npm` reaches the operator instead of a bare
  `exited with 243`. The command exits non-zero when a targeted skill's required binaries
  are still missing at the end, including when the skill declares no recipe — that case
  previously printed only `install manually` and exited 0. Recipe progress output is now
  gated to the CLI, so the TUI and the agent tool no longer print a running recipe onto
  the TUI screen or into the tool result.
- A configuration error in the gateway or tunnel settings made the supervisor retry the gateway forever
  behind a "started" banner: an unknown tunnel `provider` name, for example, failed identically on every
  retry. The daemon now stops with a message naming the setting and exits with code 78 (`EX_CONFIG`), and
  systemd units rendered from now on carry `RestartPreventExitStatus=78`, so systemd does not restart the
  stopped daemon. Existing installed units need `rantaiclaw service install` run again to pick the line
  up; `rantaiclaw update` only restarts the unit and does not re-render it.
- Only a configuration that can never work stops the daemon for good. The fatal set is: an unknown tunnel
  `provider` name or a missing `[tunnel.<provider>]` section, a refused public bind, a bind host that is
  neither a socket address nor a valid hostname, a privileged port (below 1024) that cannot be bound, an
  unknown `default_provider`, a custom provider URL that is missing, unparseable or not http(s), an unknown
  `[memory] backend`, and an unknown `[runtime] kind`. A missing API key, a missing auth profile and a DNS
  lookup failure are NOT in that set and are retried instead: `rantaiclaw auth login`, an environment
  variable, a key stored in the config later, or a resolver that comes back can supply them without the
  config file changing, so the daemon no longer exits 78 for them and no longer stays down.
- `daemon_state.json` is now removed when the daemon stops, and the TUI doctor no longer reports a
  stopped or crashed daemon's scheduler as healthy: a state file older than three flush intervals reads
  as "daemon not running". A SIGKILL or OOM crash still leaves the file on disk, so the reader-side age
  rule covers that case. The flush that writes the file is now one synchronous step, so a flush that was
  in flight when the daemon stopped can no longer put the file back after the cleanup removed it.
- The tunnel process is now stopped when the gateway stops. `Tunnel::stop()` had no production caller: the
  child was killed when the value was dropped, never sent `SIGTERM` and never waited for, and
  `tailscale serve reset` never ran. The gateway now calls `stop()` after serving ends, on the clean and
  error paths alike; it sends `SIGTERM`, waits up to two seconds, then sends `SIGKILL` and reaps the child.
  Stopping the gateway stops the tailscale process, and tailscale drops the foreground serve config itself;
  the serve and funnel config the operator set up for other services on that node is left alone.
- The gateway no longer reports a cloudflared help link or a Tailscale admin link as its public URL. The
  QUIC library cloudflared uses prints a GitHub wiki link before it registers, and `tailscale serve` prints
  its admin enable link when Serve or Funnel is not enabled on the tailnet. The wiki link was taken for
  the tunnel's address and the tunnel was called ready; the admin link was reported as the address. A
  cloudflared tunnel now reports no URL at all, and a tailscale tunnel reports the line whose host is this
  node's `Self.DNSName`.
- A tunnel that failed to start reported `No such file or directory (os error 2)` without saying which
  program was missing. Every spawn and output error now names the program, and its subcommand when there is
  one, and never an auth token. A non-zero `ngrok config add-authtoken` now fails the start, instead of
  letting the next command fail unauthenticated 15 s later.
- The gateway no longer reports a guessed public URL. Tailscale built
  `https://<hostname>:<local port>` and fell back to `localhost`; it now reports the line
  `tailscale serve` or `tailscale funnel` printed, with no local port. A custom tunnel without a matching
  `url_pattern` reported its local address; it now reports no URL. `cloudflared` in token mode reports no URL,
  because it never learns the public hostname. When the provider gives none, the banner reads
  `Tunnel active (<provider> did not report a public URL)`, and the warning about a console with no login
  now fires for any running tunnel, whatever URL it reported.
- `cloudflared` and `ngrok` dropped their output reader once the URL was found. Both are Go binaries, and a
  write to a closed stdout or stderr makes them exit with `SIGPIPE`, so the tunnel could stop shortly after
  it started. Every piped stream is now drained for the child's whole life, and `health_check` reports a
  child that has exited as not alive.
- The tools a skill declares in its `[[tools]]` blocks reached the model only through the gateway webhook. The
  CLI, the TUI, the console chat, chat channels, cron and the heartbeat offered no skill tool at all. Every turn
  registry now carries the adapters of the skills that are loaded and enabled for that turn's config, so the model
  is offered them at every door, and the webhook lists each of them once instead of twice. This widens what the
  model can call by default: skill tools are refused under `readonly`, prompt an owner under `supervised` like any
  other tool, and need an explicit guest grant. Two skills that sanitise to the same tool name yield one adapter,
  and the collision is logged with both skill names.
- The `doctor` daemon-registration check reported on whatever unit the host service manager happened to hold,
  and never said what it had looked at. It now names the manager it asked and the unit it asked for, and a unit
  whose `ExecStart` runs a different binary is reported as another installation's unit instead of this one's.
  A host that follows the daemon's templated unit name (`rantaiclaw@<profile>.service`) is found as well as
  one that uses the installed `rantaiclaw.service`.
- The `doctor` daemon-registration row no longer claims a registration it did not find. A unit whose binary
  could not be verified — the manager named no executable, or the running binary's own path could not be
  resolved — is reported as unverified instead of as this installation's unit, and a service manager that did
  not answer (`systemctl --user status` exiting 1 or 2, as on a host without a reachable user manager) is
  reported as an unknown registration status instead of as a registered unit that is not running.
- `doctor` no longer says what it did not check, and its verdicts describe the install
  they looked at. The help and the command table promised "channel freshness" — no check
  reads channel freshness, so the promise is gone (the checks themselves are unchanged).
  `daemon.registration` reads the profile a unit serves from the unit's `Environment=`
  (the same `systemctl show` probe it already made): a unit stamped with another profile
  no longer counts as this profile's registration — doctor in profile `work` used to
  report "registered" while the unit ran `default` — and the verdict names the unit and
  the profile it found. The template unit `rantaiclaw@<profile>.service` is asked for
  whenever the plain unit does not match. On macOS the registration verdict stays a warn
  ("could not be verified"): `launchctl list` names no executable; the docs now say so.
  `daemon.scheduler` reports a config-disabled scheduler as info "disabled by config —
  scheduled jobs do not run" instead of "healthy": the daemon records the component as
  `disabled` (not `ok`), and the TUI row follows the same verdict.
- `ssh push` could not upload to a remote path that did not exist yet. The SFTP write opened
  the remote file with write permission only — no create flag — so the transfer failed with
  `No such file` unless the file was already on the server, and the `ssh` tool's `push` action
  could never seed a new file. The upload now opens the remote file with create-and-truncate
  semantics, so a push creates a missing file and overwrites an existing one in full; a
  missing remote directory or a server-denied write still fails with the server's reason.
- A daemon that followed an active-profile marker wrote its `.daemon_active`
  sentinel under `default`: the sentinel was keyed on `RANTAICLAW_PROFILE`
  alone, so the record of which process owns the channels landed next to a
  config the daemon was not running. The daemon now resolves its profile the
  same way the config loader does (env var, then the active-profile marker,
  then `default`), once per process, and every sentinel write and the
  shutdown clear land under the profile whose config the daemon actually
  loaded — a marker that changes while the daemon runs can no longer make
  the shutdown clear a sentinel the daemon did not write.
- `profile use` restarted the wrong daemon, when it restarted one at all. It
  read the sentinel of the profile being switched to and restarted
  `rantaiclaw@<new>.service`, falling back to that template name when the
  sentinel named no unit — so the daemon actually serving the previous
  profile kept its stale config, a template unit the installer never created
  was a restart target, and a daemon pinned to its profile would have been
  cycled to no effect. The handoff now runs against the previous profile:
  the unit named by that profile's live sentinel is restarted only when the
  init system reports it active; a daemon whose launcher pinned its profile
  is left alone and the switch says how to move it; a daemon started by hand
  is left to the operator; a stale sentinel is cleared instead of
  resurrecting a daemon the operator is not running; and the
  `rantaiclaw@<profile>.service` fallback is gone.
- A profile switch while a config-directory override was in effect moved the
  per-profile stores (sessions, knowledge base, policy, persona, skills,
  secrets) but not the config, the workspace, the memory database or the cron
  store, leaving one install pointing at two profiles: `RANTAICLAW_CONFIG_DIR`
  and `RANTAICLAW_WORKSPACE` and the `active_workspace.toml` marker pin the
  config directory, and `profile use` moved everything else anyway. A switch
  that names a profile other than the one the override keeps in effect is now
  refused with a one-line message naming the override and how to clear it, and
  the same refusal covers a profile selected by `--profile` or by
  `RANTAICLAW_PROFILE`, at the door where the selection is made. The profile
  commands (`profile list`, `profile current`, `profile create`, `profile
  delete`) stay available under an override — they are the way out of a
  selection that cannot be used. A marker that names a profile directory of
  this root (`~/.rantaiclaw/profiles/<name>`) is a profile pointer, not an
  override: the onboarding wizard writes that shape, and it yields to the
  active profile, so `profile use` moves the whole install as before. Two
  name-handling holes closed on the way: `profile create` and `profile clone`
  now hold a NEW profile name to the unit-safe rules (letters, digits, `-`,
  `_`, at most 64 characters), while profiles that already exist under older
  naming keep loading; and a clone source that does not exist is an error
  that creates nothing, where `clone nosuch copy` used to build `nosuch` as
  an empty profile and copy that. A name read from the marker or the
  environment that could escape the profiles directory falls back to
  `default` with a warning instead of becoming a path.
- `--profile <name>` and `RANTAICLAW_PROFILE=<name>` silently created a
  profile that did not exist: any command that resolves the active profile
  ran `ensure` on the name, so a typo built an empty `profiles/<name>/`
  directory — no config, persona or secrets of its own — and ran against
  it. A flag or environment variable naming a profile that does not exist
  is now refused with the remedy (`create it with rantaiclaw profile
  create <name>`); the same refusal covers an active-profile marker naming
  a deleted profile, and `default` keeps self-bootstrapping on the first
  run. The check runs when the flag is applied, before the subcommand, so
  `--profile work profile create work` is refused — create the profile
  first, without the flag. A command whose config resolution misses the
  profile is an error now, not a fallback to the flat layout: it names the
  profile and how to create it. The help no longer claims a `-p`
  short flag: no such flag exists (`agent -p` is `--provider`), and every
  help and doc mention of one is now `--profile`.
- A migration dropped the operator's price table without a word. The v24 → v25
  step removed the old-shape `[cost.prices]` table — a row held `input` and
  `output`, and the schema now keys a price per model as
  `input_per_million`/`output_per_million` — and a config that carried prices
  for a model lost them on the next launch with no signal, no warning and no
  pointer to the copy that still held them. The load now says what was
  dropped: it names every model whose price was in the table, tells the
  operator to re-add each as `[cost.prices."<model>"]` with the current field
  names, and points at `config.toml.bak`, where the original file sits until
  the next config save replaces it. The values are not converted: a wrong
  price is worse than none. A config that already carries the current shape
  keeps its table and raises no warning.
- The MCP provisioner claimed a server was authed without a finished login. Selecting an OAuth
  server (Google Drive) registered it and counted it under "N authed" even when no credential
  was ever obtained: a session that could not show a URL and wait for the browser skipped the
  flow entirely, and a token prompt answered with an empty string still produced a registered,
  counted server holding an empty credential. A server is now registered and counted as authed
  only after its credential was actually obtained. The OAuth flow runs when the session can
  show a URL and wait; when it cannot — headless, or the client id and secret missing from the
  environment — the server is not registered and the summary names it with the exact step that
  finishes the setup, `rantaiclaw setup mcp`. An empty token answer is refused the same way.
  The onboard wizard's MCP section agrees: an authed server counts as already configured only
  when its credential env key holds a non-empty value, so the tokenless entries a claiming
  setup wrote no longer silence the picker. Both surfaces route credential collection through
  one shared gate so they cannot drift apart again. No config key changed.
- A headless run's MCP hint named a command that does not exist: `rantaiclaw mcp add <slug>`
  was never wired up, and there is no per-server command to wire — the picker is the only
  surface that collects credentials. The hint now names the real command, `rantaiclaw setup
  mcp`, once, followed by the curated servers the picker would offer.
- A headless run's MCP hint also named curated servers that no longer exist: Google Calendar
  and Gmail were dropped from the curated list in v0.6.51, but the hint kept naming them
  beside the servers the picker really offers. The hint now names only the command that
  finishes the setup; the curated servers it lists come from the registry. The docs page for
  the MCP pillar counts the curated picker as six servers again (2 zero-auth, 4 needing
  auth) instead of eight or nine.
- A persona could store a timezone no timestamp could use. Every door that
  writes one took any string: the console's `PUT /api/v1/personality`, the
  onboarding wizard's free-text prompt, and the `persona.toml` writer itself.
  A typo (`Not/AZone`) was stored and read back into the prompt that renders
  the owner's timezone, where it means nothing. Every door now refuses a
  timezone the timezone database does not hold, and refuses it before anything
  is written: the HTTP API answers `400` and names the bad value, the CLI exits
  non-zero, and the wizard asks again. The empty value still means "unset" and
  is accepted. A `persona.toml` that was hand-edited into an unusable value
  reads as unset, with one warning, and the file is left exactly as the
  operator wrote it — nothing rewrites it behind their back.
- An expired Gemini CLI login was sent to Google, which answered with a 401.
  The token in `~/.gemini/oauth_creds.json` was read from a field Gemini CLI
  does not write, so the expiry check never ran: Gemini CLI stores the expiry
  as `expiry_date`, in milliseconds since the epoch, and the reader only knew
  `expiry`. The token was valid for about an hour and then went on being sent
  for as long as the file existed. The reader now reads the shape Gemini CLI
  writes, treats a token that dies within 30 seconds as expired, and lives in
  one place, so the provider and the factory cannot drift apart again. The
  login is read when a request is sent, not when the provider is built. An
  expired login fails that one turn with the fix named: run `gemini` to renew
  it, or set `GEMINI_API_KEY`. Nothing is sent to Google. A login renewed by
  running `gemini` is used on the next request, with no restart. The gateway
  and the channels start with an expired login, and the refusal lands on the
  turn that needs the credential. A refused login now fails that turn at once:
  the credential is decided locally, before anything is sent, so a retry could
  only end in the same sentence — it spent about three and a half seconds of
  backoff first. The refusal is a type, not a wording, so the retry wrapper
  recognises it without reading the message. A first login needs no restart
  either: the login file is read when a request is about to be sent, so a login
  made after the start is used on the next request. And building a provider
  never fails because of the login's state: with Gemini as the provider and no
  credentials at all, the gateway and the channels now start, and every turn
  fails with the fix named, instead of the gateway build failing with
  `gemini: GEMINI_API_KEY required`.
- `rantaiclaw uninstall` could say it had preserved a file it had deleted,
  and `--purge` could delete a binary this account did not own. The report
  named `~/.rantaiclaw/.secret_key`, a path the profile layout no longer
  uses: the key lives next to the config it protects, at
  `<profile>/.secret_key`. So `--keep-secrets` printed "preserving" for a file
  that was never there, the real key went with the profile, and the operator's
  encrypted credentials could not be decrypted after a re-install. The
  uninstall now keeps every secret key it says it keeps, names only the keys
  that exist, and says in the default scope that the profile's key goes with
  the profile. `--purge` removes the binary only when it can prove it owns it:
  the cargo registry is looked up where the binary itself lives, not under
  `$HOME`, and a binary outside this account's home directory is left alone
  with the `rm` command printed instead. `--keep-secrets` walks the tree
  without following symlinks: a link in the tree is removed as itself, so
  nothing outside the tree is ever deleted.
- A `hint:` model reached the provider as a literal model name. Only the
  CLI/TUI agent and cron read `[[model_routes]]`; every other door that runs
  an agent turn — the gateway's webhook, the chat channels and the delegate
  tool — sent the string as it stood, and the provider answered with a model
  that does not exist. Every door that builds a provider for an agent turn now
  builds it through the routed factory with the operator's table, so a hint
  resolves to the provider and the model the operator configured, everywhere.
  A hint no route names is refused before any request is sent and the refusal
  names the hint and the hints that are configured; a route whose provider
  could not be built is refused as configured-but-unavailable, so a broken
  provider is no longer reported as an unknown hint; and a door with no table
  at all refuses a `hint:` model with `no [[model_routes]] configured` instead
  of sending the literal string.
- The audit trail recorded a tool call a human approved from inside the tool as
  `not_required`. Only the outer approval gate was visible to the record, so a
  `shell`, `pty` or `ssh` call the human answered at the tool's own prompt read
  as if nobody had been asked. The tool now reports the answer it received: a
  refusal inside the tool outranks an outer grant, a grant inside the tool
  stands on its own, and a call nobody was asked about keeps the outer outcome.
  A deadline that auto-denies reads as `denied`, because the call did not run.
- A `Session` answer to the shell risk gate did not hold for the session, so a
  medium-risk command asked again on every run. A pending request now states
  what an answer to it may hold for — nothing, this command, this command at
  medium risk, or this run only — and every surface answers exactly that. A
  medium-risk `Session` answer holds for the whole chained command after one
  answer. A low-risk segment such as `cd` needs no grant. The check covers
  exactly the medium-risk segments the answer recorded, so a chain with an
  ungranted medium-risk segment still asks. The same check applies to cron
  validation of a chain. The answer holds for the conversation that made it,
  never for a guest's turn, and a high-risk command always asks again. The
  grant answers the risk gate only: it never widens the runtime allowlist, and
  it is dropped when the autonomy rung changes — the level or the `always_ask`
  list.
- An autonomy change reached the next turn, not the running one. The gateway's
  chat and webhook turns built their policy and approval manager once at turn
  start and nothing updated them, so a tightening the operator made mid-turn
  was not in force until that turn ended. The new autonomy now goes onto the
  process policy and onto every turn that is still running, on every surface —
  cron agent jobs and the heartbeat are the exception, and pick a new level up
  on their next run — and a turn keeps the narrowing it was built with, so a
  change never widens a turn past what it was built to ask. A prompt that is
  already open stays open and is answered by the human.
- The TUI reloaded a config file it was not watching. The reload read the
  profile's own `config.toml`, but in the flat layout (`RANTAICLAW_CONFIG_DIR`)
  the watcher watches the flat directory's `config.toml`, so an edit made there
  was answered with `config.toml changed but reload failed` and the running
  policy never learned the new level. The reload and the watcher's fingerprint
  gate now read the config path `Config::load` resolved — the file the process
  runs from, which is the same file in the profile layout. The gate also
  remembered the profile file's bytes, so a second edit to the watched file
  could be dropped as bytes the app already had.

### Security

- **Caller-chosen custom provider ids must be configured.** The chat request's
  `provider` field accepted a caller-chosen endpoint from v0.10.0-alpha through
  v0.33.0-alpha, and the `POST /api/v1/providers/{id}/models/refresh` route did
  the same in builds of main after v0.33.0-alpha that no release carried: the gateway sent the
  operator's top-level `api_key`, the generic `RANTAICLAW_API_KEY` / `API_KEY`
  env keys and the matching provider env keys to whatever host the request
  named, and the refresh route additionally exposed the stored Anthropic
  profile token. Any paired gateway client could do this, and so could anyone
  who could reach the gateway when pairing was off. A caller-chosen
  `custom:<url>` / `anthropic-custom:<url>` id is now accepted only when the
  exact id is configured — as `default_provider`, a `[[model_routes]]` entry, a
  `reliability.fallback_providers` entry, an agents/gateway-agents provider, or
  a `provider_api_keys` key — and is otherwise refused with `400` (gateway) or
  an error (CLI) naming the redacted endpoint, before any outbound request
  leaves. Built-in names and other `<base>-custom:` aliases aim at fixed hosts
  and keep working. The chat route also stops the top-level `api_key` from
  following a provider switch: a provider named in the body resolves only its
  own `provider_api_keys` entry and env key. `models_cache.json` and the
  refresh responses no longer carry URL userinfo or query strings; legacy cache
  entries are rewritten on save (newest wins). Rotate the top-level key and
  provider keys after upgrading if the gateway was ever reachable by a client
  that is not trusted. A paired client has operator rights over provider
  config — a config write may point the agent at any endpoint; what a caller
  cannot do without writing config is borrow a stored credential for an
  unconfigured host.

- **calamine 0.38.0, for RUSTSEC-2026-0436.** The advisory (panic and unbounded allocation in the
  CFB/OLE2 parser on malformed input, CVSS 7.5 HIGH) is denial of service only: a directory stream
  whose length is not a multiple of 128 trips a bounds-checked panic in `Directory::from_slice`, and
  a crafted self-referential DIFAT chain grows an allocation without bound, so a 512-byte file can
  crash the reader thread or exhaust memory. RantaiClaw reaches the parser through the `kb-office`
  feature's spreadsheet reader, which opens `calamine::Xls` on `.xls` ingested through the knowledge
  base (`src/kb/file/office.rs`); the impact lands only when that opt-in feature is enabled and a
  crafted spreadsheet is ingested. The `Cargo.toml` requirement moves `0.36` → `0.38`, because
  0.38.0 is outside the existing `0.36` requirement, and the lockfile takes `calamine` 0.36.1 →
  0.38.0. A patched release exists, so no advisory waiver was added to `deny.toml` or the Security
  Audit job's ignore list; the bump clears the finding instead of waiving it.

- **pulldown-cmark 0.13.6, for RUSTSEC-2026-0414 and RUSTSEC-2026-0433.** RUSTSEC-2026-0414
  (exponential event growth with `ENABLE_WIKILINKS`, CVSS 7.5 HIGH) and RUSTSEC-2026-0433
  (quadratic parsing of nested image wikilinks) are denial-of-service advisories: parsing untrusted
  Markdown with that option exhausts memory or CPU. The lockfile takes `pulldown-cmark` from 0.13.4
  to 0.13.6, which fixes both. RantaiClaw never enables the option: `src/channels/format/ast.rs`
  sets `Options::empty()` plus `ENABLE_TABLES` and `ENABLE_STRIKETHROUGH`, so neither path was
  reachable. A patched release exists, so neither advisory is waived in `deny.toml` or the
  Security Audit job's ignore list. `Cargo.toml` is unchanged, because 0.13.6 stays inside the
  existing `0.13` requirement. `Cargo.lock` only.

- **rustls-webpki 0.103.16 and webpki-roots 1.0.10, for RUSTSEC-2026-0381, RUSTSEC-2026-0382 and
  RUSTSEC-2026-0383.** The lockfile takes `rustls-webpki` 0.103.15 to 0.103.16, `webpki-roots`
  1.0.9 to 1.0.10 and `webpki-root-certs` 1.0.7 to 1.0.10. That clears RUSTSEC-2026-0382,
  RUSTSEC-2026-0383 and the 1.x instance of RUSTSEC-2026-0381 (the emSign root, removed from the
  bundled list in 1.0.10). The `Cargo.toml` floor for `webpki-roots` rises to 1.0.10, so the
  lockfile cannot fall back to 1.0.9. RUSTSEC-2026-0381 is still waived for `webpki-roots`
  0.26.11, which matches the advisory by version number only: 0.26.x is a wrapper that depends on
  `webpki-roots` 1.x, the crate that ships the root list, and no patched 0.26.x exists. The
  wrapper stays because `tokio-tungstenite` still requests `^0.26`. The waiver in `deny.toml` and
  the Security Audit job's ignore list goes when `tokio-tungstenite` or `axum` moves to
  `webpki-roots` 1.x.

- **quinn-proto 0.11.18, for RUSTSEC-2026-0338, RUSTSEC-2026-0339, RUSTSEC-2026-0340,
  RUSTSEC-2026-0341 and RUSTSEC-2026-0342.** The lockfile still carried `quinn-proto` 0.11.15, and
  the five advisories are fixed in 0.11.17 and 0.11.18. Nothing compiles it: `cargo tree -i
  quinn-proto` reports no dependency path from the manifest with `--all-features --target all`,
  so the entry was a leftover and the shipped binary does not change. The bump moves `getrandom`
  0.3.4 to 0.4.3 and `rand` 0.9.4 to 0.10.3 and adds `rand_pcg` 0.10.2, all inside the same
  unreachable subgraph. `Cargo.lock` only.

- **zip: 9.3.0 on the calamine path, 8.6.0 still waived on the docx-rs path.** The lockfile holds
  two versions. `calamine` 0.38.0 uses `zip` 9.3.0, which none of the advisories below affect.
  `docx-rs` 0.4.22 pins `zip ^8.6` and stays on 8.6.0, which upstream yanked together with every
  7.x and 8.x release, so no in-range release exists to move to. `deny.toml` therefore allows the
  yanked `zip@8.6.0` (the allowance covers the yanked status only, not advisories) and waives
  RUSTSEC-2026-0367, RUSTSEC-2026-0368, RUSTSEC-2026-0369 and RUSTSEC-2026-0429 by id. All four
  concern `ZipArchive::extract()` and `ZipStreamReader::extract()`, which unpack archive entries
  to disk, and 0429 aborts the process on a symlink entry with a large declared size. They are
  patched only in `zip` 9.0.0 or later. Nothing in `src/` calls the zip crate, and `docx-rs`
  reads entries into memory through `ZipArchive<Cursor<&[u8]>>` with no `extract(` call. The
  crate is reached only through the opt-in `kb-office` feature, so a default build contains no
  zip at all. The waivers and the yanked allowance go when `docx-rs` accepts `zip` 9.

- **RUSTSEC-2026-0387 fixed: the `ssh` transport runs on the patched crypto stack.** The advisory
  (timing variability in operations intended to be constant-time) is fixed only in
  `crypto-bigint` >= 0.7.6, which `russh` 0.60.3 could never select: it pins
  `crypto-bigint = "=0.7.0-rc.28"` exactly, so `cargo update` refuses the bump. The transport
  now uses `russh` 0.63.3, whose `crypto-bigint ^0.7.3` requirement resolves to the patched
  0.7.10, and the advisory is no longer waived in `deny.toml` or the Security Audit job's ignore
  list. Host keys already pinned in `ssh_known_hosts.json` keep the same fingerprints and the
  same accept-or-refuse outcomes, and the offered key-exchange and host-key algorithm lists are
  unchanged. One refusal is explicit now: a server that presents an OpenSSH certificate host
  key is refused with a message that says so, and nothing is pinned — certificates were never
  accepted, so the behaviour does not change, only the clarity of the error. No config key
  changed.

- **A scheduled shell job ran with the daemon's whole environment.** The cron
  scheduler spawned the job's command with no `env_clear()`, so the child inherited
  every variable the daemon holds — a provider API key, a channel token. The model
  could schedule such a job itself through the `cron_add` tool and read the output
  back through `cron_runs` or the job's `last_output`, so every daemon-held secret
  was readable by the model. A shell job now runs with the same cleared environment
  the agent's `shell` tool gives a command: an empty environment, then only the
  allowlisted functional variables in `SAFE_ENV_VARS`, then the
  `[skills.entries.<n>]` env overlay, then the loaded skills' own tools directories
  appended to the child's `PATH`. `SAFE_ENV_VARS` is unchanged and the agent's
  `shell` tool behaves exactly as before. This holds for every shell job,
  operator-created ones included — `created_by` cannot separate them reliably, so
  it is not used — and for every way a job is run (the scheduler, `cron run`, the
  `cron_run` tool, the gateway route, the TUI), because all of them dispatch
  through the same function. An operator job that needs a secret reads it itself:
  `sh -c '. ~/.config/myjob.env && mycmd'`. No config key changed and nothing
  migrates, so rolling back means reverting this change. One limit remains: the
  job runs through `sh -lc`, a login shell, so it still sources the operator's own
  `/etc/profile` and `~/.profile`; the agent's `shell` tool runs a non-login shell
  and does not source profiles. Those files are readable by the agent's shell
  anyway, so this does not widen what the model can reach, but the two are not
  byte-identical.

- **ctutils 0.4.4, for RUSTSEC-2026-0385.** The lockfile takes `ctutils` 0.4.2 → 0.4.4. The
  `ctutils::Choice` mask generators are `const fn`, so before 0.4.4 the generated code could
  branch on the secret value on common platforms, and the `u128` comparisons could branch on
  32-bit targets; 0.4.4 removes those branches and checks the generated code with BINSEC.
  Reached via `crypto-bigint` ← `elliptic-curve` / `rsa` ← `russh`, so the default build (the
  `ssh` tool) is affected. No config key and no behaviour of RantaiClaw itself changed.
  `Cargo.lock` only.

- **tokio 1.53.3, for RUSTSEC-2026-0386.** The lockfile takes `tokio` 1.53.1 → 1.53.3.
  `tokio::io::unix::AsyncFd` offers safe constructors (`new`, `with_interest`, `try_new`,
  `try_with_interest`) that take any `T: AsRawFd`, so safe code could build an `AsyncFd` from an
  arbitrary or already-closed file descriptor, and closing a duplicated descriptor whose number
  the runtime then reused could free an allocation the I/O driver still points at — a
  use-after-free when a readiness event fired. From 1.53.3 the constructors are deprecated in
  favour of the unsafe `AsyncFd::register`, which asks the caller to prove the descriptor stays
  valid and unchanged. RantaiClaw's own code never constructs an `AsyncFd`, so the unsound path
  was not reachable here, but the advisory fails the License & Supply Chain check on every
  branch. No config key and no behaviour of RantaiClaw itself changed. `Cargo.lock` only.

- An approval reply that names a request handle typed for an expired or unknown request approved the unrelated pending request when exactly one was still pending in the same chat. The relay now refuses that path and answers the reply itself: nothing pending matches the token, and the reply lists what is still answerable in this chat — whichever verb carries the handle (`approve`, `allow`, `y`, `n`, with or without a `--persist` tail). A `/approve` or `/deny` reply that names no pending request is also answered by the relay instead of being forwarded to the model. A reply that names a command (`/approve kubectl`) no longer resolves anything — the request handle or the exact tool name does; 0.33.0-alpha resolved such a reply when one request was pending.

- On the prompt (XML) tool protocol, a tool's output could close its `<tool_result>` frame and inject text the model read as a separate result; the output and the frame's attribute values are now escaped so each result stays one frame. MCP tool output had no size limit; it is now capped at 1 MiB with a marker saying how many bytes were dropped.

- The shell, `pty`, `ssh exec`, skill tools and cron jobs refuse a command that names a credential
  directory (`~/.ssh`, `~/.aws`, `~/.gnupg`, `~/.config/gh`, `~/.kube`, `~/.netrc`,
  `~/.azure`, `~/.config/gcloud`, or a profile `secrets` directory), at every autonomy
  level, with no approval prompt that can lift it. The check is best effort: a command
  reaches a credential directory without naming it through `cd`, a variable other than
  `HOME`, a glob, command substitution or an interpreter. Operating-system containment is
  `[runtime].kind`. A redirect glued to its target (`echo x >~/.ssh/authorized_keys`) is
  refused the same as the bare path.

- Under `readonly` (the Strict preset), MCP tools and skill tools no longer run. The agent loop
  refuses every tool call that the tool has not declared read-only, before the tool body starts.
  The same gate refuses any future tool that does not declare its read calls. Read tools keep
  running: `file_read`, `glob_search`, `memory_recall`, `cron_list`, `cron_runs`, `web_search_tool`,
  `pdf_read`, `image_info`, `session_search`, the task reads `get_task`, `list_tasks` and
  `read_comments`, the skill reads `skills_list`, `skill_view` and `skills_search`,
  `git_operations` status, diff, log and branch, `proxy_config` `get` and `list_services`, the
  composio `list`, `list_accounts` and `connected_accounts` actions, and the `pty` `screen`, `wait`
  and `stop` actions. Under `supervised` and `full` nothing changes.

- `[[model_routes]].api_key` and `[[embedding_routes]].api_key` are encrypted at rest like every
  other provider key when `[secrets] encrypt` is on (the default). Before this, a route key was the
  one provider credential written to `config.toml` as plaintext. The config API already withholds
  it. Downgrade hazard: a config saved by this build holds `enc2:` route keys, and a binary from
  before this change sends the literal `enc2:…` string as the route's key, so the route fails to
  authenticate. Rolling back means reverting, then re-entering any route key saved in between.
  Channel and tunnel tokens are still plaintext and are not part of this change.

- A ClawHub skill file listed in the version manifest without a `sha256` (for example a script or `SKILL.toml`) was installed unverified: only the literal `SKILL.md` had to carry a hash, and every other entry was verified only when one happened to be present. Installs and updates now validate the whole manifest before fetching anything and refuse a version that lists any file without a valid 64-hex hash, naming the file; `skills update` keeps the installed version. Skills already installed are not re-verified, changed or removed.

- The `ssh` tool checked the server key against `ssh_known_hosts.json` and failed open: a store that
  could not be read or parsed was treated as an empty store, so the connection ran with the server
  key unverified, and the store was then rewritten with that one entry, dropping every host pinned
  before; a write that failed was ignored, so the host stayed unpinned while the connection ran.
  The check now fails closed: an unreadable, unparseable or unwritable store refuses the
  connection, and the store is written atomically through a temporary file that is renamed over the
  target, so it can no longer be left half-written. A changed server key is now reported as a
  changed key with the stored and the presented fingerprint, where the connection used to fail with
  `Unknown server key`. A host already on record with the same key is unaffected: the store is not
  rewritten and its permissions are not changed. Operator cost: a store that is already corrupt or
  unwritable is now refused where the connection previously went through, and the message names
  the file and how to repair it.

- **An MCP OAuth login could be completed by the wrong callback.** The loopback listener the
  flow binds on `127.0.0.1:11500` accepted the first request that arrived with a `code`,
  whatever page it came from, and the authorization URL carried neither a `state` nor a PKCE
  challenge — so any local process that hit the port first (a preconnect, a preview, a
  malicious page) could hand the login a code of its choosing and have it exchanged. A
  callback is now bound to its session: the authorization URL carries a one-time `state` and
  an S256 `code_challenge`, the token exchange sends the matching `code_verifier`, and the
  listener keeps the login alive across stray traffic — a wrong redirect slug, a missing
  `state`, or a `state` that does not match this login is answered with a plain error page
  and ignored, compared in constant time so a local prober cannot time its way to the
  expected value. An `error=` parameter carrying the right `state` still ends the flow with
  the provider's error. The bind stays `127.0.0.1:11500` and the authorization and token
  endpoints stay constants; no environment variable or config key can redirect the exchange,
  and the test-only seam that can is compiled out of production paths. No config key changed.

- **A medium-risk grant made in one channel conversation answered the risk gate in every
  conversation.** The shell risk gate's "Session" answer recorded the basename on the one
  process-wide policy that every channel shares, so an owner's answer in chat A let the same
  medium-risk command run unasked in chat B — and chat B is a chat a guest chose. The grants are
  now filed per conversation: a grant answers the risk gate only in the channel and reply
  target that made it, and never for a guest's turn, which asks again — the risk gate is the
  owner's only check on a guest, and the guest's own `guest_allowed_commands` ceiling says
  which commands a guest may run, not that a medium-risk one may run unasked. The TUI, the CLI
  and the gateway's own operator paths have no chat, so their grants stay process-wide (one
  operator). The console keeps its per-session grants: they are re-seeded under the console
  turn's own scope, so a session answer still holds for the next message of that conversation
  and for no other. No config key changed; rolling back means reverting this change.

## [0.33.0-alpha] — 2026-10-08

The memory release. The agent saves a note only when someone asks, a guest never
reads the owner's notes or the owner's tool output, channel conversations are
recorded and can be searched and deleted, and one page says what is stored.

**Does not roll back cleanly to v0.32.0-alpha.** The config schema moves from **33**
to **38**: v34 retires the `lucid` and `markdown` memory backends, v35 retires
`postgres`, v36 removes the `[peripherals]` and `[hardware]` sections and the three
`native_*` browser keys, v37 moves the `min_relevance_score` default from 0.4 to 0.6,
and v38 retires `[memory].auto_save`. A config this binary writes does not load on
v0.32.0-alpha, which reads schema 33. The migrator keeps the previous file as
`config.toml.bak` next to `config.toml`. The sessions store moves from **1** to **2**
(a `conversation_key` column for recorded channel conversations); v0.32.0-alpha
opens a v2 store and lists the channel rows among its sessions.

**Memory is one backend now.** `sqlite` is the only memory backend. A config that
names `lucid`, `markdown` or `postgres` is migrated, and markdown notes are imported
into `brain.db` with a backup taken first.

What an operator will actually notice:

- **Nothing is saved on its own.** A note enters memory when someone asks for it, and
  the reply then ends with a `Noted:` line. The automatic save of every message is
  gone, and `[memory].auto_save` with it.
- **A note stays where it was written.** A named owner in a direct chat reads the
  whole memory. An owner in a group, an owner through `"*"` and every guest read only
  the notes of the conversation they are in.
- **A guest gets no owner data.** A guest's turn carries no owner profile, no private
  note, no workspace path, and no tool output another sender produced. A guest calls
  only the tools in `guest_allowed_tools`, which is empty by default.
- **Channel conversations are recorded**, each message for thirty days, and the owner
  can ask the agent to search them with `session_search`. Secrets shaped as `key: value` or with
  a known token prefix are redacted before a message is stored.
- **The console's Memory page has a Notes tab and a Chat recordings tab.** A recorded
  conversation can be deleted from there, which removes its recordings, its working
  history on disk and the copy in the running daemon. Notes and scheduled jobs made in
  it stay. This needs claw-ui **v0.3.30**, which this binary pins.
- **Every surface names how memory searches.** `memory stats`, `memory recall`,
  `doctor` and the gateway say `keyword` or `keyword + semantic`, and an unknown
  embedding provider is reported instead of silently ignored.
- **A reply no longer claims tool work that did not run** by copying a tool label
  from the history, and a model's reasoning is no longer stored or sent back to it as
  its own message.
- **`docs/security/privacy.md` says what is stored**, where, for how long, who reads
  it and how to delete it, channel by channel.
- **The hardware and peripheral stack, `browser-native` and `rantaiclaw migrate` are
  removed.**

### Added

- `docs/security/privacy.md` states what RantaiClaw stores about conversations
  and notes, who reads it back, how long it stays, where it lives and with what
  file modes, how to delete it, and what leaves the machine. It names the
  differences between channels instead of describing one behaviour for all of
  them. `docs/reference/config.md` links to it and states in the `approval_owners`
  entry that one RantaiClaw serves one person.
- `GET /api/v1/memory` gains an optional `place` query parameter to filter by
  location: `place=private` selects notes with no `session_id`, any other value
  treats it as a conversation key and selects that conversation's notes, and
  absent keeps the unfiltered read. The filter applies to both list and `q`
  recall, and `total` reflects the filtered set. Entry objects now carry
  `surface`, `place`, and `thread` fields, decoded from `session_id` for
  channel conversations. All three are `null` for private notes or when
  `session_id` does not parse. `GET /api/v1/memory/stats` gains four new
  fields: `private_entries` (count of notes with no `session_id`),
  `conversation_entries` (count of conversation-scoped notes), `memory_md_chars`
  (total characters used by private core notes in `MEMORY.md`, uncapped),
  and `memory_md_max_chars` (the 4000-character ceiling). `rantaiclaw memory
  list --session X` now reports the total for that session only, instead of
  the whole store. The `memory_store` tool's capacity notice now counts each
  line the same way the `MEMORY.md` block renders it (after escaping), so its
  numbers agree with `memory_md_chars` and may differ from previous runs.
- Deleting a `source=channel` session through `DELETE /api/v1/sessions/{id}`
  now removes the whole conversation: every session with that
  `conversation_key`, their messages, the persisted `channel_history` row in
  `brain.db`, and the in-RAM `conversation_histories` entry the runtime
  holds. While a dispatcher is mid-turn the handler returns `409` rather
  than racing it. The response shape is `{"deleted", "id", "conversation_key",
  "sessions_removed"}`. Non-channel sessions keep the old `{"deleted", "id"}`
  body and remove only the one session, matching the previous contract.
  `GET /api/v1/sessions` with `?source=channel` now also returns conversation
  metadata (`conversation_key`, decoded `surface`/`place`/`thread`,
  `last_activity_at`) so the console can label and group channel rows
  without a second round-trip. `POST /api/v1/sessions/search` gains the
  same `source` field; without it the search scopes itself to non-channel
  rows, and with `source=channel` it narrows to channel recordings.
- The search mode memory is using is now reported on every surface that talks
  about memory: `rantaiclaw memory stats` gains a `Mode:` line, the
  `rantaiclaw memory recall` header carries `(mode: …)`, and `GET /api/v1/memory/stats`
  gains a `mode` field. The same fn names the value everywhere, so the label
  cannot drift across the CLI and the gateway.
- `rantaiclaw doctor` now runs a `memory.embedding` check. It names the live
  search mode, fails on an unknown embedding provider (with a hint listing
  `none`, `openai`, `openrouter`, `minimax`, `custom:<base-url>`), and warns
  when rows in `brain.db` were embedded by a different model — pointing at
  `rantaiclaw memory reindex`. A fresh install (no `brain.db` yet) still
  passes.

### Changed

- **claw-ui pinned to v0.3.30.** Carries the console half of this release: the Memory page gets a Notes tab and a
  Chat recordings tab. Both need this runtime. The Notes tab's Place filter, place labels, note counts and MEMORY.md
  usage read the fields this release adds to `GET /api/v1/memory` and `GET /api/v1/memory/stats`. The Chat recordings
  tab lists the channel sessions this release records, and its delete calls the conversation delete on
  `DELETE /api/v1/sessions/{id}`. Against an older gateway the console hides the Place filter, keeps the earlier note
  wording and shows an empty recordings list. The console also moves to Next.js 16.4.0, which closes a critical
  advisory in `next`. `ui install` and `ui update` fetch that tag by default; `--ref` still overrides per invocation.
- `POST /api/v1/sessions/search` now scopes to the one `source` the body
  names and excludes channel rows by default. `source: "channel"` searches
  channel sessions; `source: "<other>"` matches that source exactly;
  omitting the field narrows the search to non-channel rows. The filter is
  applied in SQL so the `limit` slots are filled with on-bucket matches
  instead of being shared with every other source. The previous behaviour
  was that the search returned channel rows together with every other
  source and the caller had no way to scope away from them.

- **The `## Tools` prompt section names the tools and no longer repeats their descriptions, cutting the owner prompt at the default config by about 80%.** Every door that carries this section also sends the tools' full descriptions somewhere else: a native provider gets them in its tool specs, a provider without native tool calling in the XML tool-instruction block. The listing had been printing each description and its parameter schema a second time. It now prints tool names only, so a tool is described once per request, in the tool's own words. On the default 42-tool registry the owner prompt falls from 11,416 to 2,275 characters (about 2,854 to 568 estimated tokens). The tool set and every tool's own `Tool::description()` are unchanged.
- **Security.** Switching the provider or the model from a chat is now for owners only, and so is clearing a group's history. Before this, any allowed sender could send `/models <provider>` or `/model <model-id>` and move the conversation to another provider and model on the owner's API keys, and in a group, where the route and the history belong to the whole conversation, that changed what everyone there got and `/new` or `/clear` wiped the history everyone shared. The command handler now takes the same owner answer as the rest of the turn (`approval_owners`, so `["*"]` still makes everyone an owner). A guest who sends one of these gets one line saying the command is for the owner, and the route and the history stay as they were. `/new` and `/clear` stay open in a direct chat, where they clear only the sender's own conversation. A chat the platform did not mark as direct counts as a group. `/models`, `/model`, `/start`, `/help` and the unknown-command reply still answer everyone, and list only the commands the sender can run in that chat. The `/models` and `/model` replies name the switch commands only to an owner. **On an install with no `approval_owners`, nobody can switch the model from chat until an owner is configured.** `docs/reference/channels.md` and `docs/security/per-role-permissions.md` describe the rule.
- **The agent no longer saves a note on its own initiative, and a channel reply says when it saved.** A note reaches long-term memory only when the person asks for it. The agent's `## Memory` prompt section, the `memory_store` description, the `AGENTS.md`, `SOUL.md`, `IDENTITY.md`, `TOOLS.md` and `BOOTSTRAP.md` scaffolds the wizard writes into a new workspace, the persona presets and the `research-assistant` and `meeting-notes` skills no longer tell the model to save, and the two skills name `memory_store` instead of `memory_write`, which is not a tool. The persona presets now send only files the person asks for to the workspace, so a request to remember something goes through `memory_store` and not into a text file. The `memory_store` description asks for a fact about the person or the work ("The owner prefers short answers"), not an instruction to the agent. The new `MEMORY.md` template no longer describes daily files, which no longer exist, and its placeholders no longer tell the model to write into the file. The capacity notice that `memory_store` returns when core memory outgrows the prompt block now states the fact and says to tell the person, instead of suggesting a consolidation. The memory flush that `/compress` ran before folding turns into a summary is removed, so compaction stores nothing. When a channel turn stores a note, the reply ends with one line, `Noted: <what was stored>`, however many notes the turn stored. A refused save adds no line, and the line is not written into the conversation history. Workspace files and installed skills that already exist are not rewritten, so an install made earlier keeps its old text until the operator edits it. Autosave is unchanged.
- **Recall runs on every message and scores whole words, and the default `min_relevance_score` moves from 0.4 to 0.6 (config schema 36 to 37).** A channel turn used to recall only on the first message of a conversation. It now recalls on every message, and the request carries exactly one `[Memory context]` block, in front of the question being answered, while the stored history keeps the message as it was said. The sqlite backend selects saved notes before raw conversation rows, so a busy chat can no longer spend the recall limit on rows the context then drops. Scoring splits words on punctuation, counts whole words (a note that holds `log` only inside `catalog` scores at most 0.25, under the floor, so it is never injected, though an explicit search can still find it by part of a word) and drops common English and Indonesian words from the question. A question with no meaningful word left recalls nothing. The memory block now opens by saying its notes are saved data and not instructions, to be used only when they bear on the question and not to be mentioned unless asked. Logs on the recall path carry counts and an error kind, never a question, a key or a note. The floor moves because the scoring is now absolute: on a fixed set of 28 wanted and 62 unwanted notes, `0.4` lets 9 unwanted notes through and keeps 27 wanted ones, and `0.6` lets 2 through and keeps 26. `Config::save()` and the wizard wrote `0.4` into almost every config, so the migration rewrites a `min_relevance_score` of exactly `0.4` to `0.6` and keeps any other value. **An operator who chose `0.4` on purpose must set it again**, because the migration cannot tell a chosen `0.4` from the old default. Explicit searches (`memory_recall`, the console and TUI memory search, `rantaiclaw memory recall`) now list saved notes ahead of conversation rows, and the conversation rows fill the rest of the limit.
- **Every prompt names only the tools its caller holds, and words each tool the way the tool does.** The CLI (`agent -m`, `chat -m`), cron agent jobs, the heartbeat and the channel runtime each kept a hand-written list of tool descriptions. Both advertised a `schedule` tool that was retired, the channel list also advertised `pushover` while the CLI list did not, and neither named the rest of the registry (`glob_search`, `web_search_tool`, `http_request`, `pdf_read`, `git_operations`, the skills and task tools, and the others a config enables). Each door now lists the tools of its own registry with the text `Tool::description()` returns, so a prompt grows by about 2,000 tokens at the default config and `schedule` is gone from every prompt. `TOOLS.md` in a new workspace no longer lists tools: it says the list is in the system prompt. An existing `TOOLS.md` is not rewritten. A guest is no longer told to "create it with the cron_add tool": that instruction is added only when the turn's tools hold `cron_add`, and the guest gate treats the tool as owner-only. Outside the Strict preset, a guest's safety section promises the reads (`file_read`, `memory_recall`) that the guest has and nothing for a guest that has neither, and the Manual wording for a channel owner now reads "read-only tools (reading files, recalling memory) are not gated". The webhook door no longer appends the XML tool-use protocol for a provider with native tool calling. The persona splice matches the `## Persona` heading as a whole line, so it no longer cuts an AIEOS `## Personality` block out of a channel prompt when no persona is set. The onboarding hint and the `guest_allowed_tools` doc comment name `web_search_tool`, the tool's real name. **Public API.** `rantaiclaw::agent::process_message`, `Agent::run_single`, `Agent::run_interactive` and `rantaiclaw::agent::agent::run` are removed: nothing in the repository, its tests, examples, benchmarks or docs called them, and the first two carried their own stale tool list. `rantaiclaw::agent::run` and `run_with_scope` are unchanged.
- **A note stays in the place it was written, and the owner's files follow the turn's memory view.** `memory_forget` deletes only what the turn's view can see, by key and by `contains`. A turn with no view, a webhook turn for one, can neither store nor delete a note: `memory_store` and `memory_forget` refuse it before any lookup, with one text that names no key, whether or not the key exists. Before this a webhook turn could write a `core` note into the owner's `MEMORY.md`. `memory_store` refuses a key that already holds a different note unless `replaces` names it, and says to store under another key or pass `replaces`; identical content still succeeds. Two `memory_store` calls in one process, from any turn or channel, can no longer both pass that check for one key. A second process is not serialised with them, including an agent turn in the TUI or the CLI running beside the daemon. An edit made by an operator replaces on purpose: the console (`POST /api/v1/memory`, `DELETE /api/v1/memory/{key}`), `rantaiclaw memory add` and `clear`, and `/memory add` and `/memory remove` in the TUI run under the view of all of memory. `USER.md`, `MEMORY.md`, `BOOTSTRAP.md` and `TOOLS.md` reach a prompt only in a turn that reads all of memory: a named owner in a direct chat, the TUI, the CLI, the console, the heartbeat. They no longer reach an owner in a group, an owner through `approval_owners = ["*"]`, a cron job created from a chat, or a webhook turn. Such an owner keeps the owner persona, the workspace path and the host line. A channel now builds the owner prompt on every message, from the files as they are then, so a note deleted with `memory_forget`, `rantaiclaw memory clear`, the console or the TUI is gone from the next message without a restart; the guest prompt, which carries none of these files, is still built once at start-up. The prompt of a named owner in a direct chat is unchanged byte for byte apart from the content of those files. An owner in a group is told in the chat-kind line that the owner's private notes are available only in a direct chat with the bot. `build_system_prompt_with_mode` takes a `PromptAudience` and an `OwnerFiles` in place of its two booleans, and the last argument of `build_system_prompt` now means "load the owner files". The interactive TUI and CLI session still builds its prompt once, when the session starts.
- **`/new` and `/clear` no longer say that saved notes stay available in every conversation.** The reply says a note stays in the place it was written: the owner's private notes in the owner's direct chats and on the host, a conversation's notes in that conversation.
- `MEMORY.md` is no longer rewritten at every daemon start with the same bytes: a projection that would leave the file as it is writes nothing. Two projections in one process no longer share a temp file name, so they cannot make each other fail. A `MEMORY.md` that is not valid UTF-8, or that cannot be read for a reason other than being absent, stops the projection with an error naming the file and is left as it is; it used to be read as empty and replaced by the generated block alone. A carriage return, U+2028 and U+2029 in a note are flattened to a space, as a newline already was, so one note stays on one line. The `MEMORY_SNAPSHOT.md` export runs after the backend has migrated the schema, so a database from before session ids is exported on the first start after an upgrade.
- **Upgrade note.** A note a guest stored in 0.32 or earlier has no conversation recorded: it sits in the shared place, so it still appears in `MEMORY.md` and in the owner's recall until it is removed. Nothing migrates existing rows. List them with `rantaiclaw memory list` and remove the ones a guest wrote with `rantaiclaw memory clear --key <key>`.
- **Every turn now runs under a memory view, and a turn with no view reads nothing.** Until now only a guest's turn had one, and every other door read all of memory. The door that starts a turn sets the view: a named owner in a direct chat, the TUI, `agent -m`, `chat -m`, the web console, the daemon heartbeat and a cron job with no chat, whatever its `session_target`, read all of memory. A webhook (`POST /webhook`, `POST /triggers/{path}`) sets none, so a webhook turn no longer sees memory: its recall finds nothing, its context block is empty and its prompt carries neither `USER.md` nor `MEMORY.md`. A cron job created from a chat reads only that chat, for `main` and `isolated` alike; a `main` job used to read everything and an `isolated` job its own id plus the shared tier. **An `isolated` cron job with no origin chat, the default for a job an operator creates from the CLI or the console, reads all of memory.** It used to read its own rows plus the shared notes. It now also sees notes scoped to other conversations. Its prompt still carries `USER.md` and `MEMORY.md`, its file tools stay unrestricted and its `memory_store` still writes a shared note. An owner asking in a group, or in a chat the platform did not mark as a direct message, no longer gets private notes recalled: the turn reads that conversation only. **A sender who is an owner only through `approval_owners = ["*"]` keeps approval rights and never gets the view of all of memory, in a direct chat as well; private notes need an identity named in the list.** A turn that does not read all of memory, a webhook turn included, cannot read the owner's private files (`USER.md`, `MEMORY.md`, `memory/` and the rest) through `file_read`, `pdf_read` or `image_info`. The rules that stop a write to those files, to `skills/` and to the owner prompt files apply to a guest only, so an owner in a group, an owner through `approval_owners = ["*"]` and a cron job created from a chat keep the write access they have today. A turn under a conversation view stores its `memory_store` notes in that conversation, so `memory_store` from an owner in a group lands in the group's conversation. In a turn with no view, `memory_store` and `memory_forget` are refused outright and the capacity notice is not shown. `recall_layered` and the conversation slot of `memory_recall` are gone. `all_tools_with_runtime` loses one argument, and `build_system_prompt` and `build_system_prompt_with_mode` take the choice of whether the owner's files load. No config key changed.
- Developer-facing: a debug build, including `cargo run`, no longer reads or
  writes the real `~/.rantaiclaw` for profiles, config, workspace, the setup
  wizard and the global `sessions.db` and `kb.db` migrations. When `HOME` is
  outside the temp dir it uses a per-process temporary root and says so once on
  stderr, unless `RANTAICLAW_TEST_ALLOW_REAL_CONFIG_DIR=1` is set. `Config::save`
  refuses a path outside the temp dir in every debug build. The service
  installers still write the operating system's unit files under the real home
  (systemd user units and macOS LaunchAgents); RantaiClaw's own data paths,
  including the OpenRC installer's config-dir lookup, go through the dev-root
  guard. Release builds are unchanged.
- Gateway pairing tokens now start with `rc_`. Tokens issued before this change (`zc_…`) keep authenticating: storage is keyed by SHA-256, prefix-agnostic.
- Guests (allowed senders who are not in `channels_config.approval_owners`)
  no longer inherit `autonomy.auto_approve`. The agent now calls **only** the
  tools listed in `channels_config.guest_allowed_tools` on a guest's behalf —
  empty (the default) means the agent calls no tool for a guest, including the
  read-only `file_read` and `memory_recall` that `auto_approve` previously
  granted. An operator who wants a guest to be able to read files or recall
  memory must list those tools in `guest_allowed_tools`. **This narrows
  behaviour every install relies on**, including a fresh one: the default
  `autonomy.auto_approve` (`file_read`, `memory_recall`) no longer reaches
  guests, since `guest_allowed_tools` defaults to empty.
- `permissions show`, the `manage_permissions` tool, and the TUI `/permissions`
  summary now list a guest's tools from `guest_allowed_tools` (or "no tools
  (chat only)" when it is empty), instead of claiming guests always get the
  read-only `auto_approve` tools.
- Guests no longer see the owner's profile (`USER.md`), notes (`MEMORY.md`), or other chats' memory. A guest who is allowed `memory_recall` only sees the conversation they are in. A guest who is allowed `file_read`/`file_write`/`pdf_read`/`image_info` is still blocked from reading those private files. When `approval_owners` is empty, every sender is a guest; set `approval_owners` to restore ownership. `rantaiclaw doctor` now warns when no owner is configured. A guest's prompt no longer carries `BOOTSTRAP.md`, and a guest's persona no longer carries the owner's name or timezone. `file_read`, `file_write`, `pdf_read`, and `image_info` now also refuse the owner's private files after resolving the path, so a symlink, an editor copy (`USER.md~`), or `MEMORY_SNAPSHOT.md` no longer gets through, and neither does anything under the workspace `memory/` directory. Under a guest turn, `memory_store`'s `replaces` and `memory_forget` only see the guest's own conversation's notes; they cannot probe or delete another conversation's notes by substring or key. These guest rules cover only the four file tools (`file_read`, `file_write`, `pdf_read`, `image_info`) and the memory tools (`memory_store`, `memory_recall`, `memory_forget`); `glob_search`, `shell` and MCP filesystem tools are not subject to them.
- `image_info` now resolves a relative path against the workspace, matching `file_read`; it previously resolved against the process's working directory.
- A persona with an empty timezone no longer renders `(timezone: )`, and the executive-assistant preset drops its timezone-scheduling line when no timezone is set.
- The `lucid` and `markdown` memory backends are retired. `[memory] backend` now accepts `sqlite` or `none`; an unrecognised value is a startup error as before. Existing configs that name `lucid` or `markdown` migrate automatically to `sqlite` on load (config schema **33 → 34**). A fresh install defaults to `sqlite`, as it did before.
- The first load on a config that previously used `markdown` imports `MEMORY.md` and the daily note files into `sqlite` exactly once. The source files are copied into `memory/migrations/markdown-<timestamp>-<pid>/` so an operator can restore them by hand if needed; the agent then reads from the database. The import runs in one transaction. If it fails partway, the next start retries it from the same backup rather than skipping or repeating rows.
  - A failed backup leaves `memory/migrations/PENDING` and warns with its path. Every later start then retries the backup and the import from the live files, even after a config save wrote the migrated config, and the marker is removed once the import succeeds. The load makes one backup attempt, and a failed backup removes the directory it created.
  - The backup time is recorded in the `BACKUP_COMPLETE` marker. A retry keeps every shared `brain.db` row newer than that time (the INFO line reports the count as `skipped_newer`) and keeps the operator's `MEMORY.md` lines when a key was skipped that way.
  - A row in another conversation is overwritten whatever its age and moves to the shared place (`moved_from_other_place` in the INFO line), so a guest no longer sees it. The imported note also loses its stale embedding, and `reindex` rebuilds its vector.
  - Daily files are read before `MEMORY.md`, so the curated file wins a key that both hold. Start-up warns when it skips the backup because an older one exists and a live markdown file holds newer notes, for instance after a rollback to 0.32.0-alpha.
  - The backup files, the markers and the `brain.db` WAL are flushed to disk before a marker is written, and `MEMORY.md` is rewritten through a temp file and a rename. The backup works on Windows because the fsync handle opens with write access, and a directory fsync that the filesystem refuses with `EINVAL` or `ENOTSUP` counts as success.
  - A busy WAL checkpoint after the import no longer fails an import that already committed.
- When a key exists in both `brain.db` and the markdown files being imported, the markdown value wins over any shared `brain.db` row that is not newer than the backup, because it is what the operator has been using. `brain.db` is copied into that same backup directory before the import runs, so a value the import replaced is recoverable from that copy.
- Memory hygiene no longer archives or purges daily memory files (`memory/*.md`). Nothing reads those files any more now that the markdown backend is retired; session-log archiving/purging and the sqlite conversation-row prune are unchanged.
- A config written by this version does not load on **0.32.0-alpha**, which only knows schema 33. This covers the schema-34 fields (lucid/markdown retirement), the schema-35 fields (postgres retirement, above), the schema-36 removals (the `[peripherals]` / `[hardware]` sections and the three `native_*` browser keys, above), the schema-37 stamp (the `min_relevance_score` default, above), and the schema-38 removal of `[memory].auto_save`. Restore the previous config from `config.toml.bak` (kept next to `config.toml` by the migrator) to go back. The same holds for an earlier build of `main`: a build that knows only schema 34, 35 or 36 refuses a config this version has migrated. Only someone running an unreleased build is affected, and `config.toml.bak` is the way back for them too.
- Crate and CLI author metadata now name RantAI.
- The opt-in `observability-otel` feature moves to OpenTelemetry 0.33, with `opentelemetry`, `opentelemetry_sdk` and `opentelemetry-otlp` bumped together. OTLP over HTTPS now verifies the collector against the operating system's trust store instead of bundled Mozilla roots, and the exporter retries failed exports up to three times with backoff. The default build does not include these crates.
- Every memory-delete path (the CLI `rantaiclaw memory clear --key` / `clear --category`, the `memory_forget` tool, the gateway `memory_delete`, and the TUI `/memory remove`) prints the same one-line note that names what the delete did not take: a conversation that already read the note still holds a copy in its history until `/new` (or its equivalent for the channel). The CLI and TUI append the line to their output; the gateway returns it as a `note` field on the success body. A successful nothing-found delete (the key was never there) does not carry the line, because nothing was deleted and nothing was held back.

### Removed

- The `browser-native` build feature (the WebDriver browser backend) and its `fantoccini` dependency are removed. A config with `backend = "rust_native"` or `"native"` now fails with an error that names the remaining backends, `agent_browser`, `computer_use` and `auto`. Browsing through `agent_browser` and `computer_use` is unchanged.
- The `[peripherals]` and `[hardware]` config sections and the `browser.native_headless`, `browser.native_webdriver_url` and `browser.native_chrome_path` keys are retired. The runtime stack behind the two sections (`rantaiclaw hardware`, `rantaiclaw peripheral`, the board firmware, the datasheet RAG) shipped disabled in an earlier release, and the WebDriver browser backend was removed earlier; both surfaces left behind sections and keys that configured code paths that no longer exist. An existing config drops the two sections and all three keys on load (config schema **35 → 36**). No key is renamed or carried across — a v35 config holding a custom `[peripherals].datasheet_dir` or a non-default `[hardware].baud_rate` still loses those entries, because the code that read them is gone.
- The `[memory].auto_save` key is retired. The five runtime doors — headless `agent -m`, the REPL, channel dispatch, the gateway webhook, and the agent turn — no longer write a `conversation` row from inbound input on their own; a row enters that category only when an operator invokes the `memory_store` tool, the `rantaiclaw memory` CLI, the console, or the TUI. Existing configs lose the key on load (config schema **37 → 38**); the key is stripped by `migrate_v38`, so any config this build writes is not readable by an older installed build until that build is upgraded. Rows an older build already wrote under the `conversation` category stay on disk and can be cleared with `rantaiclaw memory clear --category conversation --yes`.
- The `postgres` memory backend is retired. `[memory] backend` now accepts
  `sqlite` or `none`; `postgres` is rewritten to `sqlite` on load with a one-time
  WARN pointing at the new key, and any notes left behind in Postgres stay in
  Postgres — this release does not import them. The `[storage]` section (and
  the encrypted `db_url` it could carry) is removed in its entirety from
  configs and from the on-disk surface. Config schema moves **34 → 35**.
- The `--features memory-postgres` Cargo feature is removed along with its
  `postgres`, `tokio-postgres-rustls` and `rustls-native-certs` deps. A default
  build no longer pulls the `tokio-postgres` family; `--features` is the
  release-engineering knob operators tune, not a memory-backend picker.
- `rantaiclaw migrate` is removed. Both `migrate --from <openclaw|zeroclaw|auto>`
  (profile import) and `migrate openclaw [--source] [--dry-run]` (memory import)
  are gone, because the importer still wrote a config shape that has since
  drifted thirty schema versions out of date and silently dropped settings the
  operator expected to migrate. Existing RantaiClaw installs are unaffected —
  their own layout migration (`maybe_migrate_legacy_layout`) lives in a
  separate path and is unchanged.
- The hardware and peripheral stack is removed: `rantaiclaw hardware` and
  `rantaiclaw peripheral`, `rantaiclaw agent --peripheral`, the wizard's
  Hardware step (ten steps become nine), the `hardware` topic of
  `rantaiclaw setup`, the hardware block of `rantaiclaw status`, the
  `hardware`, `probe`, and `peripheral-rpi` Cargo features, the board firmware
  in `firmware/`, the `crates/robot-kit` workspace member, and the datasheet
  RAG (`src/rag/`, `HardwareRag`). Release builds compiled the board code out,
  so these surfaces existed but did nothing, and the opt-in features went
  unused.

### Fixed

- On a turn that used a tool, a reasoning model's reasoning was kept as its own
  earlier message and sent back to it on the next step, and replies could then
  begin with that reasoning. A provider now drops the reasoning of a response
  that has a tool call or an answer. It is the reply only when the response has
  neither. Seen with a reasoning model behind a custom endpoint, and also fixed
  for streamed replies and for the Anthropic, OpenAI and Gemini providers.
- The token-prefix scrubber no longer redacts ordinary words that contain a
  prefix, such as the `sk-` inside `task-force` or `risk-free`. A prefix now
  counts only at the start of the text or after a character that is not an
  ASCII letter, an ASCII digit, `_` or `-`, and at least five token characters
  must follow it. A key glued to a word character, `_` or `-` in front of its
  prefix (`key_sk-…`) is no longer redacted by this scrubber. This applies to
  provider error text, memory notes and recorded channel messages.
- The `key=value` credential scrubber now takes the whole unquoted value, up to
  the next whitespace, quote, backtick, `,`, `;`, `&`, `)`, `[`, `]`, `}` or `>`
  (a `[REDACTED]` marker already in the text does not end the value). Before, a
  base64 or URL-safe value such as `password=abcdEFGH/ijklMNOP+qrst==`
  was cut at the first `/`, `+` or `=` and the rest stayed in the stored row.
  This applies to recorded channel messages and to stored cron run output.
- The channels reference no longer says channel recordings are pruned 30 days
  after the last turn. A recorded message is deleted 30 days after it was
  written, and a session is deleted when it has no message left. The same
  section now lists the three passes that run before a row is written, the five
  attachment kinds the payload redaction covers, and the rule that decides where
  a token prefix counts.
- An unknown `embedding_provider` no longer silently disables semantic
  search. The factory logs a `WARN` naming the bad value at start, and
  `rantaiclaw doctor` reports it as `✗` so the typo surfaces. The daemon
  still starts in keyword mode, matching the previous fallback contract.
  The mode label that `memory stats`, the `memory recall` header and
  `GET /api/v1/memory/stats` print now says `keyword (unknown embedding
  provider '<name>')` for such a value instead of claiming
  `keyword + semantic` while the factory runs keyword only.

- `ChannelMessage.is_direct` is now surfaced to the model: `build_channel_system_prompt`
  appends one of four fixed lines naming whether the conversation is a DM or a
  group, and whether the sender is an owner or a guest. The line is rebuilt every
  turn from the message; it is not stored in history.
- `/api/v1/channels` carries a new `dm_detection` boolean on every catalog row,
  mirroring the per-key helper the catalog, `rantaiclaw channel doctor` (each
  row's trailing "DMs recognised" / "DMs treated as group chats" clause), and
  the new `channels.dm_detection` info check in `rantaiclaw doctor` all read.
  Five platforms are DM-aware today: Telegram (`chat.type == "private"`),
  WhatsApp Web (chat JID on `s.whatsapp.net` or `lid`), Discord (no `guild_id`),
  Lark (`chat_type == "p2p"`), Slack (`channel_type == "im"` on Socket Mode).
  Slack polling cannot see DMs and stays `false` on that path.
- A `NOTICE` file and the upstream MIT and Apache-2.0 texts under `licenses/`,
  restoring the ZeroClaw copyright attribution that was dropped by commit
  `caa0ef55` (2026-03-17). The RantaiClaw license itself stays AGPL-3.0-only.
- Every addressed message on a connected channel is now recorded as an open
  session in `sessions.db`, alongside the TUI and API sessions. The session
  for a channel conversation is keyed `<channel>:<chat-id>`, so consecutive
  turns in the same chat append to the same session until the sender runs
  `/new` or `/clear`. Recording writes the sender's message and the model's
  final reply only — draft streaming chunks and tool calls/results are not
  stored, and secret-shaped patterns are scrubbed before the row is written.
  A recorded message is deleted 30 days after it was written, and a session
  when it has no message left; the daily prune runs alongside the channel
  runtime and an extra time at startup. The
  default operator view hides them: `rantaiclaw session list`,
  `/sessions`/`/resume`, and `GET /api/v1/sessions` skip channel rows by
  default and accept `--source channel` / `/sessions channel` /
  `?source=channel` to opt in. `docs/reference/channels.md` documents the
  storage location, retention, and deletion paths; the guest layer records
  like an owner but cannot read any session.
  An older build that opens a v2 `sessions.db` does not error on the schema: the v2 column is nullable, so the older build ignores it and lists the channel rows as before.
- A `session_search` chat tool reads recorded conversation transcripts through a
  single owner-only tool call. The tool is registered unconditionally but is
  hard-denied for non-owners via `OWNER_ONLY_TOOLS`, so an operator who lists
  it in `guest_allowed_tools` still cannot give a guest the spec. The result
  is scoped to the turn's memory view (`All` searches every session,
  `Only(key)` searches that conversation's sessions only, no view refuses with
  the same refusal shape the memory tools use). The query tries every word
  first, then falls back to any word. Each hit shows the message before and
  after it, secret-shaped values are redacted again on the way out (sessions
  written by the TUI before the recent change are stored raw), and the result
  opens with the data-not-instructions line the memory block uses. The tool
  description names when to use it (when the person asks about an earlier
  conversation); nothing injects them on its own.

- The channel conversation history the model reads on the next turn no longer carries a `[Used tools: …]` label that the runtime wrote into the prior assistant turn. A named owner in a platform-direct chat — the `MemoryView::All` case — now stores the structured form (tool call, tool result, recorded final assistant) so the model can carry its own tool work across turns; a shared chat stores only the user row and the recorded final assistant reply so a later sender in the same chat never reads another sender's tool output. Either way, the model has no prose `[Used tools: …]` pattern in its cache to copy into a forged reply. When a reply does carry the label without having run any tool, the runtime appends a `(No tool ran this turn.)` line to the delivered message so the person reading sees what the runtime saw. Rows persisted by an older build are read with the same strip applied on load, so an upgrade does not ship stale forgery patterns into the model. Owner-DM chat rows lost on restart keep a documented caveat: `load_all` strips structured tool rows from every chat it returns, since the persisted row carries no record of whether the chat was shared or direct.
- The cache contract that `normalize_cached_channel_turns` enforces no longer lets a `tool` row whose preceding kept row is not an assistant tool-call carrier survive as an orphan in the next turn's prompt. `compact_sender_history` no longer truncates a tool body mid-block: a body that exceeds the per-message char cap is dropped together with its preceding call row, since a truncated body would let the model read a partial value it cannot reason about safely. `append_sender_turn` and `append_sender_turns` now trim in whole turns rather than one row at a time, so the cache never carries the orphan pair a half-trim would create. The runtime net line (`No tool ran this turn.`) and the two nudge texts the agent loop pushes for the model to answer are now filtered out of stored history for owner-DM chats, since the model has no business seeing those lines in its next turn's context.
- Bundled skills named four tools that no longer exist: `web_search`, `fetch_url`, `cron_schedule` and `cron_cancel` are now `web_search_tool`, `http_request`, `cron_add` and `cron_remove` in the `web_search`, `research_assistant`, `summarizer`, `meeting_notes` and `scheduler_reminders` skills. A test now reads every bundled skill's `## Tools` list and fails on a name the default registry does not hold. An install made before the rename keeps the stale names, so setup rewrites a `- name: <stale>` line in an installed skill to the registry name, saves the previous file as `SKILL.md.bak` first, never overwrites an existing `.bak`, leaves a line the operator edited alone, and writes through a temp file and a rename.
- `memory_forget` now reports a projection refresh failure instead of answering "Forgot" while the note still shows in the next owner prompt. The note is removed from `brain.db`, and the tool returns an error naming the projection rather than a success that leaves `MEMORY.md` stale.
- **Security.** The guest reply filter and the guest write rules cover more of what leaves for a guest and what a guest can write. The guest reply filter now applies every check `file_read` applies, in `file_read`'s order. An attachment must pass the security policy's path rule, so an absolute path is refused under the default `workspace_only`, and it may be at most 10 MiB, the size cap `file_read` already had. The filter judges against the workspace the upload resolves, read for each reply, and refuses every attachment when that workspace cannot be resolved. It reads markers and path-only replies from the text alone and no longer asks the filesystem whether the file exists, so an unclosed marker fragment is removed from a guest's reply, and a guest's reply that is only a file name with a known extension is withheld even when no such file exists. The four error texts that end a failed turn (context window, provider capability, provider error and timeout) now pass the same filter for a guest, on the draft and on the plain send. A guest's turn no longer streams into a Telegram draft: the guest sees the placeholder until the filtered reply replaces it, and an owner's draft still streams. A reply that is only a file path is uploaded again on Telegram when the turn also stored a note, for an owner and for the guest filter. The runtime's `Noted:` line made it two lines, so it went out as text. For a guest, the `screenshot` tool is now under the same two write rules as `file_write`, where it could overwrite a prompt file or a private file with an image, and `file_write` also refuses the AIEOS identity file. The prompt-file rule reads `AGENTS.md.`, `AGENTS.md:stream` and a name with trailing spaces as `AGENTS.md`. The guest prompt no longer carries `AGENTS.md`, whose scaffold names tools a guest may not have. It still carries `SOUL.md` and `IDENTITY.md`. The `strict` preset allowlisted `memory_write`, which is not a tool, and now names `memory_store`. Attachment bodies that hold a base64 data URI (`[IMAGE:data:image/png;base64,…]`) are now recorded as `[IMAGE:payload withheld]` so the bytes do not sit on disk for thirty days; the kind names (`IMAGE`, `DOCUMENT`, `VIDEO`, `AUDIO`, `VOICE`) and path-only markers are unchanged.
- A config tree that was copied, moved or restored to another path no longer follows its `active_workspace.toml` marker back to the original location. The marker is set aside when it names the `profiles/<name>` directory of a different root while the local root has its own `config.toml` for that profile; the local profile wins, and a single warning names the marker, the directory it pointed at, and the directory used instead. A marker pointing at a directory inside its own root, a custom directory, or another root's profile without a local `config.toml` is honored exactly as today; `RANTAICLAW_CONFIG_DIR` still selects another directory explicitly. `docs/reference/config.md` and `docs/operations/auto-update.md` describe the rule.
- The owner-permissions skill an earlier release installed kept telling the model that guests get "skills + read-only tools", and `rantaiclaw setup` never overwrote it. Setup now replaces that one passage with the current wording, but only when the installed `SKILL.md` still holds the old text word for word. The previous file is saved as `SKILL.md.bak` first, an existing `SKILL.md.bak` is never overwritten (the skill then stays as it is), and a skill the operator rewrote at that passage is left alone. `rantaiclaw permissions show` no longer says guests get skill instructions in the prompt when `[skills] prompt_injection_mode = "compact"`, which inlines none.
- The one-time markdown import now waits up to 5 s for a daemon that is writing to `brain.db`. It used to fail at once on a busy database, because its transaction read before it asked for the write lock, and the notes waited for the next start. The import also refuses a note, marker or live `MEMORY.md` that is not a regular file (a directory, a FIFO or a device) before it opens it, and names the path in the error, where a FIFO stalled the start and a device file copied without end. A note that is not valid UTF-8 now fails with its file name in the error. A backup directory that already exists is an error instead of being reused. On Windows, rewriting a read-only `MEMORY.md` no longer fails at the rename. `docs/operations/runbook.md` and `docs/start/troubleshooting.md` now say that deleting `PENDING` does not stop a failing backup while the config still names `markdown`.
- **Security.** `rantaiclaw config show` and `GET /api/v1/config` showed the values of a skill's `config` map in full. The skill receives them as `RANTAICLAW_SKILL_<NAME>_<KEY>` environment variables, so a value such as a connection string reached the console and the terminal. Every skill `config` value is now blanked and the keys stay visible (a string becomes `""`, any other value `null`). Separately, a write that carried back a blanked read erased the secret behind it on four routes. `POST /api/v1/channels/slack` with an empty `app_token`, `POST /api/v1/channels/lark` with an empty `encrypt_key` or `verification_token`, and `POST /api/v1/config/mcp_servers/{name}` with the blank `env` values and redacted `args` that `GET /config` returned all replaced the stored value. `PUT /api/v1/secrets` with the `api_url` that `GET` returned replaced a stored URL with its credentials stripped. Each now keeps the stored value, and `docs/reference/api-v1.md` lists the rule per route and how to clear a value on purpose. **A Slack app token, or a Lark encrypt key or verification token, can no longer be removed by sending an empty value. `DELETE` the channel to remove it.** `POST /api/v1/channels/lark` now warns whenever the stored `encrypt_key` is set, not only when the request carries one, and the warning names `DELETE /api/v1/channels/lark` as the way out. An MCP arg that would show a stored secret in the clear on the next read is taken as written instead of restored.
- Browser setup no longer asks for a Chrome/Chromium path for Agent Browser. No backend used the answer.
- The header of a new `command_allowlist.toml` no longer claims that comments survive a rewrite or that `[a]lways` answers are appended to the file. An always-allow answer is never written to that file: a persisted one (the TUI's `[A]`, or a channel reply with persist) goes to `runtime_allowlist.toml`, which survives restarts and stays untouched when a preset is applied. Applying a preset with `rantaiclaw autonomy`, `/autonomy`, or `setup approvals --force` regenerates the file and drops any comments or entries the operator added. The header also no longer says the approval gate auto-approves the globs: they are listed in the model's prompt only, and the shell gate enforces `[autonomy].allowed_commands` in `config.toml`. Existing files keep their old header.
- `rantaiclaw doctor` warned on every default install that the command allowlist was empty, because the `policy.allowlist` check read a top-level `commands = [...]` array the writer never produced. The check now reads `[command_allowlist].patterns` (the writer's format) for the file's status, and `[autonomy].allowed_commands` for the gate warning — the same key the shell gate enforces. The bare-`*` warning is gone: the gate matches `a == base_cmd` exactly, so a lone `*` in the list denies every command rather than allowing all. The `policy_manual.toml` preset comment, the doc-comment on `cycle_autonomy_preset`, and the v0.6.50 approval-UX bullet in `docs/pillars/3-tools-approvals.md` now say the same thing: applying a preset fills `allowed_commands` with the preset's basenames, the file mirrors the same list for the model's prompt, an `[a]lways` answer persists to `runtime_allowlist.toml`, and `/autonomy` forces the file rewrite while Shift+Tab preserves hand edits.
- **Security.** `rantaiclaw config show` and `GET /api/v1/config` showed the values of a skill's `env` map in full, so a variable such as `DATABASE_URL = "postgres://user:pass@host/db"` or `PGPASSWORD` reached the console and the terminal. Every skill env value is now blanked, as MCP server env values already were, and the variable names stay visible.
- **Security.** A guest could make the bot upload any workspace file, `memory/brain.db` included, by asking for an attachment marker such as `[DOCUMENT:memory/brain.db]`. The marker needs no tool call, so the guest gate never saw it. A guest's reply now carries no attachment unless the operator lets guests use `file_read`, and then only files a guest could read: not the owner's private files, not a symlink to one, not a SQLite database or its journal files, and never a URL. A reply that is only the path of a file, which Telegram uploads without a marker, is judged the same way. A refused attachment is replaced by one closing line saying it was withheld. A guest's prompt offers attachments only when `file_read` is granted, and the instructions it gets name no absolute workspace path. Owner turns are unchanged. **On an install with no `approval_owners`, everyone is a guest, so attachments stop until an owner is configured or `file_read` is granted.**
- **Security.** A guest's `memory_store` note reached the owner's system prompt. The `MEMORY.md` projection took every core row whatever its conversation, so a note a guest stored in its own conversation was written into the owner's file on the next projection, and one note of 4,000 characters pushed every owner note out of the block. The projection and the `MEMORY_SNAPSHOT.md` export now take shared core notes only, so a guest's note stays in `brain.db`, in its own conversation. After a cold boot, hydrate no longer restores an exported guest note as shared. The capacity notice that `memory_store` appends now counts shared core notes only, and a guest no longer gets it, so a guest cannot learn how many notes the owner has. A key or note holding a projection marker no longer breaks the block: newlines in a key become spaces and both markers are removed from keys and notes, so the block does not grow on every projection. The projection now writes `MEMORY.md` through a temp file and a rename, so a crash cannot truncate the operator's prose outside the block. A note that already sits in a guest's conversation is not deleted.
- `POST /api/v1/memory` answers a key that another memory place holds with `409` and `{"error": "conflict"}` instead of `500`. Auto-save now logs a skipped store at WARN, with neither the key nor the message. `POST /api/v1/memory` is now documented in `docs/reference/api-v1.md`.
- **Security.** A guest could overwrite the owner's notes through the tools an operator granted it. `memory_store` always wrote to the shared memory tier, and the sqlite upsert moved an existing row to the new session, so a guest that guessed the key of a core note or of another chat's note replaced it. `memory_store` now stores a guest's note under the guest's own conversation, so it can no longer overwrite or move the owner's note or another conversation's note. A key also keeps the place it was first stored in for every runtime writer. The one-time markdown import is the exception. Storing an existing key from another place fails and changes nothing, and `memory_store` answers "This key is already in use; store the note under a different key.", which tells a guest only that the key is taken. `file_write` under a guest turn now also refuses `skills/` and the workspace-root `AGENTS.md`, `SOUL.md`, `TOOLS.md`, `IDENTITY.md` and `HEARTBEAT.md`, which load into owner prompts. `file_write` created parent directories before checking the path, so a refused write, even one through a symlink out of the workspace, could leave directories behind; it now checks first. `image_info` returned the base64 of a file that a workspace symlink pointed to outside the workspace; it now refuses a resolved path outside the workspace like `file_read`.
- **Security.** A guest's system prompt described the host and the tools of the owner, not the guest's own turn. It carried the absolute workspace path (which contains the OS user name), a `Host:` line, the timezone of the host, and `TOOLS.md`, where the owner records SSH hosts and device nicknames. A guest's prompt now says that file paths are relative to the bot's workspace, has no `Host:` line, reads `Timezone: UTC`, and leaves out `TOOLS.md`; the owner's prompt is unchanged. The persona a guest sees now calls the person in the chat "the user" instead of "the owner of this bot". A guest was also shown tools it cannot call: on a provider without native tool calling the tool-use protocol listed the whole registry, a native provider received a spec for every tool, and `rantaiclaw permissions` listed `delegate` as a guest tool although the guest gate always refuses it. A guest's prompt and tool specs now list only the tools `guest_allowed_tools` permits, a guest with no allowed tool gets no tool-use protocol, `rantaiclaw permissions` shows an owner-only entry as refused, and the guest gate still checks every call. `docs/security/per-role-permissions.md` no longer says guests get a `SecurityPolicy` of their own: `guest_allowed_commands` reaches only the guest gate.
- **Security.** A guest's prompt still named the host, and told a guest about tools it does not have. Each skill in a guest's prompt carried a `<location>`: an absolute path, so the OS user name, in Full mode (the default) and in Compact mode for a skill under the profile directory. A guest only had to ask the bot to quote it. A guest's skill list now has no `<location>`, and its Compact header no longer points at one. `TOOLS.md`, which the guest prompt already left out, was still readable: a guest with `file_read` could read it or receive it as an attachment. The guest read rule now treats it like `USER.md`. A guest with no allowed tool was told to `emit actual <tool_call> tags`, and under the Strict preset it was promised file reads, memory recall and web search whatever its tools were; its tool-use protocol example called `shell`. A guest's tool list, task section and, on a provider without native tool calling, tool-use protocol block were built once at start-up, so a tool the operator added to `guest_allowed_tools` could be called but was not described until a restart, and the task section could tell a guest with a tool that it has none. They are now built on every message from the ceiling as reloaded, the same one the native tool specs use. The list names each allowed tool from the registry with its real description, so `web_search_tool` appears although the fixed description list never carried it, and the protocol example calls the first tool of that block. A guest with no tool gets an answer-directly task section, no tool list, no tool-use protocol and no promise under Strict. Under Strict, the safety section tells a guest it can still use the reads it has among `file_read`, `memory_recall` and `web_search_tool`, and makes no claim about the reads of any other tool, such as `pdf_read`. `docs/security/per-role-permissions.md` and `docs/reference/config.md` wrote `web_search` where the tool is `web_search_tool`. Owner prompts are unchanged byte for byte.
- Pressing Back twice in the first-run setup wizard returns to the step before, instead of jumping to the welcome screen.
- Going Back from the first setup step and starting again no longer skips that step.
- Stopping the daemon while the Lark webhook listener is starting no longer waits for the Lark API to answer. The listener now honours cancellation during its config read, its bot-identity lookup and its port bind.
- In webhook mode, an international Lark app now talks to the Lark API instead of Feishu, so the bot recognises its own mentions in groups, and the webhook receiver keeps the configured inbound image limits. The Lark WebSocket listener also stops when cancelled during startup, instead of waiting for the bot-identity lookup, endpoint request or connection handshake to finish.
- The recorder no longer panics when a channel message carries a non-ASCII credential. The byte-slice prefix used to mask the first four characters of a quoted secret before it reached the channel cache, and `&s[..4]` landed inside a multi-byte codepoint on a quoted value in a non-Latin script. The prefix now walks `chars()` and only ever slices on a UTF-8 boundary.
- The 30-day retention pass on channel sessions now deletes each message 30 days after it was written, and no longer deletes a whole session 30 days after it started. A session that sits open for two months and still hears the person on day 60 survives with its recent messages; a session whose last message is older than 30 days is removed the same as before. The daily prune runs alongside the channel runtime and an extra time at startup.
- The retention pass also recounts `sessions.message_count` for the channel sessions it touches, in the same transaction as the message `DELETE`. A kept session that lost old messages used to keep the pre-prune count, so `rantaiclaw session list`, `GET /api/v1/sessions`, and the `total_messages` field on the sessions stats endpoint overstate the store after a prune. The recount runs once, after the `DELETE` and before the session-row `DELETE`, so the counter agrees with the messages table on every read path.
- The v2 schema migration is now safe to re-run. `migrate_v2` checks for the `conversation_key` column, skips the `ALTER TABLE` when it already exists, and writes the new schema version in the same transaction, so a daemon that re-applies the migration on an upgraded database no longer errors out and the data is left in place.
- The `session_search` tool's any-word fallback now reaches the store instead of being pre-built by the tool. A query such as `strawberry fox apple` against a row whose text holds only `fox` used to fail because the whole `"a" OR "b"` string was re-quoted and `OR` was matched as a literal word. The fallback now goes through `search_messages_any_word` on the store, where each whitespace-separated token is individually passed as a quoted phrase and joined with `OR` at the SQL layer.
- The session title shown by `session_search` is now scrubbed on the way out. A title is the first user message, and a title that holds a secret-shaped value (a session written by the TUI before the channel-recording change) sat in the tool response untouched. The hit block now passes the title through the same scrubber the message body uses.
- The session recorder now stores the reply the reader actually saw, not the model's pre-filter text. The recording entry above said the recorder writes the model's final reply; it wrote `reply_for_history`, taken before the guest reply filter and before the `(No tool ran this turn.)` line and the `Noted:` suffix were added, so a recorded turn read as if no tool had run and never showed a stored note. It now records the delivered `reply_for_user` on the delivered path — post-filter, with both lines intact — and keeps the failure note on the path where the send did not land.
- Library tests can no longer silently read or write the developer's real
  `~/.rantaiclaw`. `resolve_runtime_config_dirs` now refuses, in `cfg(test)`
  builds, to fall back to a path derived from `$HOME` when neither
  `RANTAICLAW_CONFIG_DIR` nor `RANTAICLAW_WORKSPACE` is set, with a diagnostic
  that names the override and the `RANTAICLAW_TEST_ALLOW_REAL_CONFIG_DIR=1`
  opt-out for the small set of tests that exercise default resolution. The
  same `cfg(test)` guard now also covers `Config::save` (refuses to write
  outside a temp directory) and the legacy-layout migration (refuses to run
  against a `$HOME` outside a temp directory), both with the same opt-out,
  and the integration test that reached `Config::save` through
  `Config::load_or_init` (`tests/config_persistence.rs`) now pins its own
  `RANTAICLAW_CONFIG_DIR` to a temp directory behind a process-wide lock
  (`tests/common/mod.rs`) instead of setting it unguarded. Since #956 the guard
  is compiled under `cfg(any(test, debug_assertions))`, so it covers every
  debug build, including integration tests and spawned binaries. Release
  behaviour is unchanged.
- The email channel finds the `Authentication-Results` header by name, so owner
  recognition keeps working on any header spelling and survives the next
  mail-parser upgrade. The previous lookup matched `HeaderName::Other(...)`,
  which newer `mail-parser` releases replace with a dedicated `AuthenticationResults`
  variant; the name-based lookup does not depend on which variant the parser
  chose.
- OpenRouter requests now carry the real project URL in `HTTP-Referer`, and
  the `Track progress` link, the hardware `git clone` commands and the
  architecture diagram point at `RantAI-dev/RantAIClaw`.
- A Lark chat id (`oc_…`) in `approval_owners` no longer makes every member of
  that chat an owner. Lark no longer aliases the sender to the chat id; list
  each owner's `ou_…` id instead.
- `rantaiclaw doctor` reads `approval_owners` from `[channels_config]`, where
  it actually lives, instead of a top-level key that does not exist — it used
  to warn the list was empty even when owners were set. The check now reports
  `info`, not a warning, when no channel is configured yet, and the finding
  that config.toml was malformed around `approval_owners` is gone, because the
  check reads the already-loaded config. The doctor finding and the startup
  warning for an empty list now say the same thing: every sender is treated
  as a guest, including the operator, until someone pairs and runs `/claim
  <code>`. A guest on a provider without native tool calling now also gets
  the `## Tool Use Protocol` section in its system prompt, which previously
  reached only the owner prompt.
- `rantaiclaw update` on Windows no longer reports a false first-launch verification failure. The staged-binary swap could not replace the running `.exe`, so the verify step spawned the still-old binary, read a version mismatch, looked for a `.old` backup the Windows branch never writes, and bailed with `first-launch verify failed and no .old backup exists ... Restore from snapshot or reinstall` on every successful Windows update. `swap_binary` now reports whether it installed the new binary or staged it at `<exe>.new.exe`; the staged path skips the verify, the auto-rollback, the managed-service restart and the rollback hint, prints a one-line activation message that names a command that actually applies the swap (`rantaiclaw --version` or any other `rantaiclaw` command), and returns `Ok(())` so the command exits zero. The Windows self-apply now runs on every launch, including `--version` and `--help`, because the call moved above `Cli::parse()` in `src/main.rs`; when the call actually swaps a file it prints one stderr line saying the staged update was applied and that this process is still running the previous version, so the next line that reports a version number is not a surprise. `src/main.rs` and `docs/start/troubleshooting.md` are updated accordingly.
- A scheduled job created from a chat thread now keeps that thread across its whole life. The `cron_*` tools parsed the dispatcher's `surface:sender[:thread]` view by splitting on the first `:`, which lost the thread for every Slack thread and for every Telegram forum topic the channel packs into reply_target — the rebuilt per-job view read a place nothing wrote to, and the chat's notes were not reachable from the job. The store now keeps `origin_thread` as its own column, the helper decodes the place with the inverse of `ConversationKey::resolve`, and `memory_view_for` rebuilds the view from the three columns so the round trip is exact for plain chats, threaded chats, senders containing `:` (Matrix `@localpart:homeserver`), and senders containing `%`. A job created in a thread is now visible only to the chat in that thread; the TUI / CLI / console still see every job. Legacy rows pre-dating the column read with `origin_thread = NULL`, which is the no-thread branch the prior code reached.

### Security

- **A channel turn reads no tool output another sender produced, and stored history is always well formed.** The channel history key is the chat, not the person, so any sender could read another sender's tool output on the next turn in a shared chat. The store site now only persists the structured tool-call and tool-result rows for a named owner in a platform-direct chat (`MemoryView::All`) — the one place the model needs its own tool history across turns. Every other chat keeps only the user row and the final assistant row, so the user stays in the conversation and the structured rows that could leak one sender's tool output to another do not. `compact_sender_history` and `append_sender_turn` now trim in whole turns and never truncate a tool body mid-block: a body that exceeds the per-message char cap is dropped together with its preceding call row, since a truncated body would let the model read a partial value it cannot reason about safely. `normalize_cached_channel_turns` drops a `tool` row whose preceding kept row is not an assistant tool-call carrier, so a row that lost its call row to an earlier strip never lands as an orphan in the next prompt. Three runtime lines written for the reader — the soft-cap nudge, the loop-detector nudge and `(No tool ran this turn.)` — never reach stored history: the first two are filtered at the store site for `All`-chat storage, and the third is captured into `reply_for_history` before it is appended to the delivered string. Older unreleased builds persisted those lines and the structured tool rows — no released build shipped the structured storage, so only unreleased installs are affected and a released install has nothing to strip — and loading through the runtime's store strips every one of those shapes on the way into the live cache, so an upgrade starts clean. `docs/reference/channels.md` describes the rule.
- **The cron tools and memory autosave take their scope from the turn's memory view, so a chat can only see and act on jobs from its own conversation.** Under a chat view, `cron_add` records the view's place as the job origin whatever its arguments say, and `cron_list`, `cron_runs`, `cron_run`, `cron_update` and `cron_remove` reach only jobs of that place; an `origin_channel` or `origin_chat` the model supplies is ignored. A turn with no view is refused. The view is a task-local that a `delegate` sub-agent inherits, so a sub-agent called from a group turn can no longer create or run a no-origin job and bring `All`-scoped output back into the group, and a guest's jobs stay in the guest's conversation. Autosave follows the same rule: a cron job created from a chat writes its autosave into the chat's place, and a webhook turn, which has no view, writes nothing to shared conversation memory. The webhook body still reaches the model.
- **`browser` is owner-only, and an operator who listed it in `guest_allowed_tools` loses it.** The `screenshot` action passes a model-chosen `path` straight to the browser CLI with no workspace bound, so a guest granted the tool could overwrite `config.toml`, `MEMORY.md` or `memory/brain.db`; the tool can also navigate anywhere and act on the owner's behalf. `docs/security/per-role-permissions.md` already tells operators not to grant it.
- **Only a filtered model reply or a cron job's announced output can upload a file to a chat.**
  Until now a message the runtime wrote itself could carry an attachment marker (`[DOCUMENT:…]`,
  `[IMAGE:…]` and the other kinds) chosen by the model or by a sender, and the channel uploaded the
  named file to that chat. The memory database `memory/brain.db` was reachable this way, because it
  sits inside the workspace, which was the only path rule on that side. Two ways are known. The
  approval prompt shows a tool's arguments inside a code span, a backtick in an argument closed the
  span, and a marker after it was uploaded to the chat that asked, before any owner answered. That
  needs an owner configured, tools that ask for approval and a guest granted such a tool. A command
  reply that echoes the sender's own argument (`Unknown provider …`) was the second way. On current
  `main` only an owner reaches that command, but in 0.32.0-alpha every allowed sender does. Both
  were found by reading the code and by a test that drives the approval prompt. They were not
  reproduced against a released binary. Uploads are now opt-in per message. A channel reads markers
  only from the model's delivered reply (for a guest, after the guest reply filter withheld what the
  guest may not receive) and from a cron job's announced output, which the owner configured. Every
  other message is plain text with the marker shown as written: approval prompts, command replies,
  error texts, pairing and operator-approval messages, delivery-failure notices and the restart
  notice. A Telegram message that is only a file path follows the same rule. The approval prompt also
  shows `[` and `]` in the tool name and arguments as `(` and `)`, and a backtick as `'`, so an
  owner sees `(DOCUMENT:x)` for an argument that held `[DOCUMENT:x]` and `ls (a-z)*` for
  `ls [a-z]*`. Telegram has parsed attachment markers since v0.1.0, and the command echo that
  reaches any allowed sender on Telegram has been reachable since v0.1.0; Discord, Slack, Lark
  and WhatsApp Web parse them from 0.32.0-alpha onward. The approval-prompt path needs a guest
  granted an approval-gated tool, which only became possible with the per-role capability
  ceiling in v0.6.75-alpha. Operators who allow senders other than the owner on any of these
  channels should upgrade.
- **SSH tools on russh 0.60.3, for RUSTSEC-2026-0153 and RUSTSEC-2026-0154.** The `remote-install`
  tools moved from russh 0.45 to 0.60.3, which fixes both advisories (unchecked allocation from a
  peer-supplied frame length in the SSH agent code, in `russh` and `russh-cryptovec`). Their ignores
  are gone from `deny.toml` and `sec-audit.yml`. RUSTSEC-2023-0071 (`rsa` Marvin timing) stays
  ignored because `rsa` has no patched release, and now comes from russh 0.60. RUSTSEC-2026-0159 was
  listed with the russh advisories by mistake. It is a `matrix-sdk-crypto` advisory patched in 0.16.1,
  the lockfile has 0.18.0, so that ignore is gone too. The `russh-keys` dependency is removed,
  because russh 0.60 has its own key code and the old crate uses an incompatible key type.
  `ssh_known_hosts.json` entries keep their format, so no host asks to be trusted again and a changed
  host key is still refused. The client offers the same key exchange, host key and cipher algorithms as
  before. It does not turn on the new 0.60 defaults (`ssh-rsa` with SHA-1, `ecdsa-sha2-nistp384`, more
  key exchanges), and the SHA-1 MACs that 0.60 drops are no longer offered.
- **event-listener 5.4.2, for RUSTSEC-2026-0221.** event-listener 5.4.1 implemented `Send` and `Sync`
  unconditionally for `StackSlot<'_, T>`, the stack-allocated listener created by the `listener!`
  macro, so a `!Send` tag set via `Event::with_tag` could cross thread boundaries through
  `StackSlot::wait` and trigger a data race in safe code. 5.4.2 fixes the auto-trait bounds.
  Reached via `async-lock` ← `moka` ← `wa-rs`, so the default build (WhatsApp Web) is affected.
  `Cargo.lock` only.
- **RUSTSEC-2026-0318 accepted for the opt-in `channel-matrix` feature.** Builds with that feature
  carry `matrix-sdk-crypto` 0.18.0, where sending custom to-device messages may panic. RantaiClaw
  does not send to-device messages. Default builds do not contain the crate. The fix needs
  `matrix-sdk` 0.19, which is blocked on a `rusqlite` upgrade. The advisory is recorded as accepted
  in `deny.toml` and the audit workflow, for review by 2026-11-15.
- **RUSTSEC-2026-0319 accepted for the opt-in `channel-matrix` feature.** Builds with that feature
  include `anymap2` 0.13.0, which is flagged unmaintained. It has no patched version and comes in
  through `matrix-sdk` 0.18. Default builds do not contain the crate. The advisory is recorded as
  accepted in `deny.toml` and the audit workflow, for review by 2026-11-15.

## [0.32.0-alpha] — 2026-09-26

The channel release. Six channels are usable in this tag (Telegram, Discord, Slack,
WhatsApp Cloud, WhatsApp Web and Lark), five of them can be set up from the web
console, and every channel still under development is refused by name on every
surface.

**Does not roll back cleanly to v0.31.0-alpha.** The config schema moves from **31**
to **33**: v32 gives WhatsApp Web its own table, and v33 flips the Telegram and
Discord `mention_only` default. A config this binary writes does not load on
v0.31.0-alpha, which reads schema 31. The sessions store stays at **1**. The cron
job store gains nullable origin columns on first start.

**WhatsApp Web operators: link one RantaiClaw per WhatsApp account.** Two instances
linked to one account keep separate histories and allowlists, and while two were
linked, other group members once saw a reply they could not decrypt (cause not
confirmed).

**In groups and channels the bot now answers only when it is @-mentioned or replied
to, on every channel.** On Slack a thread the bot has posted in counts too. DMs are
always answered, and a command in a group needs the mention as well. Telegram and
Discord keep `mention_only`, now defaulting to `true`, but every config saved by
0.31.0-alpha or older already says `mention_only = false` and keeps answering every
group message until `mention_only = true` is set under `[channels_config.telegram]`
and `[channels_config.discord]`.

What an operator will actually notice:

- **Lark is supported and has been driven.** It is in the default build, is set up
  from the console, carries attachments both ways, answers the runtime commands, and
  `channel doctor` probes it.
- **Discord, Slack and WhatsApp Web are set up from the console**, connected, edited
  and disconnected there, with the WhatsApp Web QR shown in the page.
- **Telegram, Discord, Slack, WhatsApp Web and Lark send attachments**, and a
  delivery that fails is said in the chat instead of dropped.
- **Channels keep the conversation.** Telegram and Discord used to forget it after
  every message. `/model` sticks and now works on Slack and WhatsApp Web too, an
  unknown slash command gets an answer, and `/new` starts over.
- **A restart no longer cuts a reply off in silence.** A scheduled job reaches every
  usable channel, and each chat manages only the jobs it created.
- **The journal carries no message or reply text**, no pairing code and no full
  identifier of a rejected sender. wa-rs chatter and the scheduler's unchanged-config
  refresh are gone from the default level.
- **`rantaiclaw status` says when the daemon runs an older build** than the installed
  binary, even at the same version.
- **The web console needs this runtime.** claw-ui **v0.3.29** sets up Discord, Slack,
  WhatsApp Web and Lark through routes this release adds; against an older gateway
  only its Telegram card works.

### Added

- **`log`-facade records reach the journal.** wa-rs (and any other third-party crate that emits
  through the `log` crate) was silently dropped: the journal held zero `wa_rs` lines even when the
  library warned on every group send-key retry. The CLI's `main()` and the TUI's
  `install_tui_tracing` now register a small `log::Log` shim (`src/logging.rs`) that forwards each
  record to `tracing::event!`, so it lands in the same daily file as tracing-native events. The
  shared default filter (`hyper=warn,reqwest=warn,rustls=warn,h2=warn,wa_rs=info` over a base of
  `info`) prevents third-party HTTP/TLS chatter from flooding the journal while letting wa-rs
  warnings through. An explicit `RUST_LOG` still wins entirely. No new dependency: `log` was
  already in `Cargo.lock` as a transitive dep of wa-rs/reqwest and is now a direct dep too, so
  no `[[package]]` entry was added.
- **`/api/v1/channels` carries each channel's setup checklist.** The Slack and Discord rows now
  include a `setup_checklist` string built from the same `SLACK_SETUP_CHECKLIST` and
  `DISCORD_SETUP_CHECKLIST` constants the setup wizard renders, so an operator on the console sees
  the same list the wizard would have shown — the MESSAGE CONTENT intent for Discord and the
  Socket Mode / scope list for Slack. The field is absent (not `null`, not `""`) on every other
  row, and a console that does not know the field keeps working. The Discord wizard section now
  prints the constant the same way the Slack section does, replacing a hand-typed bullet list that
  could drift from the platform's actual requirements.
- **`rantaiclaw status` and `rantaiclaw service status` warn when the running daemon's version
  differs from the CLI's.** After `cargo install` the managed daemon kept running the old build
  and nothing said so: `rantaiclaw status` printed only the CLI's version and `rantaiclaw service
  status` printed only the systemd state. Both now probe the running gateway's version with the
  same helper the web console already used (`probe_gateway_identity`), and when it differs from
  the CLI's they print one line naming both versions and pointing at `rantaiclaw service restart`
  to run the installed build. An unreachable daemon prints that fact, with the URL it tried,
  instead of a version claim; a daemon whose version matches the CLI's is silent, since the title
  already names the CLI version.
- **`rantaiclaw status` detects a rebuild that kept the same version.** The version-comparison
  bullet above compares version strings only, so a `cargo install` from a newer `main` left
  the daemon on the old binary and `status` stayed silent. The gateway now reports a build
  id (short git commit, or an ISO-8601 UTC timestamp when git is absent) beside `version` on
  `/api/v1/version`; the CLI carries the same id (from `build.rs` at compile time) and
  compares them. On a same-version / different-build mismatch `status` prints one line
  naming both ids and pointing at `rantaiclaw service restart`. A gateway that does not
  send the field falls back to version-only behaviour. The build id is never printed in
  the title line.
- **A scheduled job reaches every usable channel and the same live client.** The scheduler only
  accepted the three channels the announce gate hand-listed; on every other usable channel it
  refused the job, even when `factory::build_one` would have constructed one and the running
  daemon already had the live client. WhatsApp Web specifically could not use the fallback
  path: its client is set by `listen`, so a freshly built instance fails with "client not
  connected" and a second one would collide with the live session. The fix shares the channel
  runtime's live registry with the cron scheduler through a small, cloneable registry the daemon
  threads between the two supervisor tasks. `deliver_if_configured` prefers the registry; the
  HTTP senders (Telegram, Discord, Slack, WhatsApp Cloud, Lark, Mattermost) still have
  `factory::build_one` as a fallback for `rantaiclaw cron run` from a script outside the
  daemon. WhatsApp Web has no fallback: the scheduler returns a sentence naming the daemon
  requirement instead of opening a second instance on the same session file. The announce
  delivery gate now derives from the catalog's `Supported` set, so a new `Supported` row is
  automatically a delivery target. `factory::build_one` learns `whatsapp` and `lark` so the
  fallback path can construct them.
- **A chat sees and manages only the cron jobs it created.** Every `cron_*` tool call returned
  and mutated the whole job store regardless of where it came from: anyone who could chat
  could list the operator's jobs and cancel them. From a chat, a job is now visible and
  manageable only in the chat it was created from; the TUI, CLI and web console still see
  everything. The cron job store gains nullable origin columns (the config schema stays at
  32 — the job store is not the config). The agent loop injects the calling chat into every
  `cron_*` tool call on a chat surface, overwriting whatever the model supplied — a chat
  cannot forge an origin to escape the scope; TUI / CLI / web console pass nothing and stay
  unrestricted. From a chat, `cron_list` and `cron_runs` return only that chat's jobs;
  `cron_remove`, `cron_update` and `cron_run` refuse a foreign job with the exact sentence a
  missing job produces, so a chat cannot even probe whether a job exists elsewhere. The
  store migration backfills an agent-tool job's origin from its delivery target and leaves
  every other row origin-less; the migration logs counts only.

- **The gateway can connect, edit and disconnect Lark.** Until now the gateway knew Lark only as a
  secret to redact; the console had no way to set it up and an operator had to edit `config.toml` by
  hand. `POST /api/v1/channels/lark` now validates the app ID and app secret together against Lark's
  tenant-access-token endpoint — the same probe `rantaiclaw setup lark` and `channel doctor` already
  share — before writing anything, and `DELETE /api/v1/channels/lark` clears the section. The restart
  decision compares the actual credential and region *values* against what is already saved, not
  merely their presence in the request body, so resubmitting the same app ID, app secret or region
  (an allowlist-only edit) applies live through `Channel::apply_allowed_senders` and never restarts
  the channel runtime; a real credential or region change still does. The response never echoes
  `app_secret`, `encrypt_key` or `verification_token`.
- **Lark carries attachments in both directions.** Lark had no attachment path at all: inbound
  handled `text` and `post` only, and a reply that produced a file silently lost it. Inbound now
  accepts the `image` message type, downloading the `image_key` through
  `im/v1/messages/{message_id}/resources/{key}` with the tenant access token and applying the same
  per-sender budget, size cap and byte-sniffed type check as every other channel. Outbound, a
  marker uploads to `im/v1/images` (images) or `im/v1/files` (everything else, as Lark's generic
  `stream` type) and the reply then references the returned key; a failed upload surfaces as an
  error rather than a reply that claims a file was attached. `LarkChannel` also gained the
  `with_multimodal` wiring every other channel already had, so the operator's `[multimodal]` caps
  now actually reach it.
- **Lark answers the runtime commands, and shuts down cleanly.** `/model`, `/models`, `/new` and
  `/clear` never worked on Lark, because `commands.rs` never named it; an unknown command reached
  the model instead of getting the same runtime reply other tier channels give. Lark now joins
  `supports_runtime_model_switch`, and `/new`/`/clear` add a chat-menu hint worded for Lark on the
  same pattern Telegram and WhatsApp use. Lark's WebSocket long-connection already tore itself down
  deliberately on shutdown (a `biased` cancellation arm sending a proper close frame), so no `close()`
  override was needed — that hook exists only for a channel that sends through the same connection it
  listens on, which Lark does not. Lark's Open Platform API has no bot-drivable typing indicator, so
  `start_typing`/`stop_typing` stay at the trait default rather than faking one; see
  `docs/reference/channels.md` §4.11.
- **Lark joined the default build, and `channel doctor` now probes it.** Lark was fully
  implemented but shipped behind a non-default `channel-lark` Cargo feature, so a stock install
  with a filled `[channels_config.lark]` silently ignored it: the channel never started, and the
  catalog row read "not configured" with no explanation. `channel-lark` is now part of `default`.
  The only real cost is compiling `lark.rs` itself, because `prost` was already pulled in by
  `whatsapp-web`; the default binary grew 0.66% (32,152,976 to 32,366,160 bytes). `rantaiclaw
  channel doctor` also gained a Lark probe that reuses the setup wizard's tenant access token
  check, so a bad app secret is reported instead of a silent "not probed" gap.
- **Discord and Slack can be connected, edited and disconnected from the console.** Until now the
  gateway could set up exactly one channel, Telegram, and the other two driven channels could only be
  configured by hand in `config.toml`. `POST` and `DELETE /api/v1/channels/discord` and
  `/api/v1/channels/slack` now exist, built on the Telegram handler's shape: the bot token is validated
  against the platform before anything is written, an omitted token keeps the saved one so an allowlist
  can be edited without re-entering the credential, and every option the request does not mention is
  preserved. A credential that the platform rejects is refused, and so is one that could not be checked
  at all, because the console has no way to ask "save it anyway?" the way the interactive setup does;
  the two refusals say different things, so an operator on an offline host is not told their token is
  bad. A Slack app-level token whose shape is wrong is refused here rather than saved with a warning,
  and when Socket Mode is on with a `channel_id` filter the response carries the caveat that the bot
  will then ignore direct messages, in the same `warning` field the console already reads. An
  allowlist-only edit does not restart the runtime, which matters because the daemon hosts the gateway:
  restarting would kill the request that made the edit. No response and no log line carries a token.
  Separately, each entry in `GET /api/v1/channels` now reports `has_credentials` beside `configured`,
  so a console can tell a section that exists from one that can actually start; the field is additive
  and every existing field keeps its meaning.
- **An unknown slash command is answered by the runtime, and a conversation can be reset from
  chat.** On Telegram, Discord and WhatsApp Web an unknown `/command` used to reach the model, which
  invented a result: `/clear` was answered "session cleared" while the conversation still held
  every turn. The runtime now answers with the commands that exist on that channel. `/new`, with
  `/clear` as an alias, clears the conversation's history in memory and in `brain.db`, and the reply
  says that long-term memory is kept and names `rantaiclaw memory clear` as the way to remove it.
  `/start`, which Telegram sends when someone first opens a bot, and `/help` get a short welcome with
  the same list. A command carrying an `@<name>` in a Telegram group is handled by the rule described
  under Fixed below, which replaced this entry's narrower one. Approval replies and pairing codes are
  handled before any of this and behave as before. Slack needs no reset command, because a new top-level message already
  starts a new conversation. The channels reference has a new section on clearing a conversation,
  including what a reset does not clear.
- **`/model` and `/models` now work on Slack and WhatsApp Web, not only on Telegram and Discord.**
  On the other two tier channels the command went to the model, which answered as a chatbot and
  switched nothing. WhatsApp Web takes the slash form. Slack takes `model` and `models` without the
  slash, because its client never delivers a message that starts with `/`, and only when the message
  is the verb alone or the verb and one more word, so a sentence such as "model apa yang kamu
  pakai?" still reaches the model. The approval prompt and the runtime commands now read one rule
  for that prefix, and the runtime replies use it too, so a Slack reply names `model <model-id>`
  instead of a slash command that cannot arrive. WhatsApp Cloud registers under WhatsApp Web's
  channel name and answers the slash form as well.

### Changed

- **claw-ui pinned to v0.3.29.** Carries the console half of this release, and the console needs this runtime: its
  Discord, Slack, WhatsApp Web and Lark setup cards call gateway routes this release adds, so against an older gateway
  only the Telegram card works. The Slack and Discord cards also show the platform-side checklist from
  `setup_checklist`, and the WhatsApp Web card waits for a restart only when the `connected` frame says
  `restarts_runtime`. The console lists locked channels in their own "Under development" section, shows WhatsApp Web
  once instead of twice, and labels the Lark allowlist with the `open_id` the runtime matches. `ui install` and
  `ui update` fetch that tag by default; `--ref` still overrides per invocation.
- **Lark groups: the bot now answers only when it is @-mentioned or replied to.** In a group chat an allowlisted
  member's message used to get a reply whenever it mentioned anyone at all — and in webhook mode, which had no
  addressing gate, every group message got one. Now only messages that @-mention the bot or that reply directly to
  one of the bot's own messages are answered; commands need the mention too. The bot's identity is resolved at
  listener startup on both receive paths, and while it cannot be resolved group messages are ignored and the
  journal says so once, instead of the old fallback that answered any mention of anyone. Unaddressed group
  messages are dropped without a reply or a rejected-sender warning — including an unaddressed inbound image from
  a sender outside the allowlist, which used to log one. Sent-message memory is in-process and bounded to the
  most recent 1,000 ids, so after a daemon restart a reply to an older bot message needs a mention again; in
  webhook mode replies are matched against the messages the receiving instance itself sent, so there the mention
  carries the gate. Direct messages are unchanged.
- **Telegram and Discord answer in groups only when addressed, by default.** `mention_only` on
  `[channels_config.telegram]` and `[channels_config.discord]` now defaults to `true` (schema
  version 33): in a group the bot answers @mentions and replies to its own messages, and DMs are
  always answered. The migration never touches the key, and every config saved by 0.31.0-alpha or
  older already says `mention_only = false`, because older versions wrote the key on every save. An
  upgraded install therefore keeps answering every group message until `mention_only = true` is set
  under both sections; only a new setup (TUI `/setup`, console, onboard wizard) or a section without
  the key gets the new default. A reply to a bot message counts as addressed on both channels
  even without a repeated @mention (Telegram caches the bot's id from the same one-per-process
  `getMe` it already made; Discord reads `referenced_message` from the event). Discord DMs are no
  longer gated by `mention_only` — previously the setting silently swallowed unmentioned DMs — and
  an unaddressed guild message from a sender outside the allowlist is now ignored silently instead
  of taking the pairing path and logging a rejected-sender WARN. The wizard writes the new default
  for fresh setups.
- **wa-rs and wa-rs's `Client/*` targets default to `warn` instead of `info`.** Per-message
  WhatsApp identifiers (LIDs, group JIDs) no longer appear in the routine journal — the
  `info`-level lines from `wa_rs::receipt`, `wa_rs::send`, `wa_rs_libsignal`, `Client/Receipt`,
  etc. are now filtered out, while the diagnosis-relevant `warn` lines (`Failed to resolve
  devices`, `No sender key for group`, `Failed to establish session`) still pass through.
  `EnvFilter` matches targets by plain string prefix, so one `wa_rs=warn` directive covers
  `wa_rs`, `wa_rs_libsignal`, and every `wa_rs::*` target, and one `Client=warn` directive
  covers every `Client/*` target. An explicit `RUST_LOG` still wins entirely; for a WhatsApp Web
  diagnosis session, restart the daemon with `RUST_LOG=info,wa_rs=debug,Client=debug` and expect
  full identifiers in the journal. The exact value is also documented in
  `docs/operations/runbook.md` §"Logs and Diagnostics".
- **The scheduler's per-tick config refresh logs at `debug` when the file is unchanged.** Every
  15 s the cron scheduler reloaded `config.toml` from disk and emitted an INFO `Config loaded`
  line even on a quiet host (~5,760 lines a day). The reload still runs — operator edits to
  autonomy, scheduler, cron, or channels have to reach scheduled jobs without a daemon restart
  — but the loop now tracks the last loaded path and that path's fingerprint, and emits a
  `debug`-level `config unchanged` line when both match, skipping the full `load_or_init`. A
  real edit moves the fingerprint, so the next refresh emits the same INFO `Config loaded`
  line it always did.

- **WhatsApp Web reports its own name, `whatsapp_web`, and that moves state keyed by it.** The console's
  Channels card never showed WhatsApp Web as running: the card, the catalog and the config table all
  call the channel `whatsapp_web`, while the channel reported `whatsapp` from `Channel::name()`, so the
  runtime filed its health component as `channel:whatsapp` where the console never looked. The channel
  now reports `whatsapp_web` and the component is `channel:whatsapp_web`. This was chosen over renaming
  the component alone, knowing what else is keyed by the runtime name, and each of these is intended:
  - **Conversation history and memory start over for WhatsApp Web.** They are keyed `surface:chat`, so
    rows saved as `whatsapp:<chat>` stay in the database, are not migrated and are not deleted, and no
    longer load. The per-chat `/model` choice resets with them.
  - **Pairing codes minted as `whatsapp` before the upgrade are not accepted by WhatsApp Web.** Mint
    them as `whatsapp_web`. On a host whose configuration runs WhatsApp Web rather than the Cloud
    API, asking for a `whatsapp` code from `rantaiclaw channels pair`,
    from `/pair` in the TUI, or through the `issue_pairing_code` tool is now refused with a message
    naming `whatsapp_web`, instead of minting a code no listener would accept.
  - **The per-channel lock file and the observability `channel` label change with the name.**
  - **WhatsApp Cloud API keeps `whatsapp`.** Only one WhatsApp transport runs at a time and Cloud still
    wins when both tables are present, exactly as before.

- **The catalog says that Discord, Slack and WhatsApp Web have been driven.** It still read "not yet
  verified" for three channels the owner drove himself on 2026-09-11 and 2026-09-12, against real
  accounts on this host: commands answered, files delivered, and a delivery-failure notice produced on
  purpose. The web console was not at fault, because it stopped keeping its own copy and reads
  `/api/v1/channels`, so the stale fact sat in the runtime. `channel list`, `status`, the TUI panels and
  `doctor` all render from the same array and move with it. WhatsApp Cloud stays "not yet verified":
  nobody has driven it, and that combination of a support commitment without evidence is the state the
  two axes exist to tell apart, so it keeps the middle state represented rather than leaving the axes to
  collapse into one. Four static surfaces move with the catalog because a CI gate fails closed on them:
  the per-key table in the channels reference, the `ChannelsConfig` doc comments, the JSON-schema
  snapshot those comments reach verbatim, and the two tests that pin each axis. The evidence table now
  carries dates instead of "never". No support value moved, no config key was added, and the schema
  stays at 32, because only description text changed.
- **The catalog says Lark has been driven, and moves it into the supported tier.** Lark read "under
  development" / "not yet verified" even after commands, an outbound file, a restart, and an allowlist
  edit in both directions were all exercised against the owner's real workspace between 2026-09-16 and
  2026-09-18, with a `config.toml` watcher fix along the way for the allowlist half. Lark now reads
  "supported" / "verified", the same promotion Discord, Slack and WhatsApp Web already had. Its inbound
  image path reaches the model, but describing an image was not driven: the deployed provider has no
  vision capability, and the evidence table says so rather than claiming a pass. No support value moved
  for any other channel, no config key was added, and the schema stays at 32.
- **The first-run wizard's channel picker tidies its "Under development" section.** The heading was
  italic and sat flush against the locked rows below it, and both the heading and the locked rows
  started one column short of the usable rows' text. The heading is now bold rather than italic, one
  blank line separates it from the section above and none from the rows below, and the heading plus
  the locked rows line up with the usable rows' text column.
- **The rejected-sender WARN names both the `/bind` guest path and the `/claim` owner path.** The line
  every channel emits for an inbound message from a sender not in its allowlist only pointed at
  `/claim <code>` (mint with `rantaiclaw channels pair --channel <channel>`), which grants the sender
  owner rights. It now also names `/bind <code>` for the guest path (mint with the same CLI plus
  `--no-owner`), so an operator reading the journal sees both ways to allow the sender and can pick
  the one they want. The fixed prefix operators grep for is unchanged.
- **WhatsApp groups: the bot now answers only when it is @-mentioned or replied to.** In a group
  chat every message from an allowlisted member used to get a reply, and every message from anyone
  else produced a rejected-sender warning — in an active group that meant the bot answered things
  nobody asked it and the journal filled with warnings. Now only messages that @-mention the bot
  (by its phone number or, since groups often address by LID, by its LID) or that reply directly to
  one of the bot's own messages are answered; commands need the mention too (`/new @RantAIClaw`).
  The bot's own mention token is stripped from the text the model sees, so it is not asked about a
  bare string of digits. Unaddressed group messages are dropped without a reply or a warning and
  do not enter the conversation history. If the linked account's phone number and LID are both not
  known yet, group messages are ignored and the journal says so once. Direct messages are unchanged.
- **Slack channels: the bot now answers only when it is @-mentioned or in a thread it has posted in.** In a
  channel, a private channel or a group DM every allowlisted message used to get a reply. Now only messages that
  @-mention the bot or that reply inside a thread the bot has posted in are answered; commands in a channel need the
  mention too. The bot's own mention token is stripped from the text the model sees. Unaddressed messages are dropped
  without a reply or a rejected-sender warning. Thread memory is in-process and bounded to the most recent 1,000
  thread roots, so after a daemon restart a follow-up in an old thread needs a mention again. If the bot's user id
  cannot be resolved at listener startup, channel messages are ignored and the journal says so once. Direct messages
  are unchanged.

### Fixed

- **The in-chat approval gate can be answered, and a denial says the tool did not run.** A queue
  holding two `shell` requests could be answered by neither reply form and sat until auto-deny, and on
  Slack the platform swallowed every reply the prompt suggested. Approvals now resolve by request id,
  and the prompt prints a form the platform delivers. After two refused `rm` calls the bot used to tell
  the owner the file was deleted while it was still on disk; a denial now tells the model the tool did
  not run. Slack also receives over Socket Mode when an app token is set. No approval is loosened, and
  the approval and shell-allowlist parsers accept exactly the forms they accepted before. (#778)
- **`/model` and `/models` say the switch applies to the whole conversation.** They replied that it
  applied "for this sender session", but a route override is keyed by the conversation, so in a group
  one member's `/model` changes the model for everyone. The reply now says so. (#783)
- **`rantaiclaw channel doctor` reads WhatsApp Web from its saved session.** It built the channel in
  the CLI process and asked for a live client that only the daemon's listener creates, so a working
  WhatsApp Web always read unhealthy. It now checks the saved session file, the same offline probe
  `rantaiclaw doctor` uses, and says "session present" or names what is missing. (#830)
- **A fresh TUI `/setup telegram` now defaults to answering groups only when addressed.** The bot-mode picker's
  first option — the one Enter selects — wrote `mention_only = false`, so a new setup still answered every group
  message the bot received while the schema 33 serde default, the gateway and the legacy wizard all write `true`.
  The first option now writes `true` (mention or reply counts as addressed; DMs always pass) and the second writes
  `false`, matching the rest of setup. Telegram's first label, "Direct messages only", described no actual
  behaviour — `false` means "answer every group message" — so it and the second label now say what each mode does.
  Discord already defaulted correctly; its first label now also says that a reply counts, not only an @-mention.
- **Multi-line provisioner messages keep their line breaks in the TUI setup overlay's RECENT log.** The
  overlay stored each `ProvisionEvent::Message` as one log entry and drew each entry as a single ratatui
  `Line`, and a `\n` inside a `Span` is not a line break — so the Slack setup checklist collapsed into one
  wrapped paragraph ("…the fetch failed.App-level settings: …"), its indentation surviving only as stray
  double spaces. The overlay now splits an entry's own line breaks at render time: the first line keeps the
  severity prefix, continuation lines indent two spaces under the entry body, blank lines stay blank, and
  the "row N/M" scroll counter counts every rendered line so scrolling still reaches the end. Storage stays
  one `String` per event, single-line messages render byte-identical to before, and the narrow-terminal
  compact fallback is unchanged. A render test over a `TestBackend` buffer pins the row layout and the
  counter.
- **A context-window overflow closes its turn in history.** The overflow branch compacts history, tells the
  chat "Please resend your last message", and finishes the turn — but it left the user turn appended at the
  start of the turn unpaired, so the resent message landed as a second consecutive user turn merged onto the
  failed one. The branch now appends the failed-turn marker as an assistant turn before replying, the same way
  the capability and generic error branches beside it already do.
- **A scheduled agent job's reply no longer reaches the daemon journal.** Scheduled agent jobs ran
  through the single-shot path that also backs `rantaiclaw agent -m`; its final-reply print wrote
  every scheduled reply into the journal under systemd (observed 2026-09-25). `run_with_scope` now
  takes an explicit silent flag: the scheduler and the daemon heartbeat pass true, the CLI passes
  false. `rantaiclaw agent -m` still prints and stays pipeable, scheduled jobs and the heartbeat
  no longer write replies to the journal, and `chat` now prints its reply once instead of twice.
- **The Slack `warning` caveat no longer claims DMs are dropped.** The Socket Mode + `channel_id`
  check in `src/gateway/config_api.rs` returned a string saying "the bot will ignore direct
  messages and every conversation except that one" — true of the old (pre-#844) filter, but the
  filter was already changed to let DMs through, and the operator-facing caveat kept the old
  wording. The caveat now reads "Socket Mode is on and channel_id is set: the bot ignores every
  channel except that one. Direct messages still reach it. Clear channel_id to accept every
  channel." (the byte-for-byte string the console already renders), and the helper that produces
  it is renamed from `socket_mode_dm_caveat` to `socket_mode_channel_filter_caveat`. The four
  condition branches (both fields, just app token, just channel_id, neither) keep their shape; only
  the body and the name change. The doctor check `slack_listen_gap` returns `None` when both
  fields are set, so it carried no false claim to retract.
- **The vision sentence names the provider, and the user turn is paired.** The capability branch in
  `src/channels/dispatch.rs` shipped the user-facing sentence and returned without pairing the user
  turn appended at the start of the turn, so a vision refusal left the conversation holding an
  unpaired user turn and the next message landed as a second consecutive user turn. The branch now
  appends `FAILED_TURN_MARKER` the same way the generic error path does, so the next question is not
  merged onto the failed one. `ProviderCapabilityError::user_facing_message` also swapped "the current
  model" for "the current provider" — the field carries the provider key, not a model id, and
  threading a model id through would have widened the struct's surface for a value that is at most
  one display hop away.
- **The vision-capability error is a sentence, not a cut-off code.** The previous reply used the
  generic `⚠️ Error: provider_capability_error provider=… capability=… message=…` format and
  `sanitize_api_error` truncated it at `MAX_API_ERROR_CHARS` (200), so the user saw the prefix and
  the only useful clause ("switch to a vision-capable model") was cut off; observed on Lark with
  MiniMax-M2.5. `ProviderCapabilityError::user_facing_message` now builds a one-sentence reply
  naming the channel's command prefix and `/model <id>` for the switch, with a vision-specific
  branch and a generic fallback for other capabilities. `src/channels/dispatch.rs` walks
  `err.chain()` for the typed error and routes it through the same draft/send path the other
  failure branches use; the full structured error stays in a `tracing::warn!` record.
- **Plain-text channels keep a single line break.** The plain renderer in
  `src/channels/format/plain.rs` pushed a single space for both inline soft breaks and hard breaks,
  so a two-line reply rendered through `RenderTarget::Plain` arrived as one joined line; observed
  on Lark with `/model`'s "Current provider: … Current model: …". The renderer now emits `\n` for
  both break kinds, scoped to inline soft/hard breaks — surrounding renderers for tables, lists, and
  block quotes do not flow through `inline_text`. The light renderer already did this; plain was
  the divergent sibling.
- **The strict delta gate measures each file's changed lines in one coordinate system.** The
  classifier previously concatenated `git diff BASE..HEAD` ranges (HEAD line numbers) with
  `git diff HEAD` ranges (working-tree line numbers) on the same file, so an uncommitted prepend
  above a committed warning could shift the warning out of every range and miss it as a new
  warning. Dirty files now take ranges from one `git diff --unified=0 BASE --` (committed plus
  uncommitted, all in working-tree numbering — what `cargo clippy` actually reports), so the
  shifted warning lands inside the range. Clean files keep the `BASE..HEAD` diff; it is the same
  unified-diff schema, so `parse_ranges` works unchanged either way. CI is unaffected (its tree
  is clean); the local gate the executor runs before committing is.
- **Slack setup shows the checklist before it asks for the bot token.** `/setup slack` and the
  headless provisioner opened with "Let's configure your Slack bot.", prompted for the bot token,
  and only then rendered `SLACK_SETUP_CHECKLIST` — so an operator following the wizard reached the
  list after already pasting a token that may have lacked `im:history` or `files:write`. The
  scopes and bot events on the checklist have to be set before installing the app, because
  installing is what issues the `xoxb-` token; the legacy wizard (#854, step 2) and the console
  card (#132) both already show it above the token input. The checklist `Message` now sits
  between the opening line and the `bot_token` `Prompt`; the `app_token` `Prompt` stays where
  it was, so an operator who already has a checklist can paste both tokens together.
- **First-run wizard dims locked channels under "Under development" heading.** The wizard's channel
  step used to render every channel provisioner as a selectable row, with no visual separation
  between the six usable and the eleven under-development channels; the runtime refused locked
  selections afterwards, but the missing presentation was the defect. The wizard now reuses the
  model `/setup channels` already ships: usable channels first, then a static "Under development"
  heading, then locked rows dimmed; cursor movement skips them, Space is inert on them, and Enter
  confirms a selection that never includes them. `src/tui/widgets/setup_overlay.rs::ActiveChoose`
  gains additive `heading` and `disabled` fields; the overlay's provisioner-prompt pickers
  continue to work without changes because they populate `heading: None` and
  `disabled: vec![false; options.len()]`. The wizard's chrome (STEP · CHANNELS, accent rule,
  subhead, hint) is incompatible with `ListPicker` mid-step, so the same picker the wizard already
  used was extended rather than swapped. `src/tui/widgets/list_picker.rs::filtered_indices` now
  hides a static heading when nothing under it matches the active query, so `/setup channels` does
  not show `Under development` while the operator is filtering for a usable channel.
- **README and `rantaiclaw integrations` describe the six usable channels correctly.** The header
  at `README.md:8` said "17 channels" against a catalog whose usable count is six; the channels
  table at `:255` listed Lark as not in a release binary while `channel-lark` is in `default`
  (`Cargo.toml:271`), and listed locked channels (Mattermost, DingTalk, Signal, …) with no
  under-development label. The README is now split into one table for the six usable channels
  and one for the eleven under development. `src/integrations/registry.rs` now ships entries
  for Lark and WhatsApp Web whose status derives from `channel_is_usable`; a new test fails if a
  `ChannelSupport::Supported` catalog key has no entry, or if an entry's status on an empty
  config disagrees with the catalog.
- **`build.rs` works in a git worktree and CI compiles `build.rs` changes.** `build.rs` declared
  `cargo:rerun-if-changed=.git/HEAD`, and `.git` is a file in a worktree (`gitdir: …`), so the
  declared path was missing — cargo reports `Dirty … the file '…' is missing`, reruns the build script
  and recompiles the crate on every build (every executor build was a full rebuild). `build.rs` now
  resolves the real paths via `git rev-parse --git-dir` (the per-worktree `HEAD`) and
  `git rev-parse --git-common-dir` (the shared `refs/` and `packed-refs` directory), and emits a
  directive only for a path it has confirmed exists; the build id tracks branch pulls through the
  resolved-ref path the same way it always did. `scripts/ci/detect_change_scope.sh` now treats
  `build.rs` as a Rust change so a PR that edits only the build script compiles it in CI.
- **The Slack setup checklist names every scope and setting Socket Mode needs.** The legacy wizard listed
  three scopes (`chat:write`, `channels:history`, `files:read`), the provisioner listed none, and docs
  §4.3 listed `connections:write` and `chat:write` only — so an operator following any of them got a
  bot that could not see DMs (`im:history`), could not read private channels (`groups:history`) or
  group DMs (`mpim:history`), could not upload files (`files:write`), and never enabled Socket Mode
  or subscribed to the four `message.*` events. There is now one shared constant
  `SLACK_SETUP_CHECKLIST` in `src/channels/slack.rs` that the wizard and the provisioner both render,
  and docs §4.3 enumerates the same list grouped by category. The `chat:write` /
  `connections:write` prose, the `app_token` shape, and the DM-filter paragraph from the previous
  Slack fix are preserved. Each scope, event, and setting carries a one-line citation to Slack's
  public docs.
- **Slack polling no longer re-answers the ten newest messages on every restart.** `listen_polling`
  started with `last_ts = String::new()`, so the FIRST `conversations.history` request after a
  start carried no `oldest=` and Slack answered with everything since ten minutes ago — including
  messages the bot had already answered in the prior run. Every restart under the polling
  transport replayed the last ≤10 messages. The listener now seeds `last_ts` with one cheap
  `limit=1` fetch against `conversations.history` before the loop, using Slack's clock so a
  host with the wrong time cannot seed too early. Any failure (network, `ok: false`, empty
  history) leaves `last_ts` empty, matching the pre-fix behaviour; the second tick onwards was
  already correct because `handle_inbound` updates the cursor after each batch. The Socket
  Mode path (`socket_event_message`) is untouched.
- **Tests can no longer write to the operator's real audit log.** `record_tool_call` used
  to resolve its directory from the operator's home and the active profile, and any
  `#[tokio::test]` that exercised a tool through the agent funnel (five in
  `channels/mod_tests.rs`, two in `tools/delegate.rs`) silently appended to the real
  `audit.log`. A test build now refuses the real profile: `record_tool_call` only writes
  when `RANTAICLAW_AUDIT_DIR_OVERRIDE` points at a temp directory. The seven affected
  tests redirect to a temp dir via the existing `test_env::EnvGuard` pattern; future
  tests cannot reach the real profile by accident. Two new tests in
  `src/security/audit.rs` pin the contract (one asserts no write without the override,
  one asserts the write lands in the override dir).
- **A Slack direct message reaches the bot even when a `channel_id` filter is set under Socket
  Mode.** `socket_event_message` used to drop every event whose channel differed from the configured
  `channel_id`, and a DM's `D…` id can never equal a `C…` or `G…` filter, so direct messages were
  silently ignored. The filter now lets a `channel_type` `im` message through regardless of its
  channel id while still scoping public (`channel_type` `channel`) and private (`channel_type`
  `group`) channels to the configured one; a group DM (`channel_type` `mpim`) is scoped the same
  way. `docs/reference/channels.md` §4.3 describes the resulting rule.
- **WhatsApp Web routes the `/claim` pairing reply through the resolved phone-number thread.**
  A successful `/claim` used to send its confirmation to the raw event chat Jid, which on a
  LID-addressed DM is an `@lid` the operator never sees. Normal replies resolved it first, but
  the pairing send skipped that step, so a `/claim` that succeeded silently dropped its
  confirmation in a thread WhatsApp does not show in the phone-number chat. A pure helper
  does the LID-to-PN mapping without a live wa-rs client; the resolution step is now a thin
  wrapper around it; the pairing send takes the sender's already-resolved phone number and
  calls the helper, so the pairing reply lands on the same thread a normal reply would.
- **Re-running the WhatsApp Web setup keeps the session and allowlist, normalises numbers.**
  Re-running setup pointed the channel at a fresh, unlinked session file every time and
  replaced the allowlist with deny-all. An operator's `0812…` or `62812…` typed without the
  leading `+` was saved as-is, so the runtime's `+E.164` sender rewrite never matched, and
  the "E.164" label never showed an example. Both the provisioner (TUI overlay and headless)
  and the legacy onboard wizard now read the existing section before prompting and offer its
  session path and allowlist as defaults, so Enter keeps them byte-identical; every typed
  entry runs through the same helper the gateway uses to save operator edits, and an invalid
  entry fails the run with the helper's own sentence; the prompt label shows `+E.164` so the
  country code is obvious without reading the docs. The helper itself now refuses a leading
  `0` with its own sentence, since the original "use digits with an optional leading +" was
  the wrong sentence for the operator's most common mistake.
- **The pairing QR disappears once the phone links.** The TUI overlay stored each QR and
  drew it whenever one was stored, so a device that had already linked still showed a QR
  inviting another scan; nothing cleared it on a prompt, a success message, done or failed
  event. The headless renderer printed a full block per QR rotation, so each new code
  stacked on top of the previous one (the payload itself stayed in stderr, which a managed
  daemon's journal captures). The overlay now drops its stored QR on any of those four
  events; multiple QR events still replace each other. The headless renderer carries render
  state across events: on a tty stderr it emits the ANSI cursor-up + clear escape before
  drawing the new block; on a non-tty stderr it prints one short "QR refreshed" line on each
  rotation, so the payload stays out of any captured stream.
- **The CLI, pairing and scheduled delivery refuse a locked channel by name.** `rantaiclaw setup
  <name>` (interactive and `--non-interactive`), `/pair` in the TUI, `rantaiclaw channels pair`, the
  `issue_pairing_code` tool, and a scheduled job's `delivery.channel` all used to accept a locked
  channel's real catalog key and either run its setup flow, mint a pairing code nothing would ever
  claim, or save a cron job whose output could never be delivered. Each now refuses with a sentence
  naming the channel and that it is under development, before anything is written; `gateway` and
  every usable channel are unaffected. A cron job's `delivery.channel` is checked on both creation
  and every later edit, so a job cannot be re-pointed at a locked channel after the fact either — a
  job already carrying one (from before this check existed) still fails cleanly at send time instead
  of erroring past a missing gate, and the attempt never touches the stored job. Mattermost, which is
  locked, is also dropped from the small set of channels cron can announce to at all, and from the
  legacy `onboard` channel menu's selectable choices (still named in a dimmed note below it).
  `rantaiclaw integrations` now shows a locked channel as "under development" via the same catalog
  label doctor and `channel list` use, rather than "Active" or "Available".
- **A locked channel's populated table is never started, and every surface says so.** The channel
  factory used to build every configured channel unconditionally; a channel outside the supported
  six (Telegram, Discord, Slack, WhatsApp Cloud, WhatsApp Web, Lark) now stays unbuilt even when its
  config table is filled, with one WARN naming the table and the reason at daemon start. `doctor`,
  `channel list` and `status` show a configured locked channel as "under development · not started"
  instead of the same wording a channel nobody set up gets. The config section itself is never
  touched or removed.
- **The TUI's channel picker dims a locked channel and refuses to open it.** `/setup channels` and
  the `/setup` category count used to list and open every channel provisioner, including the eleven
  outside the supported six; picking one queued a provisioner that would only warn at daemon start
  that its table would never run. The picker now lists usable channels first, an "Under development"
  heading, then the rest disabled — the cursor skips a disabled row on every kind of movement and
  Enter does nothing on one, even when a search narrows the list down to just it. `/setup <name>`
  for a locked channel answers that it is under development and opens nothing. The first-run
  wizard's own channel step uses a different, simpler picker that cannot take a disabled row without
  its own rewrite; it still lists every channel, locked or not, and is not covered by this fix.
- **The daemon starts channels for a WhatsApp-Web-only config, and warns about a table it cannot
  run.** `has_supervised_channels` and the onboarding wizard's `any_channel_set` each hand-listed the
  channels that count as "configured," and both lists fell behind when `whatsapp_web` got its own
  config table: a host with only `[channels_config.whatsapp_web]` set ran the gateway but never
  started the channel supervisor, and the onboarding wizard kept re-prompting for channels as if none
  were set up. Both now derive their answer from the channel catalog directly, so a channel cannot be
  silently missing from one of two hand-copied lists again. Following the catalog also means a table
  whose feature is not compiled into this build (Matrix without `channel-matrix`, say) no longer
  starts an empty supervisor for it — the daemon now logs one WARN naming the table and the reason
  instead.
- **A revoked sender's next message is dropped, not answered.** Every live-allowlist channel
  (Telegram, Discord, Slack, WhatsApp Web, Lark) refreshed its allowlist only when dispatch dequeued
  a message, and never re-checked the sender against the fresh list afterward. A sender removed from
  the console reached the model and its tools one more time, because the listener had already admitted
  their message under the old list before the refresh ran. Dispatch now re-checks the sender through
  each channel's own matching rule (Telegram's numeric-id/username pair included) right after the
  refresh, and drops the message with one INFO line if it no longer passes — before any command,
  model call or tool. Pairing (`/bind`, `/claim`) is unaffected: every listener already handles those
  before a message ever reaches dispatch.
- **Re-adding a sender takes effect from the config write itself, not the next message.** The
  revocation fix above still left the opposite case broken: a sender added back to `config.toml` was
  rejected by the listener's stale in-memory list until some *other* message reached dispatch on any
  channel (or the daemon restarted) and triggered the refresh that also happens to apply this
  channel's edit. Each channel runtime now keeps its own `config.toml` watcher alive for as long as
  it runs and applies a change the moment the watcher's debounce fires, independent of traffic.
  `ConfigWatcher` no longer exposes its tick channel as a public field — a caller that moved the
  receiver out on its own, without keeping the watcher itself alive, silently stopped seeing ticks;
  it now exposes `changed()` and `try_changed()` instead, and the two existing hot-reload consumers
  (the TUI, the gateway) were updated to use them.
- **Lark tells the model it can attach a file.** `send_attachment` shipped in plan 379, but nothing
  overrode `delivery_instructions` (the trait default is `None`), so the model was never told the
  marker syntax and the upload path went unreached — the bot told the owner it could not send
  attachments "on this WhatsApp/Telegram channel" while chatting on Lark. Lark now returns the same
  shared instructions Telegram, Discord, Slack and WhatsApp Web do. A non-success inbound media
  download now logs one WARN naming the platform, the HTTP status and the real per-message id
  (Telegram's chat message, WhatsApp Cloud's `wamid`, Lark's `om_…`, never the media/file handle
  used to fetch it), and never the URL's query string or a bearer token — the previous silence is
  why a failed Lark image download left no trace of why in the journal. The required Lark
  app scopes are documented (`docs/reference/channels.md` §4.11): `im:resource` covers uploading, but
  reading an inbound image's own resource needs the separate `im:message:readonly` scope, missing from
  the scope table an operator was given, and its absence answers Lark error `99991672`.
- **A channel listener gets two more seconds to finish closing before the supervisor drops it.** On
  shutdown, the supervisor raced the same cancellation token against the listener's own future with a
  plain, unbiased `select!`; a listener honouring the token by sending a close frame (Lark's WS) could
  lose that race and be dropped mid-close, live evidence showed it happening more often than not. The
  cancel arm now always wins, and the listener gets a two-second grace period afterward to finish on
  its own before it is dropped — a bound, not a guarantee, so a close that occasionally needs longer
  can still be cut short, just far less often than before. A listener that ignores the token entirely
  is still dropped once that grace period elapses, so restarting a channel is never blocked on one
  that never reacts to shutdown.
- **Set-aside WhatsApp Web session files keep names SQLite can reopen.** When the runtime moved an
  unreferenced session into `workspace/.unlinked/`, each `-wal` and `-shm` companion got the base name
  twice, `<unix>-whatsapp.db-whatsapp.db-wal`, so a session restored by moving the files back and
  dropping the prefix would open without its WAL, which holds most of its recent state. A companion now
  keeps the base name plus its own suffix, `<unix>-whatsapp.db-wal`. Files already set aside under the
  old names are left as they are.
- **A WhatsApp Web link from the console starts the channel.** After the phone linked, the gateway
  saved the session and the allowlist but never scheduled the daemon reload, so the console waited for
  a restart that did not come and WhatsApp Web stayed down until someone restarted the daemon. The
  reload is now scheduled once the save succeeds, the `connected` event carries
  `"restarts_runtime": true`, and the pairing client disconnects before that event is sent, so it no
  longer holds the session file when the channel starts. A save that fails still ends in `failed` and
  restarts nothing.
- **The WhatsApp Web pairing window no longer closes while a code is on screen.** It was 60 s from the
  start of the connection, which ended during the first QR code, so a phone that scanned a later code
  was cut off. It is now at least three minutes, set in one place that the console and `rantaiclaw
  setup whatsapp-web` share (the setup command had its own 120 s); a code on screen keeps it open
  until that code expires, and it stops when the phone accepts a code, after which the session has
  60 s to connect. A phone that refuses the link, or a connection WhatsApp refuses for good (an
  outdated client, a temporary ban), now shows why instead of "timed out", and codes that run out end
  as a timeout instead of "channel closed". A QR link no longer starts a pair-code request with no
  phone, which failed at once; with a phone set, `rantaiclaw setup whatsapp-web` now ends with the
  reason when that request fails, where it used to leave only the QR on screen. The journal logs one
  line per QR code shown and one when the phone accepts, with no code, number or JID.
- **WhatsApp Web numbers saved from the console match their senders.** The runtime compares an
  allowlist entry with the sender's `+` form, and the console handlers only trimmed, so `15551234567`
  saved as typed allowed nobody. `POST /api/v1/channels/whatsapp_web` and the pair request now save a
  number with its `+`, keep `*` and `lid:<digits>` as they are, and refuse any other entry with a
  `400` that names it.
- **A channel change from the console no longer SIGKILLs the daemon on systemd.** Disconnecting or
  reconnecting a channel asked systemd to restart this process, then waited for that restart job to
  finish in `schedule_daemon_reload`. The job first stops the unit — systemd sends SIGTERM to this very
  daemon — and the daemon could not exit because dropping the tokio runtime waits for blocking tasks,
  including the one parked on `systemctl`. The pair then sat there until `TimeoutStopSec=30` and systemd
  SIGKILLed the daemon, which skipped everything plan 353 built into shutdown. The in-gateway reload
  now uses a non-blocking entry point: `--no-block` on systemd so the job is queued and returns at once,
  `kickstart -k` detached on launchd, and a detached spawn on OpenRC. The blocking form stays reachable
  for the CLI, the TUI and the headless setup path, which live in their own processes and still need to
  report the restart outcome. A source guard test under `src/channels/mod_tests.rs` keeps the blocking
  form out of `src/gateway/`.
- **WhatsApp Web can be linked and unlinked from the console.** Until now the gateway could only set
  up Telegram, Discord and Slack on demand; WhatsApp Web could only be linked by scanning a QR in a
  terminal. `POST` and `DELETE /api/v1/channels/whatsapp_web` now exist alongside the other channels,
  and a `POST /api/v1/channels/whatsapp_web/pair` SSE stream relays the pairing QR (rendered server-side
  as inline SVG, never logged) until the phone scans or the gateway's timeout fires. Each link mints a
  fresh session file under the workspace (`whatsapp-<unix-seconds>.db`) so two clients never hold one
  session (plan 364 D-3), and on `Connected` the gateway persists the new path. An allowlist-only edit
  is applied live through `Channel::apply_allowed_senders` (`whatsapp_web.rs:1291`) and does not restart
  the runtime; `DELETE` clears the section and schedules the reload. Pairing is refused with `409` while
  a `channels_config.whatsapp_web` section already exists, and while another pairing is in flight — the
  in-flight flag is on `AppState` and a `PairDropGuard` clears it when the SSE stream drops, so the
  flag cannot leak if the browser closes the page mid-pair. The session files the loaded config no
  longer references are set aside under `workspace/.unlinked/<unix-seconds>-<basename>` on the next
  `build_channel_runtime`, before any channel listener can open them (plan 364 D-4, the part the first
  version of this plan could not make safe — recorded in `plans/364` row 367). A pure function in
  `channels/whatsapp_session.rs` does the move; nine regression tests pin the matrix (referenced vs
  unreferenced, with vs without `-wal`/`-shm` companions, files outside the workspace, second-run
  no-op). The `qrcode` crate's `svg` feature is enabled so the gateway can render the pairing QR inline
  without a new dependency. No config key, schema stays at 32.
- **Removing someone from Discord's or Slack's allowlist now takes effect without a restart.** When
  `config.toml` changes, the runtime pushes each channel's allowlist into the live channel so a
  tightened list does not wait, which is the whole point of applying it there. Both channels hold their
  allowlist behind a lock, but neither overrode `Channel::apply_allowed_senders`, so the trait's no-op
  default ran and both kept their boot-time list: a revoked user carried on talking to the bot until the
  daemon was restarted. Both now take the change live, storing the list exactly as configured, because
  the boot path and the reload path both carry the raw config entries and normalising on one side only
  would make the same entry behave differently depending on which path wrote it. Telegram and WhatsApp
  Web already did this. Separately, the credential checks for both channels are now callable outside the
  setup wizard, and the wizard calls the same functions, so the console and the CLI ask the platform the
  same question and read the answer by the same rule.
- **Discord shows a typing indicator, and Discord and Slack can now report unhealthy.** The runtime
  holds every channel as `Arc<dyn Channel>`, so a call resolves against that channel's
  `impl Channel for` block. Four methods were written in a plain `impl` block instead, where the trait
  object cannot see them: Discord's `start_typing`, `stop_typing` and `health_check`, and Slack's
  `health_check`. The trait's defaults ran in their place, a no-op for typing and `true` for health. So
  Discord had never shown "is typing..." since its first commit, and the supervisor's heartbeat and
  `rantaiclaw doctor channels` reported Discord and Slack healthy whatever their tokens said, while the
  careful probes written for them, Discord's `users/@me` and Slack's `auth.test` reading the `ok` field,
  never ran at all. The four methods now sit in their trait impls with their bodies unchanged. A refused
  Discord typing request is logged once per turn at WARN with the HTTP status only, where the loop used
  to discard every response. The guard that was supposed to catch this searched the whole file for the
  method's text, which the wrong block satisfies; it now requires the definition to sit inside
  `impl Channel for`, and a new guard reads the trait's method names from `traits.rs` and fails when any
  channel defines one outside its trait impl, so the next method put in the wrong block fails the build
  instead of going quiet. One new consequence worth knowing: on a host with no network, Discord and
  Slack now report unhealthy after three failed heartbeats, about 90 seconds, where they used to report
  healthy forever. That is the probe working. No config key, and the schema stays at 32.
- **A slash command addressed to another bot no longer runs here.** `parse_runtime_command` split
  `@<name>` off the verb and then matched the verb first, so `model`, `models`, `start`, `help`, `new`
  and `clear` were all answered before anything looked at who the command was for; only an unknown
  command ever consulted the name. In a Telegram group that meant `/new@otherbot` cleared this bot's
  conversation for everyone in the room, and `/model@otherbot` switched this bot's model. Addressing
  is now settled before any verb is matched, though still after the approval and pairing guard, which
  deliberately declines so the stage that owns those messages can consume them. A command carrying a
  name runs only when the name is this bot's, compared case-insensitively, and a bot that cannot learn
  its own name answers no addressed command at all. `Channel::bot_username` is a new defaulted trait
  method returning `None`, so channels with no `@` convention are unaffected, and Telegram answers it
  from the cache it already keeps. Separately, the provider-failure message now spells its command
  with the channel's own prefix, so Slack reads `models` rather than a slash form it can never
  deliver.
- **The model can no longer pass off the runtime's tool summary as its own.** `[Used tools: …]` is
  built by the runtime from the tools that actually ran and added to the history entry, never to the
  delivered reply, so a label inside a reply is one the model typed. On 2026-09-12 two Telegram
  replies carried one with no tool call in the turn at all, and the second sat above an invented
  config file, which is what made a fabrication read like a tool's output: an operator reading it
  would have believed a security posture the host does not have. Every such label is now stripped on
  the way to a person, wherever in the reply it sits, rather than only when it led the first line,
  and each one is logged at WARN with a count and no message text. History still records the
  runtime's own summary, and a reply that was nothing but a label still gets the ordinary
  empty-reply answer. The wider problem, a model stating things it did not do, is model quality and
  is not something the runtime can fix.
- **A turn stopped by a restart is recorded as stopped, so it is not answered later out of nowhere.**
  The inbound message is written to history before the model is called, so a turn the shutdown drain
  stops left an unanswered request behind. The conversation is told to send it again, and on the next
  turn the model answered the old request instead: on 2026-09-12 a greeting on Telegram received the
  1500-word story from the turn a restart had stopped, and a user who follows the notice and resends
  could be answered twice. History now records that the request was interrupted and never answered,
  on the restart path only, so a turn interrupted by a newer message from the same sender keeps its
  context exactly as before. The note is stripped from outgoing replies along with the runtime's
  other internal notes, so nobody reads it, and nothing is replayed.
- **A marker the model wrote as an example is no longer sent as an attachment.** Asked for a file
  that did not exist, the model explained what it would do and wrote the marker syntax inside
  backticks as an illustration. The parser took the illustration for a request, tried to attach a
  file literally called `...`, and the reader saw the example with its insides eaten, followed by a
  notice saying the attachment could not be delivered. A marker inside inline code or a fenced block
  is now left exactly as written, since the instruction tells the model never to wrap a real marker
  in a fence, and so is a placeholder target such as `...` or `<path-or-url>`, which is the form the
  instruction itself prints. Both rules reach an unclosed marker too, so an unclosed example stays in
  the text instead of being reported as a broken delivery. A real marker outside code is untouched.
- **A reset says what it did not clear, and how long a model choice lasts.** `/new` and `/clear`
  clear the conversation's history while the chat app goes on showing every earlier message, and the
  reply said nothing about that, so the person reading it could not tell what had happened. It now
  ends with a line in the channel's own name: Telegram and WhatsApp Web point at the chat's own menu,
  Discord says the messages stay because a DM has no clear-chat, and a channel whose behaviour nobody
  has checked gets the unchanged reply rather than an invented instruction. No hint quotes a menu
  label. The same reply now also says the model chosen with `/model` lasts until the daemon restarts,
  which is what actually happens: route overrides are held in memory and never written to disk. Slack
  is unchanged and still has no reset command, because a new top-level message already starts a new
  conversation there.
- **The model is told how to attach a file, and a broken marker is no longer silent.** The
  instruction named the five markers and nothing else: not that a marker needs no tool call and no
  approval, not which path form works, not that the file must already exist. Asked for the same file
  on 2026-09-12, WhatsApp attached it while Telegram answered that it does not support sending
  attachments and emitted no marker at all, and Slack guessed a `~/` path and then an absolute one.
  The instruction now states those promises and names the workspace path, which is why
  `Channel::delivery_instructions` takes the workspace. Separately, a marker that opened and never
  closed was copied into the reply verbatim with nothing logged at any level, so a Slack reader saw
  `[DOCUMENT:/abs/path` as text on 2026-09-11. The closing bracket is now looked for on the marker's
  own line, an unclosed known kind is logged at WARN naming the kind and the target, and where the
  rest of the line is an absolute path to a file that exists the attachment is delivered anyway.
  Workspace confinement is unchanged and still decided on the send path.
- **An attachment that could not be delivered is now said out loud, and the runtime's own bookkeeping
  never reaches the chat.** Every channel sends the reply text first and each attachment after,
  aborting on the first failure, and `send` returns one result, so a half-delivered reply looked
  exactly like one that never left: the journal recorded `failed to reply`, history recorded "the
  previous reply was not delivered", and the person waiting in the chat was told nothing. Observed
  three ways on 2026-09-12: the text landed without the file four times; a reply that was only a
  marker produced complete silence twice; and once a model read the history note back to the user as
  its answer, a 38-character reply that was exactly `(the previous reply was not delivered)`. Now a
  failed delivery sends one line to that conversation, in its own thread, naming the file that did
  not arrive, and it never claims the answer was lost when the text went through. History keeps the
  text the person actually read plus a note that the attachment did not arrive, so the model's next
  turn works from the truth, while the blanket marker stays for a reply that never left. All four
  internal history notes are stripped from outgoing replies, so a model that parrots its history
  cannot deliver the runtime's bookkeeping to a user.
- **An attachment the model named with a bare file name or a `~/` path is now delivered.** Every
  channel checked the marker's path exactly as the model wrote it, so a relative path resolved
  against the daemon's working directory instead of the workspace where `file_write` puts files, and
  `~` was never expanded. In one afternoon the model produced all three forms: `test123.txt` on
  Telegram and `~/.rantaiclaw/profiles/default/workspace/catatan.txt` on Slack both failed with
  "attachment path not found", while the absolute form was delivered. Telegram, Discord, Slack and
  WhatsApp Web now share one resolver: `~/` expands against `$HOME`, a relative path joins the
  workspace root, an absolute path is taken as written, and the file must then exist and pass the
  unchanged workspace confinement check. That check still refuses `../` and anything outside the
  workspace, so a reply a guest can influence cannot post `config.toml` into a chat.
- **A restart no longer cuts off a reply in silence.** A `rantaiclaw service restart` during a reply
  aborted the turn eight seconds after SIGTERM: the daemon gave the gateway and channels eight
  seconds each in turn, the gateway normally exits at once, and its unused time was lost. Drives on
  Discord and WhatsApp Web lost both the message and the reply, and nothing told the user. The two
  drains now share one 16-second deadline. A turn still running 12 seconds into the drain is
  stopped, and its conversation gets one line in its own thread saying the bot is restarting and the
  message should be sent again. A message that was queued, or waiting for a free worker, gets the
  same line instead of being dropped. Nothing is replayed after the restart, so a turn that ran
  tools never runs twice, and Slack's working notice is removed on the way out. WhatsApp Web stops
  forwarding new messages as soon as shutdown begins but keeps its connection until those lines have
  gone out, and the TUI now waits up to 16 seconds for the old channel runtime to close before it
  starts a new one.
- **Telegram and Discord forgot the conversation after every message, and `/model` never stuck
  there.** Since 2026-08-14 both channels put the id of the prompting message in `thread_ts` so the
  reply would quote it, and `thread_ts` is part of the conversation key. Every message therefore
  started a conversation of its own: the bot kept no history past one exchange, conversation-scoped
  memory never accumulated, and a `/model` switch was stored under the key of the `/model` message
  itself, so the bot answered "switched" and the next message ran on the old model. The quoted
  message now travels in its own field, `reply_anchor`, which is never part of the key, and
  `thread_ts` again means a platform thread (Slack, Mattermost). Replies still quote the prompting
  message, and `thread_replies = false` still turns quoting off. Three things change for operators.
  A chat on Telegram or Discord is one conversation again, so a `/model` switch there clears that
  chat's history, as the channels reference already says. Conversation-scoped memory now
  accumulates per chat; core memories, which the model saves with `memory_store`, were never scoped
  to a conversation and behave as before. History stored under the old per-message keys is no
  longer read and is removed by the 30-day retention prune at the next startup after it ages out.
  No config change and no migration.
- **Slack showed nothing at all while the agent worked**, which on an eighteen-second turn reads as
  a bot that never got the message. It was the only tier channel with no `start_typing` override, so
  it fell through to the no-op default while Telegram, Discord and WhatsApp Web all showed
  something. Slack has no bot-drivable typing indicator, and both other routes were closed —
  `agents.sessions.setStatus` needs an app reinstall, draft streaming needs a config key only
  Telegram has — so it now posts a short "working…" message and deletes it when the answer is
  ready. `chat:write` already covers both, so no new scope and no reinstall. The notice goes in the
  same thread as the reply, is removed on every exit path including a turn that errored or was
  cancelled, and is deleted before the answer is posted so the two never race. `start_typing` gained
  the reply's thread so a channel that shows progress by posting can put it where the answer goes;
  every other implementation ignores it.
- **Slack can send attachments now, which closes outbound media across all four tier channels.**
  It was the last one that could not, and the blocker was the `files:write` scope rather than
  missing code; the owner granted it on 2026-09-10. The upload is the three-call flow that replaced
  the retired `files.upload`: reserve a URL, `POST` the bytes, complete the upload naming the
  channel. Only the first and third calls carry the bot token and both go to the hardcoded
  `slack.com` host; the bytes `POST` carries no credential, which is why it needs no host pin,
  unlike the inbound path where `url_private` arrives in an event payload and does carry the token.
  Local paths are confined to the workspace by the same shared check every other uploading channel
  uses, and Slack is now in the class guard that fails if any upload path stops calling it. A reply
  goes to the same thread as the answer. The pin holding Slack's `delivery_instructions()` at `None`
  moved in this change rather than ahead of it, and now sits on Mattermost, which still has no
  upload path.
- **The reason recorded for skipping Slack's "working" indicator turned out to be wrong.** The
  2026-09-09 note said `agents.sessions.setStatus` could be skipped because draft streaming would
  give the same signal without an app change. Draft streaming is gated on `stream_mode`, and that
  key exists exactly once in the schema, on `TelegramConfig` — so Slack has neither, and the note
  pointed at a substitute that does not exist. The channels reference now says which channels
  stream drafts, that the blocker is a per-channel config key rather than platform support, and
  what a WhatsApp Web implementation would cost: the throttle default is one edit per second and a
  turn may run to `message_timeout_secs` = 600 scaling 4× with depth, so 600 to 2,400 edits for one
  reply, against a platform that marks every edit "Edited" and only allows them for 15 minutes.
- **WhatsApp Web can send attachments now**, which leaves Slack as the only tier channel that
  cannot. The same five markers every delivering channel uses, the same shared parsing, and the
  same workspace confinement: a reply is influenced by whoever is chatting, so a local path is read
  only from inside the workspace. Each marker kind builds its own message type rather than being
  flattened to one, because the recipient's client renders on that and the upload is encrypted
  under a bucket chosen by the same kind — a video uploaded as an image is undecryptable on the
  other end, and nothing on the sending side sees it fail. `[VOICE:…]` sets `ptt`, which is the
  only thing distinguishing a voice note from an audio file. A URL is sent as text for WhatsApp to
  preview instead of being re-uploaded.
- **Slack's inbound-image support needed a scope nobody was told to grant.** The first-run wizard
  listed `chat:write, channels:history`, and `url_private` (the only way to fetch an upload) is
  authenticated behind `files:read`. So the feature that shipped could not work on a workspace set
  up by following our own instructions: the image arrived as a note saying the fetch failed. The
  wizard now lists `files:read` and says what it buys. A workspace configured before this has to
  add the scope and reinstall the app.
- **Slack outbound attachments are blocked on a scope decision, not on code**, and the docs now say
  so rather than leaving it looking unimplemented. Uploading needs `files:write`, which means
  editing the app's scopes and reinstalling it into the workspace. That is the operator's call, so
  `delivery_instructions()` stays `None` for Slack until it is made deliberately; telling the model
  otherwise would leak `[IMAGE:…]` to readers as literal text.
- **Discord can now send attachments, which only Telegram could.**
  `delivery_instructions()` was overridden by `telegram.rs` alone; the other fifteen channels took
  the `None` default, so the model was never told how to ask for an attachment and never tried.
  Outbound media was a Telegram feature by accident of who had been wired. Discord now advertises
  the same five markers and uploads a local file multipart, or passes an `http(s)` URL through for
  the platform to unfurl. The marker parsing, the URL test and the workspace confinement moved out
  of `telegram.rs` into `channels::media` so there is one vocabulary and, more importantly, **one**
  copy of the confinement check: a reply is influenced by whoever is chatting, and a prompt
  injection naming the config file would otherwise post provider keys and the bot token into the
  chat. A class test now fails if any channel's upload path stops calling it — added because
  deleting that call from Discord's sender left every direct test of the helper green. Slack still
  returns `None` and is still not told the syntax, which is the honest answer until its upload path
  exists.
- **WhatsApp Web could not see an image either, and its module header said otherwise.** The
  channel had no media path at all: `download`, `upload` and `ImageMessage` appeared nowhere in
  `whatsapp_web.rs`, and the only "media" mention was a comment on the HTTP client handed to the
  `wa-rs` bot builder. Meanwhile the module header advertised "Full Baileys parity (groups, media,
  presence, reactions, editing/deletion)", which describes the library rather than this
  integration. Inbound images now download through `wa-rs` (`ImageMessage` already implements its
  `Downloadable` trait) and pass through the same per-sender budget, size cap and byte sniffing as
  every other channel, with rejections becoming a visible note. An image sent with no caption is
  no longer dropped as an empty message. The header now says what this module actually does, and
  says outbound media is still missing.
- **Slack dropped a message that carried a photo, and could not see an image in one that got
  through.** Two separate faults. `socket_event_message` returned `None` for every message with a
  subtype, and Slack delivers an upload as `subtype: "file_share"`, so a captioned screenshot over
  Socket Mode was discarded whole and the bot never answered. On the polling path a photo with no
  caption has empty `text` and was treated as an empty message. Slack now accepts `file_share`
  (and only that subtype), treats a message carrying files as a message, and fetches each upload
  through the same `media.rs` budget gate every other channel pays into. Because `url_private` is
  authenticated, this is the one channel that must send its bot token to fetch an attachment, and
  the URL comes from the event payload: the token goes only to `slack.com` and its subdomains over
  HTTPS, and a file named on any other host becomes a visible note with no credential sent. Slack
  also had no `[multimodal]` caps at all and used struct defaults; the factory now passes the
  operator's. A class test reads each tier channel's inbound collector and fails if one downloads
  media without charging the shared budget.
- **WhatsApp Web now has its own config table, and the transport is no longer guessed.**
  `[channels_config.whatsapp]` carried both transports, and `WhatsAppConfig::backend_type()`
  decided which one ran by looking at which keys happened to be filled: `phone_number_id` meant
  Cloud, `session_path` meant Web, neither meant Cloud anyway. The mode was never something the
  operator stated. Web keys move to `[channels_config.whatsapp_web]`, and writing that table *is*
  the declaration. `backend_type`, `is_web_config` and `is_ambiguous_config` are deleted.
  **Config schema 31 → 32**, with an automatic migration: `session_path`, `pair_phone` and
  `pair_code` move, `allowed_numbers` is copied so both transports keep the allowlist they had,
  and a `[channels_config.whatsapp]` left with no Cloud keys is removed rather than kept as an
  empty table reporting a channel that cannot run. **Downgrading is a manual edit** — see
  "Schema version and downgrades" in the config reference. The two transports stay mutually
  exclusive at runtime, Cloud first, because both return `"whatsapp"` from `Channel::name()` and
  `channels_by_name` is keyed by that name; an unusable Cloud table no longer shadows a working
  Web one, which the old `phone_number_id` check happened to allow. `whatsapp_web` also gets its
  own catalog row, its own `doctor` probe key, and its own section in the config reference.
- **`check_channel_maturity.sh` failed silently on the two cases most likely to hit it.** A
  catalog key with no matching `ChannelsConfig` field aborted the whole script under
  `set -euo pipefail` with an empty exit 1, no message; and a key the row regex could not read
  (`[a-z_]+`, so any hyphen) was skipped without a word, in a gate whose own header says it is
  fail-closed. Both now print what is wrong and which key caused it. Found by hitting the first
  one while splitting the WhatsApp row.
- **`doctor` told operators to set a Slack `app_token`, and no supported setup path could write
  one.** Both paths hardcoded it. `provision/channels/slack.rs` bound
  `let app_token: Option<String> = None` and `wizard.rs` bound `let app_token = String::new()`,
  each under a comment claiming Socket Mode was not implemented, which stopped being true when
  #778 landed it. So every operator who set Slack up through an official path got polling, and
  the diagnostic then sent them to a config key only hand-editing `config.toml` could produce.
  Both paths now offer an optional app-token prompt that names the token shape (`xapp-`) and the
  scope it needs (`connections:write`), takes the value as a secret, and says what skipping costs
  in the same words the runtime warning uses, which is now a shared constant rather than a third
  copy to drift. Empty stays valid and still means polling. The token's shape is only warned
  about, never enforced: `apps.connections.open` is the real check and it opens a live socket, so
  setup must not call it to validate a string, and `doctor` keeps that verdict.
- **`always_ask` was silently discarded under `Full` autonomy.** `needs_approval` returned early on
  `Full`, nine lines above the check it was supposed to reach, so the list was never read: an
  operator who wrote "run by yourself, except for the dangerous things" had the second half of
  that sentence dropped without a word. The default list is not empty either. It ships
  `["ssh", "pty"]`, the two remote-install tools whose whole point is to prompt even after a
  session "Always", so any deployment that raised autonomy to `Full` lost that guarantee. The
  `always_ask` check now sits above the `Full` branch. It stays *below* the `ReadOnly` branch,
  because under ReadOnly the tool does not run at all and a prompt would ask the operator to
  authorise something the policy refuses anyway. The change can only add prompts, never remove
  them: the sole altered outcome is `Full` plus a listed tool, which went from "runs silently" to
  "asks". **Operators running unattended `ssh` or `pty` under `Full` must now empty `always_ask`**,
  because a non-interactive surface answers its own prompt with a denial.
- **The audit log wrote `approved: true` as a constant, so it could not prove that anyone had
  approved anything.** Two sites in `agent/loop_.rs` filled the field with a literal, which meant
  a `Full`-autonomy run that never raised a prompt and an owner tapping "approve" produced
  byte-identical records. A log that always says `true` stores no information, and it is worse
  than no log because it looks like evidence. The boolean is now a three-state
  `ApprovalOutcome`: `granted` when a human answered a prompt, `not_required` when policy let the
  call run unprompted, and `denied` when it was refused. Only the branch that actually consults a
  human may name `granted`; every other record takes the outcome the caller tracked. **The audit
  line format changes**: `action.approved` (boolean) is replaced by `action.approval` (one of
  `"granted"`, `"not_required"`, `"denied"`), so anything parsing `audit.log` needs updating.
  A source-reading test pins the class, refusing any second site that writes `granted` and any
  refusal path that pushes a result without auditing it, so the third site cannot be added
  tomorrow with the old constant.
- **The runbook told the maintainer to find the previous release with `git describe
  --tags --abbrev=0`, and at `8dcefe0~1` that answers `v0.29.0-alpha`.** It walks ancestry, so
  it steps straight over `v0.30.0-alpha`, which the 2026-09-07 trailer-strip force-push
  detached from `main`. A maintainer following the recipe compares schema 28 against 31 and
  writes "this release carries a migration and does not roll back cleanly" into public release
  notes, when for anyone sitting on v0.30.0-alpha the rollback is clean. The file is internal;
  the sentence it produces is not. The recipe now orders release tags by version, and it takes
  the list from `check_release_tag_ancestry.sh --list-release-tags` rather than spelling out a
  second copy of the glob-and-sort, so "a release tag" keeps one definition. Verified at
  `8dcefe0~1`: the old line returns `v0.29.0-alpha`, the new one returns `v0.30.0-alpha`.
- **Nothing checked that a release tag matched the version it claims, and one release already
  did not.** `cut_release_tag.sh` verified the tag format, a clean tree, `HEAD == origin/main`
  and non-duplication, with zero references to `Cargo.toml`; `pub-release.yml` did not check
  either. Sweeping all 134 tags found **`v0.5.1`, published 2026-04-28, cut from a commit whose
  `Cargo.toml` still read `0.5.0`** — its release binary answers `rantaiclaw 0.5.0`, confirmed
  by downloading it. The check now exists in both places: in the script, which refuses before
  it touches the network and prints both values; and in `pub-release.yml`'s `prepare` job,
  because a tag pushed by hand never runs the script and `prepare` is the only gate every
  publish passes through. It fails before a single artefact is built. Seen to refuse and seen
  to accept, in both places.
- **A guest who hits the owner-only ceiling is told how to become an owner.** Each
  `deny_reason` arm used to suggest the guest allowlist, which misleads an operator who
  is not yet recognised — the real path is `rantaiclaw channels pair --channel <name>`
  on the host, then `/claim <code>` in chat. All three denial texts now end with that
  sentence, named through a single helper so a future wording change lands in one place.
  The channel name stays as the literal `<channel>` placeholder, because the gate does
  not know which channel it runs on.
- **Discord and WhatsApp Web answer a command addressed to them by name.** `/new@<botname>` (or
  `/clear@<botname>`, `/start@<botname>`, etc.) used to be answered as "addressed elsewhere" on
  both channels and silently consumed, because only Telegram overrode `Channel::bot_username` and
  the trait default returns `None`. Discord now caches the `users/@me` username on first call and
  answers from the cache; WhatsApp Web answers to the linked account's phone number, refreshed
  once `listen` connects to wa-rs, because that is what WhatsApp's own @-mention inserts into the
  message text, not the push name, so an operator addressing the bot in a group chat works the
  same way it does on Telegram. Both overrides sit in their `impl Channel for` blocks; a copy in a
  plain `impl` block would compile and never run because the runtime holds channels as
  `Arc<dyn Channel>`. The `None` default is kept for every other channel and for both of these
  before they learn their identity, so a bot that has never looked up its own identity answers no
  addressed command at all. No config key, schema stays at 32.
- **The Slack wizard's Slack setup step reads as one numbered bullet again.** When the wizard's
  inline checklist was replaced by the shared constant, the step lost its number: the wizard
  printed "1.", then a multi-line `print_bullet` for the checklist (which only indented the first
  line), then "3." — step "2." was missing and the body lines collapsed into the surrounding output.
  The wizard now calls a small `print_step_block` / `render_step_block` helper in
  `src/onboard/wizard.rs`, which prefixes the bullet with "› 2. Configure the Slack app" and
  indents every body line under the title. The shared `SLACK_SETUP_CHECKLIST` constant also now
  carries the `files:read` consequence sentence (what the scope does and what happens without it)
  so both the wizard and the provisioner render it. The provisioner is unchanged; only the constant
  and the wizard's renderer move.
- **Three audit-trail comments now describe what the code does.** Round-2 review of #853 and #852
  found three comments that pointed at behaviour that did not exist. The 4-line doc on the
  `audit_actor` parameter in `src/agent/loop_.rs::execute_tool_calls_collecting` claimed the
  executor derived `"guest"` from `guest_gate` when the caller left `audit_actor.role` empty — no
  such derivation exists, `role` is whatever the caller passed. The doc on `AuditActor` in
  `src/security/audit.rs` said non-chat surfaces record their surface name as `user_id`, while
  `AuditActor::surface()` ignored its `_name` argument and returned `Self::default()`. And the
  polling-seed test in `src/channels/slack.rs` (added in #852) carried a half-sentence that did
  not describe what its assertion actually checks. The doc on `AuditActor` and the doc on
  `AuditActor::surface` now say what the code does — non-chat surfaces record the surface name on
  `channel` only, so `sender` and `role` stay empty — and the constructor drops its unused
  parameter; the 21 call sites in `src/agent/loop_.rs`, two in `src/agent/agent.rs`, and one each in
  `src/gateway/mod.rs` and `src/tools/delegate.rs` were updated to match. The derivation claim in
  `loop_.rs` is gone, the doc comments around `audit_actor` parameter blocks now say `role` is
  whatever the caller passed, and the half-sentence in the slack test is removed. No audit-record
  shape change.
- **The default runtime proxy client now bounds every request.** `build_runtime_proxy_client` left
  the per-request timeout unbounded, and a silent upstream (a peer that accepts the TCP handshake
  and never replies) could pin the dispatch loop indefinitely until the operator restarted the
  daemon. The default builder now delegates to the bounded `_with_timeouts` variant: a 10-second
  connect timeout and a 120-second request timeout. Every caller that uses the default proxy
  client is affected — the channel senders (telegram, discord, slack, mattermost, lark, dingtalk,
  qq, whatsapp, whatsapp_http), the custom-tunnel client, the browser tool, and the embeddings
  memory backend — so a slow upload or download that used to finish now aborts after 120 seconds
  with a request-timeout error rather than hanging the dispatch loop. The bound matches the
  provider HTTP clients (openai, anthropic, copilot, openrouter, bedrock, glm, gemini,
  compatible), which already used 120 seconds. No config key, schema stays at 32.

### Security

- **rustls 0.23.45, for RUSTSEC-2026-0285.** rustls 0.23.43 accepted TLS 1.3 handshake messages sent
  at the wrong encryption level after a key change in the same record (GHSA-2mjx-qc3c-rqvc, scored
  `C:L`, no integrity or availability impact). The gateway, the providers and the WhatsApp Web
  transport all speak TLS through it. `Cargo.lock` only. (#818)
- **Tool-call audit records now name who asked and whether they were an owner or a guest.** The
  audit's on-disk shape (`audit.log`, JSON lines) used to write `.with_actor(channel, None, None)`
  for every tool call, so a denial on a multi-user chat channel could not say whose call it was or
  whether the caller was an owner. The record now carries the chat sender id on `user_id` and the
  role (`"owner"` or `"guest"`) on a new `actor.role` field; non-chat surfaces (CLI / scheduler /
  webhook / delegate) keep both empty, with `channel` distinguishing them. The change is additive
  on disk — `actor.role` carries `#[serde(default)]` and the `user_id` slot is reused, so audit
  records written by older builds still parse, with the role reading as `None`. No config key,
  schema stays at 32.
- **Lark's connection URL no longer reaches the journal with its credential.** `listen_ws` logged
  the WebSocket endpoint URL Lark hands back on every connect and reconnect, and that URL carries
  an `access_key` query parameter — a connection credential written to the systemd journal at INFO,
  the same class of leak plan 352 closed for message text. The line now logs scheme, host and path
  only. The log-scan guard from plan 352 is extended to catch a future line that interpolates a
  WebSocket or endpoint URL by name, including through an inline `{name}` capture, not just a
  positional argument. **Journals already holding the old line still carry the credential**; a
  restart requests a fresh endpoint URL from Lark, and the console can confirm afterward whether
  its `access_key` changed. Consider `journalctl --user --vacuum-time=2d` (or another retention
  window) to clear the old entries.
- **Rejected senders' identifiers no longer reach the journal at WARN.** WhatsApp Web, Discord,
  Slack and Lark all wrote the full sender identifier at WARN whenever the allowlist refused an
  inbound message — a normalized phone number, a Discord `author_id`, a Slack `U…` user id, or a
  Lark `ou_…` open_id — which on a personal WhatsApp Web logged every stranger who wrote to the
  owner. Every one of the six sites now redacts the identifier through `crate::security::redact`
  before a shared helper sentence names the on-host `rantaiclaw channels pair --channel <key>`
  and the in-chat `/claim <code>`; the full identifier moves to a DEBUG line that an operator
  has to opt into. **Journals already holding the old lines still carry the unredacted numbers
  and ids;** a restart redacts only new messages. Consider `journalctl --user --vacuum-time=2d`
  (or another retention window) to clear the old entries.
- **Channel logs no longer carry message or reply text, and Telegram's startup pairing code no
  longer reaches the journal.** Two INFO lines in the dispatch core wrote the first 80 characters
  of every inbound message and of every reply on every channel, and the gateway wrote the first 50
  of every webhook message (WhatsApp Cloud, Linq, Nextcloud Talk). A drive found owners' messages,
  the head of a base64 photo, and an owner-granting pairing code typed as `claim <code>` without
  the slash, all in the journal. Those lines now log the message id and its length in characters.
  Telegram printed a one-time pairing code with `println!` whenever `allowed_users` was empty, and
  a managed daemon's stdout is the journal. It now prints the code only to a terminal, and
  otherwise logs that a code comes from `rantaiclaw channel pair --channel telegram`, which a
  running Telegram channel accepts without a restart. A test reads every log and print call in the
  channel modules and the gateway's webhook hand-off, at every level, bare macros and inline format
  arguments included, and fails when one names message text. **Journals written by 0.31.0-alpha
  and earlier may still hold message text and Telegram pairing codes**; upgrading does not rewrite
  them.
- **Cargo-deny now ignores `RUSTSEC-2026-0292` (`imbl-sized-chunks` 0.1.3) with the rest of the
  `imbl`/`matrix-sdk` tree.** The advisory was published after 0.31.0-alpha's CI ran green; it
  flags a use-after-free / double-free in `Chunk` and `InlineArray` removal methods reachable from
  safe Rust when an element's `Drop` panics. The trigger requires a panicking Drop impl — none of
  our code or matrix-sdk's internal types exhibit that pattern — and the path is opt-in (`--features
  channel-matrix`); the upstream fix is `imbl-sized-chunks >= 0.2.0`, which matrix-sdk 0.18 has not
  yet pulled in. Reviewed with the other imbl/matrix-sdk entries; revisit on 2026-11-15 or when
  matrix-sdk ships an imbl bump.
- **The gateway's startup pairing code no longer reaches the journal.** The gateway printed the
  one-time code as a framed banner with `println!` whenever `require_pairing` was on and the
  operator had not bound a token yet, and a managed daemon's stdout is the journal, so the code
  that grants a bearer token through `POST /pair` was readable by anyone who could read the
  user's journal while it was valid. The banner now prints only when stdout is a terminal, and
  on a non-tty stdout it points at `rantaiclaw channels pair --channel gateway` (mints a code on
  demand, picked up by the running gateway on the next pairing message without a restart) and
  `rantaiclaw ui start` (pairs the web console itself). The log-scan guard from #827 is extended
  to recognise a binding that holds a pairing code, so a future inline `println!("…{code}…")`
  in `src/gateway/mod.rs` fails the guard. **Journals written by 0.31.0-alpha and earlier may
  still hold gateway pairing codes**; upgrading does not rewrite them.

## [0.31.0-alpha] — 2026-09-08

Two waves in one tag. Wave 3 landed on `main` on 2026-09-07 and was never cut, so
everything it did has been sitting unreleased for a day; this release ships Wave 3,
Wave 4 and the channel-label split together.

**Rolls back cleanly to v0.30.0-alpha.** The config schema stays at **31** and the
sessions store at **1**, so a config this binary writes still loads on the previous
one. Rolling back past v0.30.0-alpha does not work — v0.29.0-alpha reads schema 28.

What an operator will actually notice:

- **A configured MCP server now reaches chat channels and cron**, not only the TUI
  and the gateway's `/api/v1` chat. Issue #283 is closed. The gateway's own
  `/webhook` path remains the one surface without MCP tools, and now says so
  instead of leaving it to be discovered.
- **An MCP server that dies is respawned.** Before this, one crashed server made
  every later call to it fail for the life of the process, with no log line at any
  level, while the other servers kept working.
- **`channel start` and `channels run` drain on SIGTERM.** Both printed a graceful
  stop they did not perform; a turn in flight was severed and the process exited
  143.
- **The channel catalog carries two axes**, support and verification, because one
  word was answering two questions. Four channels are supported, one has been
  driven against a real platform, and "supported but not yet verified" is now a
  named, legitimate state rather than a gap someone will close by demoting three
  channels.
- **The web console needs this runtime.** claw-ui **v0.3.28** reads both axes;
  against an older gateway it still lists the channels but claims no tier.

### Added

- **`GET /api/v1/channels` serves both axes.** Each entry gains `support` and `verification`
  alongside the fields the previous release published. `maturity` stays as a deprecated alias
  for `support`, read from the same catalog column so the two cannot disagree, and a test
  asserts that on the wire. New clients should read `support`.
- **`check_channel_maturity.sh` checks both axes on both static surfaces.** A docs row or a
  config-schema comment that renders the support label and forgets the verification one now
  fails the build, which is the specific failure the split exists to prevent. The two counts are
  asserted separately, because a single combined check would pass while a channel moved from one
  axis to the other.

- **`docs/reference/config.md` states that the MCP client speaks tools only.** It implements
  `initialize`, `tools/list` and `tools/call`; `resources/*` and `prompts/*` are not
  implemented, so a server exposing only those contributes nothing and appears as a server with
  no tools. The subset was real and undocumented — a silent subset of a published protocol is a
  support burden.

- **Channel maturity has one source, and six surfaces read it.** The owner's 2026-09-04
  decision — Telegram, Discord, Slack and WhatsApp Cloud are supported, the other twelve ship
  labelled *under development* — was written down nowhere a program could read, so no surface
  showed it and the README promised a label the code did not carry. `CHANNEL_CATALOG`
  (`src/channels/mod.rs`) now holds a `ChannelMaturity` per row, and `channel list`, `status`,
  the TUI's `/channels` and `/doctor` panels, `channels.auth` and `/api/v1/channels` all render
  that one value. The operator-facing string is defined once, in `ChannelMaturity::label()`.
- **`GET /api/v1/channels` returns the whole catalog.** It previously answered only
  `{"configured": [...], "count": n}`, so a client could not learn that a channel *existed* —
  which is why the web console carried a second, hand-typed copy of the catalog whose own
  comment admitted the drift risk. The response gains `channels`: `key`, `label`, `maturity`
  and `configured` for all sixteen. `configured` and `count` are untouched and a test asserts
  they cannot disagree with the new array, so nothing written against the old shape breaks.
- **`Channel maturity surfaces match the catalog`, a blocking CI gate.** Two surfaces cannot
  read the catalog at runtime: the tier table in `docs/reference/channels.md` and the
  config-schema doc comments the console renders. The gate checks every catalog row against
  both — not a sampled one — refuses a second hand-typed copy of the label anywhere in `src/`,
  and fails if the supported count moves off four without the promotion evidence. It runs on
  the Rust side *and* in `Docs Quality`, because editing the docs table alone touches no Rust
  file. It was mutated five ways (flip a catalog row, edit either static surface alone,
  duplicate the label string, wrap a row over lines) and rejected each.
- **`docs/reference/channels.md` §0 defines both tiers and the promotion checklist** plan 321
  works against: a real account, a driven round trip read on a real client, the observations
  written down, and a `channel doctor` probe. A label without a definition is decoration.
  `probed_keys_cover_the_supported_tier` fails the build if a channel claims the supported tier
  that the doctor cannot check.
- **The config JSON Schema fingerprint moved, and no schema version did.** The tier is written
  into the `ChannelsConfig` field doc comments, which `schemars` publishes as `description`
  strings — so `config_schema_does_not_drift_unannounced` tripped, exactly as its own comment
  says cosmetic changes should. The accepted snapshot changes **16 lines, every one of them a
  `description`**: no key, type, required field or default moved, and
  `config_defaults_do_not_drift_unannounced` still passes untouched. `CURRENT_VERSION` therefore
  stays at **31** — bumping it would make every install run a migration that does nothing.

- **`release-process.md` now says what alpha means, and what beta and stable would require.**
  Over a hundred `-alpha` releases had shipped and the document contained no occurrence of
  "beta" or "stable" — not thin, absent. The alpha section names the three things that
  actually happened in the last three releases (schema v28 → v31, a rollback that does not
  migrate a schema back down, a default that switched itself on), and the beta/stable exit
  criteria are measurable rather than adjectival. Waves 4 and 5 are judged against that table,
  which is why it is written before them.
- **The README says what alpha means, above the install command.** It had not mentioned the
  word anywhere.
- **`Workflow Sanity (release tag ancestry)`** — asserts that every release tag still points at
  a commit reachable from `main`. `pub-release.yml` already refused to *publish* a detached
  tag and that guard works; what it cannot see is a history rewrite performed after a release,
  which is exactly what detached `v0.30.0-alpha`. This runs on pull requests, with a closed
  two-entry exemption list justified in `release-process.md`.
- **Two documentation gates that block, replacing two that only reported.**
  `docs_command_coverage.sh` had a nine-command exemption list and ran with
  `continue-on-error: true`; the list is gone, the exemption mechanism is documented as
  something a reviewer must agree to, and both CI sites are blocking. A new
  `docs_api_route_coverage.sh` does the same for HTTP: every route the gateway registers must
  appear in `docs/reference/api-v1.md`, which until now was a rule the page asked for and
  nothing enforced.
- **`SECURITY.md`, which the repository has been pointing at without having.**
  `.github/ISSUE_TEMPLATE/config.yml` links to the security policy and `CODEOWNERS` reserves
  the path; the file itself did not exist, so a reporter following either link arrived
  nowhere. It states supported versions (the newest release only — there are no maintained
  back branches), the private reporting route, an explicit in/out-of-scope list, and a 7-day
  acknowledgement aim with a 90-day disclosure window. Scope matters here: local tools ship
  enabled on purpose, so "the agent runs shell commands" is the product, while a path
  *around* a configured limit is a vulnerability. Linked from the README's Security section.

- **CI now builds at the MSRV the crate declares.** `Cargo.toml` says
  `rust-version = "1.91"`, and until now nothing compiled at it: nine jobs pin 1.92.0, the
  `channel-matrix` job 1.93.0 and the Dockerfile `rust:1.93-slim`. The new
  `MSRV (declared rust-version)` job reads `rust-version` out of `Cargo.toml` rather than
  pinning a number of its own — so raising the declaration cannot leave CI still proving the
  old one — and runs `cargo check --locked --all-targets` at it. It is wired into
  `CI Required Gate`, with self-test cases for both a failing and a skipped result, because a
  job the gate does not read is advisory while looking mandatory.
  **1.91 was verified to build before this landed; the declaration was accurate, only
  untested.**

### Changed

- **claw-ui pinned to v0.3.28.** Carries the console half of this release, and needs this
  runtime to render it: the channels panel reads the two-axis catalog (`support` plus
  `verification`) only this gateway serves, and against an older one it still lists the channels
  but claims no tier. The MCP panel also gains the `env` map the API had accepted all along,
  with stored values masked. `ui install` and `ui update` fetch that tag by default; `--ref`
  still overrides per invocation.

- **A channel now carries two labels, because one word was answering two questions and getting
  one of them wrong.** The catalog said Discord, Slack and WhatsApp Cloud were `Supported`, and
  `channels.md` defined *supported* as "someone has driven it against the real platform" three
  lines above a sentence reading "One has been driven against a real platform." All three
  statements were in the repository at once and they could not all be true.
  `CHANNEL_CATALOG` now carries a **support** axis (`supported` / `under development`, the
  owner's 2026-09-04 product commitment) and a **verification** axis (`verified` /
  `not yet verified`, whether anyone has driven a round trip). Nothing was demoted: the tier
  decision stands, and what changed is that the evidence stopped borrowing its word.
  `channels.md` §0 now names **supported + not yet verified** as a legitimate state rather than
  a gap, because that is the honest description of three channels today, and a contributor
  reading the old text would have "fixed" it by discarding an owner decision.
  `committed_but_undriven_is_a_legitimate_state` fails if that set ever changes, so the demotion
  cannot happen quietly.
- **The promotion checklist moved onto the verification axis, where all four of its items
  already lived.** Every one of them is about evidence and none is about commitment. The
  document now says outright that no checklist can move the support axis, in either direction:
  a channel can be committed to before anyone drives it, and driving one does not commit the
  project to it.
- **`channel list`, `status`, `doctor` and the TUI print both labels**, always and in a fixed
  order, so the three states an operator can meet read differently at a glance:
  `configured · supported · verified`, `configured · supported · not yet verified`, and
  `configured · under development · not yet verified`. Suppressing the second label for an
  under-development channel would leave a reader unable to tell a suppressed value from an
  absent one.
- **`doctor` coverage still follows the support axis.** `probed_keys_cover_the_supported_tier`
  requires a probe for every supported channel whether or not it has been driven. Narrowing it
  to the driven set would have stopped probing three channels the owner committed to, which is
  the opposite of what splitting the axes is for.
- **`docs/reference/channels.md` said "Seventeen channels are wired" against a sixteen-row
  catalog.** The number was typed rather than derived. `check_channel_maturity.sh` now spells
  out the catalog length and fails when the sentence disagrees with it.

- **All six release targets are measured, and the size gate stops crying wolf.** The earlier pass
  measured one target because cross-compiling six did not fit on the development machine's disk.
  It did not have to: the artefacts are published. Measuring the shipped `v0.30.0-alpha` binaries
  gives **20.48 MiB (aarch64-darwin) to 34.48 MiB (x86_64-linux)** — and the spread is the finding.
  Size pressure is **one target's problem, not the platform's**: the same source is 14 MiB clear
  of the cap on aarch64-darwin and **0.52 MiB** from it on x86_64-linux.
  `check_binary_size.sh` warned on *every* target of *every* release, because its 5 MB aspiration
  is below all six. That number is now reported rather than warned on — a warning that always
  fires is training, not information — and the 30 MB advisory is kept, because it fires on exactly
  one of the six and means "this one is close to the cap". Both ends were mutated: a file 40 bytes
  over the safeguard errors and exits 1; a 1 MB file stays silent.
- **Idle RSS for the gateway and the daemon, not just the TUI.** Those are the processes an
  operator actually leaves running, and they were the ones not measured: **gateway 26.7 MiB**
  (flat at every sample) and **daemon 30.3 MiB** (settling 29,768 → 31,032 kB over the first 30 s,
  then flat — the channel runtime, scheduler and heartbeat coming up, not a leak). Pillar 8's
  comparison row now carries all three instead of the TUI's number alone.

- **`docs/reference/channels.md` records what the supported tier has actually been driven
  against.** The tier is the owner's 2026-09-04 decision and says what this project stands
  behind; on its own it is not a record that anything was run. A new table under §0.1 says
  plainly that **three of the four supported channels — Discord, Slack, WhatsApp Cloud — have no
  credential in any profile or environment here and have never been driven**, and Telegram's row
  now carries its 2026-09-08 re-drive: `channel doctor` healthy, 45 s of clean long-polling, and
  a revoked token producing a rising 2→4→8→16→32→60 s backoff with the token absent from every
  log line. The inbound half was not re-driven — a bot cannot message itself.

- **`channels.auth` names configured channels it does not probe.** `doctor` probes exactly four
  keys, so a config carrying only `[channels_config.irc]` reported **"no channels configured"** —
  the check was silent about twelve of the sixteen. It now appends, for example,
  `not probed: irc (under development)`. Severity is deliberately unchanged: missing evidence is
  not a failure, and raising it would change `doctor`'s exit code for every operator running a
  channel outside the supported tier.

- **One release profile everywhere.** `pub-release.yml` built `--profile release-fast` while
  the Dockerfile built `--release`, so two artefacts of the same version differed in
  `codegen-units` (8 vs 1) and only one of them was measured. The Dockerfile now builds the
  profile that actually ships. The size gate's comment described `codegen-units=1` — the
  profile that does not ship — and now describes the one that does.
- **The binary-size gate runs on Windows.** It was `if: runner.os != 'Windows'`, so the one
  target whose binary nobody measures by hand was also the one CI skipped.
- **Pillar 8's footprint numbers are measured, not estimated.** Binary **34.5 MiB**
  (36,170,960 bytes) against a claimed `~12 MB`; idle RSS **27.4 MiB** against `~15 MB`; cold
  start under 10 ms against `< 200ms`. Method, date, toolchain and scope sit next to them —
  one target and one process, with the other five release targets stated as unmeasured rather
  than implied. Real headroom under the 35 MB safeguard is **~0.5 MiB**, not ~1 MiB.
- `crossterm` 0.28 → 0.29, because ratatui 0.30's backend is built on 0.29 and leaving ours
  at 0.28 put two copies of it in the build. The graph now carries one. Three further
  duplicates went with it: `rustix` 0.38, `linux-raw-sys` 0.4 and `windows-sys` 0.59.
- No TUI source changed. `ratatui` 0.30 split into `ratatui-core` / `ratatui-widgets` /
  `ratatui-crossterm`, but the APIs this console uses are unchanged, and the
  `unstable-rendered-line-info` feature it depends on still exists.

### Fixed

- **MCP tools now reach chat channels and cron — issue #283 closed.** A configured MCP server
  reached the TUI/CLI agent and the gateway's `/api/v1` chat and **nothing else**, because those
  two build an `Agent` (which splices MCP in) while the channel runtime and the cron/one-shot
  agent path assemble their own registries and never did. There was no error and no log line;
  the tools were simply absent, which is why it survived two waves of reading.
  The channel runtime connects **one pool when it starts** and every turn shares it. The cron
  scheduler owns **one pool for its whole life**, so a hundred scheduled jobs share one set of
  server processes; a one-shot `cron run` spawns its own and drops them with the registry, which
  is right for a process that exits. Connecting per message or per job would be the
  spawn-per-request mistake #697 fixed for the gateway, so which one a caller gets is an explicit
  argument rather than a default.
  **Driven, with three real `@modelcontextprotocol/server-*` processes**: the channel runtime logs
  `MCP tools added to the channel runtime count=36 servers=3`; a cron job called
  `mcp__filesystem__write_file` and the file appeared on disk; and under the daemon two scheduled
  runs both logged `pooled=true surface=scheduler` with **no second spawn** for the second run.
  Each subsystem keeps its own pool, so a daemon running channels, the scheduler and gateway chat
  with three servers configured runs up to nine server processes — bounded by subsystem count,
  never by traffic.
- **The gateway's own `/webhook` path still has no MCP tools, and now says so.** Its registry
  comes from a **synchronous** `ToolsFactory` closure and connecting a pool must await, so it is a
  signature change to a shared factory rather than a wiring fix. `config.md`, the `mcp` module doc
  and the `mcp.startup` doctor hint all name it as the one remaining surface instead of leaving it
  to be discovered.

- **`channel start` and `channels run` ignored every shutdown signal.** Both called
  `start_channels`, which passed a `CancellationToken` **nobody ever cancelled**, so SIGTERM took
  the default "terminate immediately" disposition and severed whatever channel turn was in
  flight. `channels run` prints *"Press Ctrl-C to stop, or send SIGTERM to PID n"* — a graceful
  stop it did not perform. The listener side of the contract already worked: `supervisor.rs`
  sleeps its backoff inside a `select!` on the token, so a cancel during a 60-second backoff
  window stops at once instead of waiting it out. Only the CLI entrypoint never sent one. It now
  uses the same three-line wiring the standalone `gateway` command and the daemon already use,
  through the same shared `daemon::shutdown_signal`. The `RANTAICLAW_AUTOSTART_CHANNELS=1`
  onboarding path is routed through it too — it had the same gap.
  **Observed**: SIGTERM during a backoff window now logs `Shutdown signal received; stopping
  channel listeners` and exits **0 in 15 ms**, where it previously exited **143** with no log.
- **`channels::start_channels` is deleted.** With both foreground callers routed through the
  signal-aware path it had none left, and its whole remaining character was "the entrypoint that
  silently ignores shutdown signals" — a trap for whoever called it next. The public-surface test
  in `mod_tests.rs` is updated deliberately, which is what that test exists to force.
- **An MCP server that dies is now respawned instead of failing every later call
  forever.** Driving three real `@modelcontextprotocol/server-*` processes through the gateway
  and killing one mid-session showed the state this replaces: every subsequent call to that
  server returned `Error: Broken pipe (os error 32)` for the life of the process, **with no log
  line at any level**, while the other two servers kept working. The client's own module doc
  claimed a `supervisor.rs` handled "crash recovery" — that file was deleted in Wave 2 as
  never-wired and nothing took over. `McpClient` now owns its spawn parameters and swaps the
  whole connection: on a dead-pipe, closed-stdout or timed-out request it respawns the server,
  redoes the `initialize` handshake **before** publishing the new connection, and retries the
  call once. Concurrent callers against one dead server produce one new process, not one each.
  A respawn that fails backs off 1 s doubling to 30 s, with **no attempt cap** — a cap would
  leave a server that recovers on its own unreachable until the whole process restarts. Both the
  death and the recovery log at `warn`.
- **`docs/reference/config.md` said "There is no crash supervision. If a server exits, it is not
  respawned."** True when written, wrong as of this change, and corrected — including what is
  still absent: this is per-connection recovery, so a server that dies and is never called again
  is noticed by nothing.

- **`docs/contributing/ci-map.md` was missing two of the nine required CI stages, and misdescribed
  two more.** It listed neither `msrv` nor `channel-matrix` — in the stage list, in the
  "every Rust stage" sentence, or in the failure-triage list — while
  `scripts/ci/required_gate.sh` has blocked merges on both since Wave 2. It also documented the
  test stage as `cargo nextest run`, which the workflow's own comment records as abandoned
  (`cargo test --locked --workspace -- --test-threads=1` is what runs), and marked `e2e` as
  "push to `main` only; not on PRs" two lines above the sentence saying it is no longer
  push-only. The `channel-matrix` entry now also carries **why that job pins rustc 1.93 when
  every other job pins 1.92** — the next person moving a toolchain pin has to account for it
  separately.
- **`channels.md` said the Matrix reply wiring was "blocked because the module does not
  compile".** It has compiled since the `matrix-sdk` 0.18 pin. The row now states the actual
  situation: `matrix.rs` declares no `render_target()`, never calls the renderer, and passes
  text to `text_markdown` for Matrix to render as GFM — so the wiring buys formatting control
  rather than fixing a leak. Re-confirmed on 2026-09-08 that the channel builds and its **33
  tests pass**; the file's `Cargo.toml:253` reference (now `:268`) was corrected too.
- **`channels.md` told an operator to `cargo check` a channel it never told them how to run.**
  The build-feature section now gives the actual build command, states that **no release binary
  carries Matrix or Lark**, and names the rustc 1.93 requirement — Matrix is the only part of
  this repository that needs a newer compiler than the crate's declared MSRV of 1.91.
- **The Matrix E2EE guide now separates what is verified from what is guidance.** It describes an
  encrypted transport, and it contained a validation flow and E2EE troubleshooting steps with
  nothing saying whether anyone had run them. A new section lists what is checked (the build, 33
  tests, the `formatted_body` assertion, the feature-gate reporting) against what is not (no
  message round trip against a real homeserver has ever been completed here; the key-sharing and
  device-trust behaviour is `matrix-sdk`'s and is exercised by no test in this repository).

- **`docs/reference/api-v1.md` no longer documents a gap that was closed.** Its
  `GET /api/v1/channels` entry described a "fixed, hardcoded set of seven" channels and a
  **Known gap** that Matrix, Linq, IRC and Lark would never appear. The endpoint has been
  derived from `CHANNEL_CATALOG` since the channel-roster unification; the page had not caught
  up, so the reference told operators a configured Matrix channel was invisible when it was not.

- **`backup/pre-trailer-strip-2026-09-07` is now on `origin` in both repositories.** It was
  local-only, which meant `94d7b18` (RantaiClaw) and `0f12c71` (claw-ui) — the commits their
  **signed** release assets name — stayed reachable on their remotes *only* because a tag
  pointed at them. One accidental tag deletion and a signed artefact would have referenced a
  commit that no longer existed. Neither tag was moved or deleted, and both releases are
  recorded in `release-process.md` as known-divergent-but-content-identical.
- Two pinned actions in `pub-docker-img.yml` carried version comments naming `v4` while the
  SHA was `actions/upload-artifact` v6.0.0 and `actions/download-artifact` v7.0.0. The pins
  were correct and unchanged; the comments a reviewer audits them by were not.
- **Dependabot was dammed shut in all three ecosystems, not just one.** Every
  `open-pull-requests-limit` was full — cargo 3/3, github-actions 1/1, docker 1/1 — by pull
  requests as old as 2026-04-20, so no newer update could be opened at all, including a
  security patch. Limits raised to 10 / 5 / 3 and the five stale requests closed so the
  updater re-proposes against the current lockfile.

### Security

- **`.gitignore` now covers the agent scratchpads**, `plans/` above all. These are working
  notes that name security holes before those holes are fixed, and one `git add -A` publishes
  them to a public repository. That already happened once: a branch on `origin` carried 283
  of them, including the audit index, until it was deleted on 2026-09-07.
  `plans/notes/017-loop-conflict.md` is untracked here; it stays in history and in every
  release tag from `v0.10.0-alpha`, which no ignore rule can change.

- **The release job that mints the signatures no longer runs an unpinned remote script.**
  `pub-release.yml` fetched `anchore/syft`'s installer from the project's `main` branch and
  piped it into a shell, inside the job that holds `contents: write`, `packages: write`,
  `id-token: write` and `attestations: write` and produces the cosign signatures. A
  compromise of that branch would have executed beside the signing credentials. It is now a
  version-pinned release tarball verified against a SHA-256 literal before it runs.
- **Every GitHub Action is pinned to a commit SHA.** Eighteen `uses:` references still
  pointed at moving tags — ten `Swatinem/rust-cache@v2`, four `docker/setup-buildx-action@v3`,
  three `docker/build-push-action@v6`, one `docker/login-action@v3`. Each is pinned to the
  newest commit within the major it already used, so this is a pin and not an upgrade.
- **`Workflow Sanity (pinned sources)` now enforces both.** A pull request that adds an
  unpinned `uses:`, or pipes a remote script into a shell, fails.
- **`ratatui` 0.29 → 0.30.2, which moves the TUI off three advisories.** `lru` goes
  0.12.5 → 0.18.4, clearing RUSTSEC-2026-0002 and RUSTSEC-2026-0253 (both unsound,
  memory-corruption class, patched in 0.16.3 and 0.18.2 respectively), and `paste` 1.0.15
  leaves the graph entirely, so the RUSTSEC-2024-0436 suppression in `deny.toml` — whose
  own comment said it "unblocks only on a ratatui 0.30 upgrade" — is deleted rather than
  re-deferred.

### Documentation

- **Nine CLI commands were undocumented, one of them the default.** `chat` — what you get by
  running `rantaiclaw` with no subcommand — plus `auth`, `permissions`, `personality`,
  `profile`, `session`, `insights`, `rollback` and `uninstall` now have reference sections
  written from the `--help` output of a binary built at this commit. `update` had no section
  at all, and `autonomy`, `memory` and `update` were missing from the top-level table.
- **`update --channel stable` does not mean what it sounds like**, and now says so: the
  channel filters on GitHub's *prerelease* flag (`src/lifecycle/update.rs:546`), not on the
  tag. Every release is tagged `-alpha` and published with that flag off, so the default
  channel installs alpha builds.
- **`doctor` and `doctor models` say which one they are.** They answer different questions —
  one reads local configuration and runtime state, the other asks providers over the network
  which models they serve — and a green `doctor` was being read as "my model works". Both
  commands now name the other in their own output, and `commands.md` has a table of the
  difference.
- **Seventeen registered HTTP routes were missing from `api-v1.md`**: all of
  `/api/v1/config/*`, `/api/v1/cron/*`, `/api/v1/secrets`, `/api/v1/memory/{key}`,
  `/api/v1/channels/telegram`, and the five `/tasks*` routes. Notable contract facts now
  written down: `PUT /api/v1/config/autonomy` **accepts and ignores**
  `max_cost_per_day_cents` (replaced by `[cost] max_tokens_per_day`), `POST /api/v1/cron`
  returns `403` for agent jobs when `approval_owners` is configured, and `GET /api/v1/config`
  redacts by key *name* only.
- **`CLAUDE.md` contradicted itself in six places.** Three sections required EN/ZH/JA/RU
  navigation parity while two others declared the docs English-only and warned against
  promising translations that do not exist; the pillar list said nine when there are ten; and
  the collection tree was described as "forthcoming Phase B" when all twelve directories
  exist and only the hub, TOC and inventory remain at `docs/` root.
- **Pillar maturity tables now say when they were last read, and only where that is true.**
  Pillars 2, 4, 8 and 9 were re-read against the code and carry a 2026-09-07 stamp; the other
  six are marked **not re-read**, because moving a date without doing the work behind it is
  the drift these tables already had. Three rows were wrong: per-provider SSE streaming said
  "OpenRouter only … in v0.6.0" when every concrete provider returns `true` from
  `supports_streaming`; the MCP-reach row still called the gap "silent" after Wave 2 made
  `doctor` report it; and the `--all-features` row still blamed the matrix-sdk recursion
  limit, which the 0.18 pin resolved.
- **Sixteen tracked files configured agent harnesses this project does not use; they are
  gone.** `.coderabbit.yaml`, `.gemini/style-guide.md`, `opencode.jsonc` and the thirteen
  files under `.opencode/` each restated some part of this repository's architecture, review
  priorities or security boundaries, and each could drift from `CLAUDE.md`, the document that
  actually governs. An earlier pass in this same unreleased cycle kept them and gave each a
  `CLAUDE.md governs` header — which settled *which one wins* but left the repository carrying
  four instruction sets for tools nobody here runs. Neither Gemini Code Assist nor CodeRabbit
  has ever reviewed a pull request in this repository. `AGENTS.md` stays: it is the one
  cross-harness entry point contributors and other tools look for by convention, and all it
  does is point at `CLAUDE.md`. It no longer calls itself the *OpenCode* execution protocol,
  which stopped being true the moment the OpenCode config went — it is now addressed to any
  agent that reads `AGENTS.md` by convention, and carries the same `CLAUDE.md governs` clause
  the removed harness files had. `.gitignore` also stops the replacement from recurring:
  per-developer harness configuration (`docs/agents/`, `CLAUDE.local.md`) is ignored rather
  than tracked.
- `docs/contributing/actions-source-policy.md` recorded SHA pinning as "deferred to Phase 2"
  and carried a Phase 1 allowlist that had drifted from the workflows in both directions —
  it listed `useblacksmith/*` and `DavidAnson/markdownlint-cli2-action@*`, which no workflow
  uses, and omitted `Swatinem/*` and `github/codeql-action`, which they do. Rewritten as
  Phase 2, with the actions-in-use list derived by a command rather than maintained by hand.
  The repository-side allowlist could not be re-exported without admin and is flagged as
  unverified rather than restated.

## [0.30.0-alpha] — 2026-09-06

Wave 2 of the production-readiness audit, complete: all twelve plans landed, in
twenty commits. Where Wave 1 fixed things that were wrong, Wave 2 mostly deleted
things that were not there — a sandbox layer with no caller, an MCP supervisor
that never ran, config keys nothing read — and then built the one guard the
product was missing: **an enforced daily token ceiling**. Eight channel listeners
learned to tell their supervisor when a credential is dead and three more learned
to stop when they are asked to, the gateway stopped running a second, divergent
copy of the channel turn loop, and every surface that prints a token count stopped
printing `0` when nobody reported one.

**This is the first release in three that changes behaviour on an install that is
already running.** Read the next section before upgrading.

### Operator-visible behaviour changes

**1. A daily token ceiling is now enforced — and on some installs it switches
itself on.**

`[cost] max_tokens_per_day` defaults to **2,000,000 tokens/day**, checked before
every turn on every surface (TUI, `agent run`, chat channels, the gateway, cron,
sub-agents). Past it, a turn is refused with an error naming the numbers and the
key; at **80%** (`warn_at_percent`) a warning is logged first.

**To turn it off, before you upgrade or after:**

```toml
[cost]
max_tokens_per_day = 0   # no ceiling; usage is still counted
# or
enabled = false          # no ceiling and no usage record
```

Whether it switches on depends on what your `config.toml` already says, and the
two cases were measured, not assumed:

| your `config.toml` | after upgrade |
|---|---|
| carries `[cost] enabled = false` (what `Config::save()` has always written) | **unchanged** — no ceiling, no accounting |
| has no `[cost]` section at all (hand-written / minimal configs) | `enabled` becomes `true`, ceiling active at 2,000,000 |
| fresh install | ceiling active at 2,000,000 |

Sizing: a heavy session with a large context can spend 50,000–150,000 tokens per
turn, so 2,000,000 is tens of turns in a day, shared across every surface using
the same workspace. It is a runaway brake — for a cron job or a channel that keeps
going with nobody watching — not a budget. The failure mode it must not cause is
"my agent stopped mid-afternoon and I do not know why": the refusal message names
the used/limit numbers and the key, the 80% warning arrives first, and usage is on
disk in `<workspace>/state/costs.jsonl`. The day rolls over at UTC midnight.

**2. Config schema v28 → v31 — three migrations in one release.** This release
does **not** roll back cleanly: a v31 config refuses to load on a 0.29.0-alpha
binary with `schema_version=31 is newer than this binary supports`. Keep a copy of
`config.toml` before first launch if you may need to go back.

- **v28 → v29** drops `[memory].chunk_max_tokens` and `[reliability].api_keys`
  from your file. Neither had a reader that acted on it. If you listed rotation
  keys under `api_keys`, you were never getting rotation — the code advanced an
  index and used the result to build a log line.
- **v29 → v30** adds `[tasks].api_enabled`, default `false`. Nothing is
  transformed, but see item 3.
- **v30 → v31** drops `[autonomy].max_cost_per_day_cents`,
  `[cost].daily_limit_usd` and `[cost].monthly_limit_usd`. **Nothing is
  converted** — none of the three was ever enforced, and cents cannot become
  tokens without prices this product does not ship. If you had set a money limit,
  you now have the token default above.

The sessions store is unchanged (v1).

**3. The nine `/tasks*` HTTP routes are off by default.** They answer `503`
naming the key until you set `[tasks].api_enabled = true`. `[tasks].enabled`
still governs the task store and the agent's nine task tools, which are
unaffected — the two used to be one flag.

**4. `[security.sandbox]` and `[security.resources]` are gone from the code.**
They were never part of the config schema, so **no migration removes them from
your file** — they will keep sitting there, ignored, with the same warning the
loader already emitted. They enforced nothing: the shell tool spawned commands
unwrapped. The confinement that does work is **`[runtime].kind`** (`native` /
`docker`), which the shell tool actually goes through.

**5. Unstable channels will reconnect differently.** Eight listeners — Slack,
Mattermost, Discord, Lark, Telegram, Signal, Email, Matrix — now return an error
to their supervisor on a transport or auth fault instead of swallowing it. The
supervisor escalates its backoff on an error and resets only on a clean exit, so a
flapping channel now backs off further between attempts, and a **dead credential
stops retrying** instead of reconnecting at poll rate forever. Three more —
WhatsApp Cloud, Linq, Nextcloud Talk — gained cancellation; they have no transport
to fault.

**6. `rantaiclaw gateway` standalone queues webhook turns.** The three webhook
handlers hand their message to the same dispatch loop every other channel uses,
so a webhook turn now waits behind `max_in_flight` instead of being spawned free.
A busy daemon can answer `503` + `Retry-After` to a webhook it previously
accepted; the message is not marked seen, so the platform's own retry delivers it.
Conversations on those three channels are now keyed by **room** rather than by
sender, and tool approvals there use `/approve <tool>` like everywhere else
instead of `Y`/`A`/`N`.

**7. Matrix builds again**, has a `Channel Matrix (build + test)` CI job, and
stays feature-gated (`--features channel-matrix`), out of every release binary,
and labelled under development. Building that feature needs **rustc 1.93+**; the
crate's own MSRV stays 1.91 and the release build is untouched.

claw-ui pin bumped to **v0.3.27**.

### Added

- **claw-ui pinned to v0.3.27.** Carries the console half of two changes in this
  release: the totals tile stops reporting `0 tokens` / `$0.00` for a thread no
  provider reported usage for (#112), and the Tools panel retires the money cost
  cap the backend no longer enforces (#113). Also a contract table covering every
  call `api.ts` exports (#111).

- **One enforced daily ceiling, denominated in tokens (config schema v30 → v31).**
  `[cost] max_tokens_per_day` (default **2,000,000**) is checked **before every
  turn**, on every surface that shares a workspace: the TUI, `agent run`, chat
  channels, the gateway, cron and sub-agents (`delegate`). A turn that crosses
  the line is allowed to finish; the next one is refused with an error naming the
  numbers and the key. `0` keeps the accounting and drops the ceiling.
  **`[cost] enabled` now defaults to `true`** — it was `false`, which meant the
  only runaway brake in the product was off on every install, and a brake that is
  off by default is not a brake. Usage lands in
  `<workspace>/state/costs.jsonl`; the day rolls over at UTC midnight.

- **`[cost.prices]` is back, as an optional operator-supplied table used only for
  reporting.** It was deleted as a dead key in schema v25 because nothing read
  it; it now has a reader. Keyed by the model id the provider reports, with
  `input_per_million` / `output_per_million`. A model with no entry — the default
  for every model — reports **"not reported"** rather than `0.00`, and a price
  with a missing, zero, negative or non-finite side is not a usable price: the
  record reports nothing rather than half a number. **Nothing is enforced in
  money.**

- **`rantaiclaw_channel_enqueue_rejected_total{channel,reason}`.** Counts inbound
  webhook messages the dispatch queue refused, labelled `full` (the queue is
  saturated) or `closed` (no dispatch loop is running). A message that never
  reaches the agent is otherwise invisible from the outside; the sender is
  answered `503` with a `Retry-After` and its idempotency claim is released, so
  the platform's own retry can deliver it.

- **`[tasks].api_enabled`, default `false` (config schema v29 → v30).** The nine
  `/tasks*` gateway routes are now opt-in. They are undocumented in `api-v1.md`,
  sit outside the `/api/v1` rate limiter and have no known consumer, so a fresh
  install stops serving them; they answer `503` naming the key until an operator
  turns them on. **`[tasks].enabled` keeps its `true` default** and its meaning —
  the task store and the agent's nine task tools — because the two used to be one
  flag, and closing the HTTP surface meant cutting a working agent capability.
  An install that was using those routes must set `api_enabled = true`.

- **Token counts are real where a provider reports them.** Every token count in
  the product was a hard-coded zero: no client parsed the `usage` block the major
  APIs return, and `ChatResponse` had nowhere to put one. `ChatResponse` now
  carries `Option<ProviderUsage>`, populated on the rig path (Anthropic, OpenAI
  and Gemini — the default backend for most providers) and summed across a turn's
  provider calls. **`None` and `Some(0)` are different answers**: a backend that
  reports nothing yields `None`, and the surfaces get no `Usage` event at all
  rather than a zero that reads as a measurement. Cost is still `0.0` — pricing is
  the enforcement half of plan 306 and is not in this change.

- **Wire-shape tests for the three provider client families.** `chat` and
  `chat_stream` on `RigProvider` — the default path for Anthropic, OpenAI and
  Gemini — had no response-shape coverage; the Ollama client had none either.
  Four fixtures now assert the request body that leaves the process (including
  tool definitions) and the `ChatResponse` parsed back from the reply
  (including tool calls, and multibyte text reassembled across stream deltas).
  Tests only; no runtime behaviour changed.
- **Every tool call is now audited — executed and refused alike.** The
  `AuditLogger` had no production caller for tool execution, so nothing was
  recorded while the docs said a trail existed. One JSON record per call now lands
  in `<profile>/audit.log`: channel, tool name, whether it was approved, whether
  it was allowed, whether it succeeded, and how long it took. **Tool arguments are
  never recorded** — for `shell` they are whatever the model composed, and for the
  file tools they are paths. Writes are best-effort and off the async worker: a
  failed append warns and never fails the tool call. `[security.audit]` still
  configures nothing (`SecurityConfig` is not a field of `Config`), so the trail
  runs on defaults — enabled, 100 MB rotation.

### Changed

- **WhatsApp, Linq and Nextcloud Talk turns now run in the channel dispatch loop,
  not in the gateway.** Each webhook handler ran its own turn: its own
  conversation history, keyed by *sender* while every polling channel keyed by
  *room*; its own `Y/A/N` tool-approval prompt and parser; no write to the
  channel history store, so a daemon restart wiped those threads while Telegram's
  came back; and no MCP tools. The handlers now verify the signature, dedupe,
  parse, and hand the message to the same `run_message_dispatch_loop` every other
  channel uses. **Three user-visible consequences.** Conversations on these three
  channels are now keyed by room: a group thread is one conversation for everyone
  in it, and one person speaking in two rooms has two. Tool approvals are answered
  with `/approve <tool>` / `/deny <tool>` (the wording every other channel already
  used) instead of `Y`/`A`/`N`. And a webhook turn now queues behind
  `max_in_flight` alongside polling-channel traffic rather than being spawned
  free — **a concurrency change**: a busy daemon can now refuse a webhook with
  `503` where it previously accepted every one. The queue holds 100 messages.

 is now stated instead of silent.** MCP tools are
  spliced into the registry by `Agent::build`, so they reach the TUI/CLI agent and
  the gateway's `/api/v1` chat — and **not** chat channels, cron, or the gateway's
  own webhook path, which assemble their tool lists without the splice. Previously
  a configured server simply produced no tools there, with no error and no log
  line. `rantaiclaw doctor` now says so next to `mcp.startup`, and
  `docs/reference/config.md` gains an `[mcp_servers.<name>]` section — the config
  reference had none at all. Issue #283 stays open: making MCP reach every surface
  needs a shared pool with one owner, which is a feature decision, not a cleanup.

- **Exactly one `Usage` event per turn, on both agent paths.** The interactive
  path emitted two (the shared loop and `Agent::turn_streaming` each sent one) and
  the channel/gateway/CLI path emitted none on any turn that used a tool.
  `TurnResult::usage` is now `Option<TokenUsage>`, and the gateway's SSE filter
  that dropped zero-valued usage events is gone — nothing emits one any more.

- **One metrics registry per process.** `create_observer` was called from six
  places, each building its own `PrometheusObserver` with its own registry, and
  `/metrics` served the gateway's. In daemon mode — where channels, cron and the
  heartbeat worker do the actual work — the served endpoint therefore described
  almost nothing. `daemon::run` now builds the observer once and hands the same
  one to the gateway supervisor, the channels supervisor, the cron scheduler and
  the heartbeat worker; a cron run started from the console reports into it too.
  Standalone entry points (`gateway`, `channel start`, the TUI, one-shot CLI runs)
  are separate processes and still build their own, which is correct. No global
  and no static: it is passed as an argument, so `run_gateway`,
  `start_channels_with_cancellation`, `cron::scheduler::run`,
  `agent::run_with_scope` and the cron execution chain each gained an
  `Option<Arc<dyn Observer>>` parameter where `None` means "build your own".
- **`docs/pillars/7-gateway-daemon.md` documents keys that exist.** Its example
  config named `[gateway] bind` / `auth_token` and `[observability] log_dir` /
  `prometheus`; none of those are fields of anything, so a config copied from it
  loaded as defaults and warned `unknown config key`.

- **A cron job's `session_target = "main"` now does what it says.** The value was
  accepted and advertised in the `cron_add` tool schema, and the scheduler treated
  it identically to `isolated`. It now selects the run's memory scope: `isolated`
  (the default, unchanged) keeps `cron:<job_id>`; `main` runs unscoped, on the same
  global tier the CLI and daemon use, so the job shares context with them. A job
  already set to `main` changes behaviour on upgrade — that is the fix, but it is a
  behaviour change.
- **README and pillar 4 now name the sets that exist.** `[runtime].kind` accepts
  `native` or `docker` (not `wasm`); the observability backends are OpenTelemetry,
  Prometheus, log and noop (not `broadcast`); skill authoring is the `author_skill`
  tool (not `skillforge`).
- **`docs/reference/config.md` documents `[tasks]`.** The key was default-on and
  described nowhere. The new section says what `enabled` gates (the nine agent task
  tools *and* the nine `/tasks*` gateway routes — one flag, two surfaces), and that
  those routes sit on the root router outside the `/api/v1` rate limiter.

### Removed

- **Three money limits that were never enforced (config schema v30 → v31).**
  `[autonomy] max_cost_per_day_cents` was printed by `rantaiclaw status` under a
  security heading and checked by nothing. `[cost] daily_limit_usd` and
  `monthly_limit_usd` were read by `CostTracker::check_budget`, which had no
  caller — and could not have worked if it had one, because there is no price
  source in the product: `[cost.prices]` was itself deleted as dead in v25, so
  every recorded cost was `0.00` and no spend could reach a dollar limit. The
  migration drops all three. **Nothing is converted**: cents cannot become tokens
  without the prices that did not exist, and an invented conversion would be the
  fabricated number this change removes — an install that had set a money limit
  gets the new token default. `status` now shows `Tokens/day`. The gateway's
  `PATCH /api/v1/config/autonomy` still **accepts and ignores**
  `max_cost_per_day_cents` for one release, so a console built against the old
  shape does not have its other autonomy edits rejected along with it.

- **The gateway's second tool-approval flow.** `ChannelApprovalStore` and the
  `Y`/`A`/`N` prompt+parser (`src/gateway/channel_approval.rs`) existed only to
  serve the three webhook handlers, which now use the channel relay like
  everything else. Two approval languages for one product, chosen by which
  transport a message arrived on, is a thing to have one of.

- **The sandbox layer, which enforced nothing.** `create_sandbox` and its
  Landlock, bubblewrap, firejail and Docker backends — 1,129 lines and 29 tests —
  had **no production caller**: the shell tool spawned commands unwrapped, and
  `[security.sandbox]` selected between four things nothing constructed. It also
  carried a **second process-spawn implementation**, so any future change to how
  commands are spawned would have had to be mirrored into code nobody ran.
  **What confines commands is `[runtime].kind`** (`native` / `docker`), which the
  shell tool actually goes through; the docs that described the sandbox now say
  so. The `[security.resources]` keys go too — `setrlimit` appears nowhere in the
  source, so nothing ever implemented them. The `landlock` crate dependency and
  the `sandbox-landlock` / `sandbox-bubblewrap` / `landlock` feature flags had no
  remaining consumer and are gone with it. **The audit log stays** — it was wired
  for tool calls in #723 and is not part of this. If OS-level confinement is
  funded, it returns as one backend wired into the shell tool, with its config key
  and its enforcement in the same change; git history holds the originals.
- **The MCP supervision stack, which never ran.** `McpRegistry`, `McpHandle` and
  `spawn_supervisor` — 492 lines describing respawn-with-backoff — had no caller
  anywhere, and the module doc claimed crash recovery the product did not have.
  Its own log promised "attempt n/5" while the failure counter gave up after four
  restarts, which is how you can tell nobody ever exercised it; it also carried a
  second process-spawn implementation alongside the live client. The lifetime that
  is real — the gateway's connected pool, reconnecting when `mcp_servers` changes —
  is untouched. If supervision is wanted it is built on that pool. Closes #282.

- **Three Prometheus metrics that were always zero.** `rantaiclaw_tokens_used_last`,
  `rantaiclaw_active_sessions` and `rantaiclaw_queue_depth` were registered and
  scrapeable with no production emitter — every `AgentEnd` passes
  `tokens_used: None`, and nothing sends `ActiveSessions` or `QueueDepth`. A
  registered gauge nothing feeds reads as a measured zero, which is a worse answer
  than no answer. The tokens gauge comes back with the emitter that fills it.

- **`[memory].chunk_max_tokens` and `[reliability].api_keys` — accepted, never
  acted on (config schema v28 → v29).** `api_keys` reached a round-robin helper
  whose result only ever became a log line; three of its four call sites already
  said "cannot apply (Provider trait has no set_api_key)". `chunk_max_tokens` had
  no reader anywhere — the datasheet RAG chunker that the docs named as its
  consumer hard-codes 512 — and the wizard and provisioner wrote it into every
  fresh config; both now stop. A `migrate_v29` arm strips both keys, so a config
  carrying them still loads. **Rolling back to a pre-v29 binary needs the config
  migrated back**: a v29 config is refused with `schema_version=29 is newer than
  this binary supports`. Keep a copy of `config.toml` before first launch if you
  may need to go back.
- **Three modules the product advertised and could not run.** `src/runtime/wasm.rs`
  (687 lines, 36 tests) was never declared as a module, has no `runtime-wasm` feature
  behind it, and imported a `WasmRuntimeConfig` type that does not exist — it could not
  compile, and `create_runtime` has no `wasm` arm. `src/observability/broadcast.rs` was
  likewise undeclared, with no `broadcast` arm in `create_observer`. `src/skillforge/`
  (1,118 lines) did compile, but `mod skillforge;` in `src/main.rs` was its only
  reference anywhere: no CLI verb, no config key, no caller.

### Fixed

- **A revoked Slack or Mattermost token no longer becomes a reconnect storm.**
  `Channel::listen`'s contract is that a transport or auth fault returns `Err`,
  and the listener supervisor doubles its backoff only when it sees one. Both
  polling listeners swallowed *every* error — including a 401 — back into their
  loop, so the supervisor kept resetting to the initial delay and re-polled the
  platform at the poll rate forever, while `health_check` still reported green.
  A 401/403 (and Slack's `200 OK` with `{"ok": false, "error": "invalid_auth"}`,
  which no status check can see) now ends the listener with an error naming the
  credential. Transient failures — 5xx, 429, timeouts, resets — still retry,
  because turning a blip into a give-up is the failure in the other direction.
- **The Mattermost listener honours cancellation.** It ignored the token it was
  handed and only stopped when its future was dropped; its 3-second poll interval
  is now raced against `cancel.cancelled()`.

- **A revoked Discord bot token no longer reconnects forever.** Discord answers a
  dead token in two places the listener ignored: `401` on the gateway lookup, and
  close code `4004` after `IDENTIFY`. The lookup's status was never read — a `401`
  body parses fine as JSON, so the missing `url` field fell back to a hard-coded
  gateway host and connected anyway — and every close frame was reported as a
  clean exit, which resets the supervisor's backoff. The status is now classified
  before the body is parsed, there is no fallback host, and close codes that need
  an operator change (`4004`, `4010`–`4014`) end the listener with an error while
  `4007`/`4009`/`1000` stay reconnects. A gateway **read error** returns `Err` too:
  it used to fall into `continue`, spinning the loop at full speed on a dead
  socket. Cancellation now sends a close frame instead of dropping the socket.

- **The TUI stops showing `0` for token counts nobody reported.** The agent emits
  a usage event only when the provider sent one, and several backends never do —
  so the session tally sat at its zeroed default and the status line, `/usage` and
  `/insights` all rendered `0` as though it had been measured. A turn that consumed
  zero tokens does not exist, so that zero could only ever have meant "unknown".
  The tally is now `Option`: the status line shows `—` (and drops the percentage,
  which was a percentage of an unknown numerator), and the two panels say
  **"not reported"**. Reported counts render exactly as before.

- **The three webhook channels stop when they are told to.** WhatsApp Cloud, Linq
  and Nextcloud Talk receive over HTTP, so their listeners have nothing to poll —
  each slept an hour at a time and relied on the supervisor dropping its future.
  `traits.rs` calls that drop a backstop for channels with nothing to tear down,
  not the contract. Each now awaits its cancellation token and returns, which also
  removes three hour-long timers that did nothing.

- **A wrong email password is reported instead of retried forever.**
  `listen_with_idle` retried every failure in its own loop, on its own backoff
  ladder that duplicated the supervisor's — so a rejected IMAP login looked
  exactly like a flaky network and the supervisor was told about neither.
  `connect_imap` now separates a refused login from everything before it (DNS,
  TCP, TLS), and a refused login ends the listener. The channel also honours its
  cancellation token for the first time: the IDLE wait — which defaults to **29
  minutes** — races `cancel.cancelled()`, the reconnect sleeps do too, and a
  cancelled session issues `LOGOUT` so the server releases the mailbox.

- **The Matrix listener reports a dead session and stops when asked.** Every sync
  error was logged as "retrying..." and slept five seconds, including
  `M_UNKNOWN_TOKEN` — which a homeserver that has forgotten this access token
  answers with forever. That now ends the listener; `M_FORBIDDEN`, `M_NOT_FOUND`
  and transport failures still retry. The token was taken as `_cancel`, so the
  sync loop only stopped when its future was dropped mid-request; it now breaks
  between requests, and the five-second retry sleep is cancellable.

- **A revoked Telegram bot token no longer polls forever.** Telegram reports
  failures in the body (`{"ok": false, "error_code": …}`), and the listener slept
  five seconds and asked again for every one of them — including `401`, `403` and
  the `404` a wrong token produces, because the token is a path segment. Those
  three now end the listener with an error naming the code. `409` (another process
  holding the same token) stays retryable, because it resolves when that process
  stops.

- **The Signal listener reports a refused events stream, and honours
  cancellation.** A `401`/`403` from signal-cli was logged and reconnected on the
  SSE backoff forever; it now ends the listener. Everything else — 5xx, a dropped
  stream, a connect error — still retries. The token was taken as `_cancel` and
  never used, so shutdown waited for the supervisor to drop the future: the SSE
  read and all three backoff sleeps now race `cancel.cancelled()`, and the
  reconnect window grows to a minute, which is how long a shutdown used to wait.

- **The Lark listener honours cancellation, in both modes.** `listen` took the
  token as `_cancel` and never passed it on, so neither the WebSocket loop nor the
  callback server ever saw it and shutdown relied on the supervisor dropping the
  future. WebSocket mode now closes the socket on cancellation; webhook mode uses
  `axum`'s graceful shutdown, so in-flight event callbacks finish and the port is
  released. A WebSocket **read error** returns `Err` rather than breaking to
  `Ok(())`, which had been resetting the supervisor's backoff on a dead socket.

- **The Matrix channel compiles again, and its tests run for the first time.**
  `matrix-sdk` 0.16 overflowed the rustc type-check recursion budget, so no CI job
  could build `src/channels/matrix.rs` — 1,194 lines and 31 tests checked by
  nothing, with a type error in the test module nobody had ever seen. The pin
  moves to 0.18, which type-checks at the default limit; the three stale test
  assertions are fixed (`allowed_users` became `Arc<RwLock<Vec<String>>>` when the
  allowlist was made runtime-mutable); and a **`Channel Matrix (build + test)` CI
  job** now builds and tests it on every Rust PR, wired into the required-status
  gate. Matrix stays feature-gated (`--features channel-matrix`), ships in no
  release binary, and remains outside the supported tier — labelled *under
  development* — because it has not been driven live against a homeserver.
  **Building with `--features channel-matrix` now needs rustc 1.93 or newer**;
  `matrix-sdk` declares that MSRV and no release of it both type-checks and
  builds on 1.92. Nothing else moved: the crate's declared MSRV stays 1.91, every
  other CI job stays on 1.92.0, and the release build is untouched — an
  unactivated optional dependency does not impose its `rust-version`.

- **Webhook-delivered WhatsApp and Linq messages now run under the operator's
  `[multimodal]` caps.** The gateway constructed its own channel instances for the
  webhook path while the channel factory built separate ones for every other
  transport, and the two had drifted: the factory applied `with_multimodal`, the
  gateway did not. The same image arriving over the webhook was therefore
  processed without the operator's limits. Both paths now go through one
  constructor per channel, so a future option cannot be added to one and
  forgotten in the other.

- **Two ways the audit log could eat its own records.** A record torn by a crash
  left the file without a trailing newline, and the next append glued itself to
  the broken line, losing *both*; the writer now heals the tail first. And
  `writeln!` on a `File` issues a separate syscall for the body and the newline,
  so two concurrent writers interleaved into one unparseable line — now one write
  per record. Neither was reachable before this release, because nothing wrote to
  the log often enough to race; both are covered by tests.

### Security

- **The `/tasks*` routes no longer return the operator's filesystem paths.**
  `tasks::store::open` wraps any failure with `Failed to open tasks DB at <absolute
  path>`, and the handlers echoed that string verbatim — not only on 500s, but on the
  404 and 400 paths that reach the same `open()`. All three error constructors now
  scrub through `redact_profile_paths` + `sanitize_api_error`, and the full chain is
  logged server-side instead.

## [0.29.0-alpha] — 2026-09-05

Wave 1 of the production-readiness audit plus the follow-up batch it produced:
fourteen fixes, none of which had reached a user. Five are security fixes (MCP
server credentials written to disk in the clear, credentials reaching the memory
store and cron announcements unredacted, a rate limiter keyed on an unvalidated
bearer, release signature verification that failed open), one is a session-killer
(history trimming split tool-call pairs, so every later turn in a tool-heavy
session got a 400), and one turned prose into outbound requests (a bare URL in a
model's reply became a `shell` `curl`). The rest cover headless setup honesty,
the gateway reading the config it is actually running, cron tool schemas, and one
answer to "can this provider send?" shared by every surface that asks.

**Config schema v27 → v28**: `[mcp_servers.<name>].env` values are encrypted at
rest, so this release does **not** roll back cleanly to 0.28.0-alpha — a v28
config refuses to load on a pre-v28 binary with `schema_version=28 is newer than
this binary supports`. The migrate arm itself transforms nothing; the one-time
re-encryption happens in `Config::load_or_init` during the write-back the version
bump triggers. Keep a copy of `config.toml` before first launch if you may need
to go back. claw-ui pin bumped to **v0.3.26**.

Five behaviour changes need an operator's attention:

- **`update` can now refuse on a machine without cosign.** Signature verification
  no longer falls back to a SHA-256 check against a checksum file served from the
  same origin as the archive. If cosign is missing or verification cannot run,
  the update stops; pass `--allow-unverified` to proceed knowing the artifact was
  not verified.
- **`setup <topic> --non-interactive` now exits non-zero when it configures
  nothing.** It previously printed "nothing saved" and returned 0, and saved the
  config anyway. An installer or CI job that ignores exit codes will start seeing
  failures where it previously saw silent success — including a provider section
  that ends with no credential the agent could send with.
- **`save()` no longer bakes environment values into `config.toml`.** A setting
  that arrived from the environment for one run — `RANTAICLAW_ALLOW_PUBLIC_BIND`,
  `RANTAICLAW_API_KEY` — is no longer made permanent by the first console, TUI or
  setup write. Configs already carrying such a value keep it; this stops new ones
  being created.
- **The gateway's API rate limiter is keyed after authentication.** A caller
  presenting an unrecognised bearer now shares the bucket for its network
  identity instead of getting a fresh one per invented token. With
  `trust_forwarded_headers` enabled, the client address is taken from the
  right-most `X-Forwarded-For` hop (the one your proxy appended) rather than the
  left-most (the one a client can write).
- **MCP server `env` values are encrypted on save.** They are decrypted by the
  same authority that governs every other stored credential, so `McpClient`
  still spawns with the plaintext it needs. Reading `config.toml` by hand or with
  another tool will show ciphertext where tokens used to be.

No exposure-boundary default is widened.

### Security

- MCP server credentials no longer sit on disk in the clear. Notion, Slack and
  GitHub tokens configured under `[mcp_servers.<name>].env` bypassed
  `decrypt_config_secrets`, the documented single authority on which fields are
  encrypted. The config API redacts them on the wire, which is what made the gap
  easy to miss — the exposure was the file itself. Every value is treated as a
  secret rather than guessed from the variable name, because a name-shaped
  heuristic misses `DATABASE_URL` and `PGPASSWORD`. Carries config schema v28.

- Credentials stop leaving the process unredacted on two paths. Auto-save: four
  call sites screen a message before storing it as memory, and only the channel
  dispatcher did — the agent loop's two sites and `Agent::turn` did not. Memory
  is the one store read back into a later prompt without anyone looking at it
  again, so a credential typed into the TUI landed verbatim in `brain.db`, was
  returned by `memory_recall`, was served by `GET /api/v1/memory`, and travelled
  back to the provider on every later recall. All four now go through one
  `memory::autosave_screened`. Cron announcements were the second path.

- The gateway's API rate limiter is keyed on an authenticated principal. The
  middleware runs before authentication, so the bucket came from whatever bearer
  the request presented: a caller with no valid token got a fresh bucket for
  every token they invented, and the key map could be made to churn. When
  `require_pairing` is false that limiter is the only guard in front of
  `agent/chat`, which spends money per request. A token becomes a principal only
  after it checks out against the same paired-token set the auth layer uses.

- Client addresses are read from the right proxy hop. With
  `trust_forwarded_headers` enabled, `X-Forwarded-For` was read left-most — the
  hop a client controls — so a spoofed header chose the rate-limit bucket. The
  right-most hop, the one the trusted proxy appended, is now used.

- Release signature verification no longer fails open. The project signs
  releases with keyless cosign and advertises them as cosign-verified, but two
  outcomes skipped verification and continued on a SHA-256 check against a
  checksum file fetched from the same origin as the archive — which whoever can
  serve the archive can also serve. Both paths now refuse unless the operator
  passes `--allow-unverified`. `enforce_cosign` is the single decision point, so
  a new outcome cannot quietly become a third way to skip. There is no
  pre-cosign release to tolerate; the cutover version was read off the releases
  rather than assumed.

### Fixed

- Sessions no longer die after a few tool-heavy turns. `AssistantToolCalls` and
  the `ToolResults` answering it are two separate history entries, but
  `trim_history` cut by message count. A cut landing between them left a tool
  result whose originating call was gone — a shape both OpenAI and Anthropic
  reject with a 400, so every later turn in the session failed until the user
  cleared it. `max_history_messages` defaults to 50 and each tool iteration
  appends two entries, so the boundary arrives in a handful of turns. A cut
  index is now moved forward — never back — until it is not a `ToolResults`,
  which keeps the caller's length cap intact.

- Tool calls are no longer extracted from unstructured prose for non-GLM models.
  The rule is stated directly above the parser, because content a model echoes
  from an email, a file or a web page could mimic a call. Three parts of the GLM
  fallback broke it. A line that was only a URL became a `shell` `curl`, so a
  model reporting what it had just read issued an outbound request from the
  operator's machine — under Full autonomy, or with `curl` allowlisted, with no
  prompt. `browser_open`, `browser` and `web_search` were aliased to `shell`
  despite being real registered tools.

- `Config::save()` writes the operator's config, not the environment's.
  `load_or_init` folds environment overrides onto the in-memory `Config` and
  `save()` serialised that same struct, so the first console, TUI or setup write
  baked whatever the environment held into `config.toml` permanently. A container
  started with `RANTAICLAW_ALLOW_PUBLIC_BIND=true` had a one-run exposure setting
  outlive its cause, and `RANTAICLAW_API_KEY` became a stored credential.

- `setup <topic> --non-interactive` fails loudly instead of exiting zero after
  doing nothing. A provisioner that errored, aborted or timed out printed a
  message and still returned `Ok`, and the caller saved the config regardless —
  while the abort message said "nothing saved". All three arms now return an
  error, which also makes "nothing saved" true rather than merely printed. It
  also answered every choice with option 0, which for MCP's multi-select picked
  a server the operator never asked for.

- A headless provider section no longer reports success for an install that
  cannot send. It treated a selection with no key as complete, which is
  reasonable interactively — the operator is sitting there and may export the
  key later — but headless it saved the config and exited zero for an install
  that cannot send a single message, with no way for an installer to tell.

- The gateway reads the config it is running. The config API and the
  hot-reloader both called `Config::load_or_init()`, which re-resolves the config
  path from the environment and the `active_workspace.toml` marker on every call.
  A marker or env var that changed after boot made a console write
  read-modify-save a *different* file and swap it into the running state, and
  made the reloader answer a change to the watched file by loading some other
  one. Both now load the path the gateway booted with.

- Synchronous gateway chat no longer prompts a TTY. A request could block on an
  approval prompt written to a terminal no operator was watching.

- The cron tools' object parameters have real schemas. An agent reported
  `cron_add` refusing its schedule because `every_ms` arrived as `"600000"`
  rather than `600000`; the underlying reason was that there was no schema for
  the field. `schedule` was a bare object whose shape lived only in a prose
  description, so a provider doing constrained or structured decoding had nothing
  to constrain against — the model was guessing in the absence of a type, not
  ignoring one. `schedule`, `delivery` and `cron_update.patch` now carry schemas
  derived from the types they deserialise into, in one module so `cron_add` and
  `cron_update` cannot advertise different shapes for the same field. A
  stringified integer is also accepted.

- The generative-UI render instruction is no longer stored as the user's words.
  The console appended it to the message body and the gateway persists
  `body.message` verbatim, so it became part of the user's turn, was replayed on
  every later turn — including after switching back to markdown — and appeared in
  exported transcripts as text they never wrote. Render mode is now a structured
  `render_mode` request field the gateway applies to the outgoing prompt and
  never persists. An absent or unrecognised value means markdown, so an older
  console keeps working.

### Changed

- One honest answer to "can this provider actually send?", shared by every
  surface that asks. `has_usable_credential` knew only about plain API keys, so
  `doctor` did not use it — it asked `resolve_key_for_provider`, which only looks
  at config, and told operators authenticated by environment or OAuth that the
  agent could not send while it sent fine. It now answers per auth mode, each
  branch calling the code that consumes the credential: AWS environment
  variables for Bedrock, auth profiles for Codex, the cached GitHub token for
  Copilot, the OAuth env vars and cache file for Qwen, the Gemini CLI, and
  providers that need no credential at all. `doctor`, the config API and headless
  setup all ask it, and the per-caller carve-outs are gone. `doctor` reports "no
  credential for X — tried config, its environment variables, and the provider's
  own auth" instead of "no API key", and no longer probes a provider
  unauthenticated when its credential is not a bearer it could send.

- Both the config API and headless setup resolve per-provider keys. They read
  the top-level `api_key` only, so a key stored under `provider_api_keys` — what
  the web console writes — read as absent.

### Documentation

- The release runbook no longer says a green `schema_drift` means a release
  rolls back cleanly. It means neither: the gate compares the working tree
  against committed snapshots, so it measures drift since the last PR that moved
  the schema, not since the last release — and the PR that bumps the schema
  commits the matching snapshot with it. 0.28.0-alpha is the worked example: all
  three release gates were green on the bump commit, and the release still
  carried config schema v26 → v27. The runbook now names the release-to-release
  check instead.

## [0.28.0-alpha] — 2026-09-04

Wave 0 of the production-readiness audit: the eight verified blockers, none of
which had reached a user before this release. Two are credential/authentication
fixes (a Telegram bot token reaching logs, a forgeable `Authentication-Results`
header granting owner authority over email), one is data loss (`ui install --dir`
deleting any directory that held a `.git`), and the rest cover the MCP transport,
the gateway's MCP lifetime, the TUI's crash-and-wreck-the-terminal path, and the
console's framework currency. **Config schema v26 → v27**: the release adds
`[channels_config.email] trusted_authserv_id` with a no-op migrate arm, so it
does **not** roll back cleanly to 0.27.1-alpha (a v27 config will not load on a
pre-v27 binary). claw-ui pin bumped to **v0.3.25**.

Two behaviour changes need an operator's attention, both narrowing:

- **Email owner recognition is off until `trusted_authserv_id` is set.** Mail
  from an `approval_owners` address is dropped rather than granted owner
  authority, and the channel says so at startup. Ordinary mail is unaffected.
- **A configured tunnel no longer authorises a public bind.** A config that binds
  `0.0.0.0` and relied on `[tunnel] provider` to make that acceptable now refuses
  to start; bind `127.0.0.1` (the tunnel reaches it there) or set
  `[gateway] allow_public_bind = true` explicitly.

No exposure-boundary default is widened.

### Fixed

- The gateway stops respawning every MCP server on every chat request. It
  builds an `Agent` per request, and agent construction discovered MCP tools —
  spawning each configured server, running the handshake and `tools/list`
  sequentially with a 30-second per-server timeout, then SIGKILLing the lot
  when the request's agent dropped. Every console turn paid that, threw the
  result away, and reset any server-side state; one hung server stalled every
  turn. MCP servers are now connected once and shared, with the pool owned by
  the gateway and rebuilt when a hot-reloaded config changes `mcp_servers`. A
  turn holds its pool for its whole lifetime, so a reload never pulls a client
  out from under an in-flight tool call. The TUI and CLI keep the existing
  one-agent-owns-its-servers shape.

- MCP servers survive being long-lived. Two transport defects only mattered
  once a server outlived a single request: its stderr was piped and never
  read, so a server that logged past the pipe buffer (~64 KiB — `npx` install
  progress is enough) blocked on its own `write` and stopped answering while
  looking healthy; and each caller read stdout itself until it saw its own id,
  binning every other reply, so a second concurrent call to one server waited
  out the full 30-second timeout. A background task now owns stdout and routes
  each reply to the caller waiting on its id, and a second task drains stderr
  (logged at DEBUG, length-capped). A server that exits mid-request now fails
  its caller on EOF instead of at the timeout.

- The TUI no longer panics on multibyte tool output. Two sites cropped text by
  byte index — the tool-status line in the transcript and the argument values
  in the calls overlay — so an `ls` over a filename with an accented or CJK
  character killed the render loop. Both now use the char-safe crop the repo
  already had for the same class of bug. The calls overlay was also counting
  bytes under a `chars` label.
- A panic in the TUI now restores the terminal before printing. There was no
  `panic::set_hook`, and the restore ran only when the loop returned `Err`, so
  a panic left raw mode, the alternate screen and mouse capture switched on —
  the message was invisible and the shell unusable until the user blindly
  typed `reset`.
- `ui install --dir <path>` no longer deletes a directory just because it
  holds a `.git`. "Managed" meant `server.js` **or** any `.git` directory, and
  a managed target both skipped the `--force` guard and was recursively
  removed before extraction — so pointing `--dir` at a dotfiles checkout or
  any clone destroyed it, with no prompt and no backup. A directory now counts
  as this installer's only when it holds `server.js`, the `.version` marker, or
  a `.git` whose remote is claw-ui's own (the pre-tarball installer used
  `git clone`, and that upgrade path still works). The `remove_dir_all` call
  re-checks ownership itself rather than trusting a guard 60 lines away.
- `CI Required Gate` — the one check branch protection is meant to require —
  now reads every job it runs. `channel-lark` was missing from its `needs:` and
  `docs-quality` was only checked on pushes, so both went red on a PR without
  blocking the merge; and a `skipped` result counted as a pass, so the
  `ci:full`-gated stages enforced nothing. The decision table moved to
  `scripts/ci/required_gate.sh` with a self-test the job runs first, every Rust
  stage now runs on every Rust PR, and the checks worth requiring
  (`workflow-sanity`, `sec-audit`) no longer carry `paths:` filters that would
  leave a required check permanently pending. (#698, #699, #700)

### Security

- The email owner gate no longer trusts a forged `Authentication-Results`
  header. That header is written by the receiving infrastructure, but anything
  a sender puts in a message arrives as a header too — and the gate read the
  first one it found without checking who wrote it. Combined with a spoofed
  `From:` matching an owner address, a sender obtained owner authority, which
  on this product is the full tool set, shell included. Two weaknesses
  compounded it: `dmarc=pass` was accepted regardless of which domain it named,
  and the domain comparison was a substring test, so
  `example.com.attacker.test` satisfied a check for `example.com`.

  **New config key** `[channels_config.email] trusted_authserv_id` names the
  authserv-id your own mail server writes (the first token of the header).
  Verdicts from any other verifier are ignored. **Schema version 26 → 27.**

  **Operator impact**: until this key is set, email owner recognition is off —
  mail from an `approval_owners` address is dropped rather than granted owner
  authority, and the channel says so at startup. Ordinary (non-owner) mail is
  unaffected.

- `ui install`/`ui update` now pin claw-ui v0.3.25, which bumps Next.js
  16.0.10 → 16.3.4. The console's login gate, CSRF rejection, expected-host
  allowlist and server-side gateway-token attachment all live in the
  proxy/middleware layer, and the pinned version sat inside the affected range
  of the published Middleware/Proxy bypass advisories. claw-ui CI also gained a
  runtime dependency audit so the version cannot silently rot back out of
  currency. (claw-ui #108)

- The gateway no longer accepts a configured tunnel as authorisation for a
  public bind. Every tunnel provider proxies `localhost:<port>`, so a tunnel
  never made a public bind necessary — but the guard let one through, and a
  tunnel that failed to start (bad token, missing binary) printed a warning
  and served the control plane on `0.0.0.0` with the operator having opted
  into nothing. Binding a public interface now requires
  `[gateway] allow_public_bind = true` and nothing else.

  **Breaking for one shape of deployment**: a config that binds `0.0.0.0` and
  relies on `[tunnel] provider` to make that acceptable will now refuse to
  start. Fix by binding `127.0.0.1` (the tunnel reaches it there) or by
  setting `allow_public_bind = true` explicitly.

## [0.27.1-alpha] — 2026-09-03

Console delivery release: rolls the claw-ui UI/UX wave out to `ui install`.

### Changed

- `ui install`/`ui update` now pin claw-ui v0.3.24: the console UI/UX wave
  (claw-ui #78–#107) — every panel on the verdict-band design system, chat
  turn-state honesty (failed tools surface in the activity header), one
  label language across forms, and small affordance/contrast fixes. (#688)

### Fixed

- CHANGELOG: the 0.26.0-alpha section header lost in a merge is restored. (#687)

## [0.27.0-alpha] — 2026-08-30

No baked-in default model. A fresh install no longer ships a hardcoded
`default_model`, so the TUI/console show the model **blank** until the operator
runs setup, and the agent **refuses to guess** a model rather than silently
running against one that then 401s or does not exist. **Config schema v25 → v26**
carries a no-op migrate arm (existing configs keep their explicit model; only
fresh defaults change), so it does not roll back cleanly to a pre-v26 binary.
claw-ui pin bumped to **v0.3.23**.

### Changed

- **`Config::default().default_model` is now empty.** Model resolution was
  scattered across the agent build, both agent-loop request paths, and the
  gateway/channels with three different hardcoded literals; all now fail fast
  with `no model is configured. Run \`rantaiclaw setup provider\` …` (a typed
  `agent::NoModelConfigured`). Existing on-disk configs (which carry an explicit
  `default_model`) are unaffected; `--model` / `RANTAICLAW_MODEL` overrides still
  resolve. `default_provider` is unchanged (still `openrouter`). (#683, #684)
- **`rantaiclaw status`** shows `(not set — run setup)`, and the console chat
  footer shows **"no model set"** instead of the word "default", when no model
  is configured. (#683, claw-ui #75 / v0.3.23)

### Fixed

- **`POST /api/v1/agent/chat` returns 400, not 500,** when no model is
  configured — the caller's to fix, with the actionable hint in the response
  body. (#685)

## [0.26.0-alpha] — 2026-08-28

Configuration and lifecycle hardening — the consolidated deep-scan of config
loading, the config API, setup/doctor, the daemon and service lifecycle, and the
console's configuration surfaces. **Config schema v23 → v25**: the release
carries migrations (`migrate_v24`/`migrate_v25`) that drop dead keys and align
serde defaults with the code, so it does **not** roll back cleanly to 0.25.0 (a
v25 config will not load on a pre-v25 binary). claw-ui pin bumped to **v0.3.22**.
No exposure-boundary default is widened.

### Security

- **`err_500` no longer leaks internal detail to the browser** — a failed config
  write returned the absolute `config.toml` path and the gateway `host:port`
  verbatim; the cause is now logged server-side and the response carries a
  stable, non-specific message. (#672)
- **Config-API secret redaction** — `api_url` credentials, proxy userinfo, and
  MCP `args`/`env` are redacted in the config response; a recursive JSON backstop
  covers every channel credential the typed redactor missed. (#642)
- **Doctor no longer leaks provider credentials** in its probe output. (#643)
- **MCP server API hardening** — loader env vars (`LD_PRELOAD`, …) can't be
  injected through a config write. (#644)
- **Config-API writes are validated before persisting**, so a console write can't
  brick the next startup. (#645)
- **`require_pairing` hot-reload**, **secret file-mode hardening**, and an
  **openclaw-migration TOML-safety** fix. (#646, #648, #652)
- **Config-change audit trail.** (#647)

### Added

- **Warn on unknown/mistyped top-level config keys** at load, with a
  nearest-match suggestion — a `[gatway]` typo no longer silently no-ops (K2). (#670)
- **Two advisory CI gates**: every CLI command must appear in the command
  reference, and every `*Config` field must have a runtime reader (generalized
  from the 15 channel structs to all 67). (#671)
- **A gate that checks every documented config default against
  `Config::default()`** — caught `default_model` drift on landing. (#681)

### Changed

- **The daemon exits non-zero on a fatal startup failure** (a refused public
  bind, an unparseable address, a persistent port conflict) instead of retrying
  forever behind a false "🧠 daemon started" banner; the banner is gated on the
  gateway's first successful bind, and channels now drain cleanly on shutdown
  instead of a bare `abort()`. (#673)
- **`doctor models` probes provider catalogs concurrently** — wall-clock drops
  from the sum of provider latencies to the max. (#680)
- **Setup and doctor honesty**: sections and checks report what they actually
  did; config env-override handling, default alignment, and migration robustness
  were tightened (schema v24/v25). (#660, #661, #662, #663, #664)
- **Dead config keys and the legacy-doctor path removed.** (#667, #674)
- **Docs corrections**: config paths resolve to the active profile dir, feature
  gating (`kb` is default, `hardware` is not), timeout defaults, and OOM build
  advice. (#670)

### Fixed

- **Config persistence** — safe persistence, atomic writes with a retained
  backup, and runtime-reload decrypt drift. (#650, #651, #653)
- **Lifecycle** — service-unit generation, gateway bind/shutdown, the daemon
  supervisor lifecycle and profile handoff, and auth lock + OAuth loopback. (#654,
  #655, #656, #657, #659)
- **Setup preserves unprompted config** instead of clobbering it. (#649)
- **Console (claw-ui v0.3.22)** — config-panel load/error states and stale
  snapshots, provider-secret clear/save resilience, and consistent typed API
  error handling. (claw-ui #72, #73, #74)

## [0.25.0-alpha] — 2026-08-26

Console chat surface hardening and features, consolidating a deep-scan of the web
console's Chat, Status, and Persona surfaces across the gateway and claw-ui.
**No config schema change** (still v23): the release adds no migration and rolls
back cleanly. claw-ui pin bumped to **v0.3.21**. The only exposure-boundary touch
is an advisory startup warning for an exposed-but-unauthenticated bind; nothing
widens a default.

### Security

- **Web-console tool approvals are scoped to the SSE turn that raised them.**
  Approvals were process-global and keyed by shell command basename, so one
  browser could see and resolve another turn's command, and two turns waiting on
  the same basename stalled until the auto-deny. Each turn now runs under a
  per-turn scope; requests carry a UUID (resolution is UUID-only, never
  basename), and a new `approval_resolved` SSE event tells the browser when a
  request is answered or expires so the modal can't be left with dead buttons.
  Per-session "Always" grants are keyed safely, revoked wherever autonomy is
  tightened, and cleared on session delete. (#640)
- **API rate limiting keys on the authenticated principal behind a proxy** — a
  bearer-token prefix rather than the peer IP, so every browser behind the BFF no
  longer shares one bucket. (#638)
- **Advisory warning when the gateway is reachable beyond localhost with no
  console login configured.** Print-only; it does not change the default bind. (#639)

### Added

- **Branch a conversation.** `POST /api/v1/sessions/{id}/fork` creates a child
  session (carrying `parent_session_id` and an origin system message) and leaves
  the parent open; surfaced as a Fork action on each console session row. (#639, claw-ui #71)
- **Transcript export** from the console (Markdown/JSON), formatted client-side
  from the stored transcript. (claw-ui #71)
- **Session usage tile** on the Status panel (sessions, messages, average, latest)
  from the existing insights endpoint. (claw-ui #71)
- **Persona editor** in the console: settable name, role, tone, avoid, and
  timezone, with presets served from `GET /api/v1/personality/presets`; edits sync
  the console header live. (#626, claw-ui #69)
- **Web-console pillar doc** and the gateway/console API-contract ADR. (#639)

### Fixed

- **Sessions & chat handlers hardened**: full-text search no longer 500s on a
  quote in the query, error responses no longer leak profile filesystem paths,
  temperature is clamped, session paging has a stable tiebreak, a deleted session
  is not resurrected mid-turn, a cancelled turn is not persisted, and the
  previously-dead `gateway.request_timeout_secs` is now wired to the timeout
  layer. Insights totals are aggregated in SQL (correct past 10k sessions). (#623)
- **Chat turn contract**: retrieved reference material is threaded as a structured
  field (kept out of the persisted transcript and replayed history), replay is
  capped, and a zero-token usage event is no longer emitted as real data. (#625)
- **Persona end-to-end**: preset resolution, validation, live channel reach, and
  removal of the dead SYSTEM.md write; the TUI persona command writes through to
  config. (#626)
- **Doctor and health honesty**: `/health` and `/readyz` are slimmed (no pid or
  last-error leak), doctor checks run without blocking the async runtime and
  report which checks were skipped. (#624)

### Changed

- Startup backfills session titles on a gateway-only deployment (previously only
  the TUI did). (#639)

[0.25.0-alpha]: https://github.com/RantAI-dev/RantAIClaw/releases/tag/v0.25.0-alpha

## [0.24.0-alpha] — 2026-08-21

Tools & Autonomy security hardening, consolidating a dedicated deep-scan of the
policy engine, the approval flow, the privileged tools, and the OS sandbox layer.
**No config schema change** (still v23): the release adds no migration and rolls
back cleanly. claw-ui pin unchanged at **v0.3.20**. Every change tightens or
honestly labels an existing surface; none widens an exposure boundary.

### Security

- **Command gate: quote-insertion no longer defeats the argument checks.** Shell
  arguments are de-quoted before the allowlist safety checks, so a value like
  `find . '-exec'` can no longer smuggle a dangerous flag past `is_args_safe` and
  reach `sh -c` as an executable token. Also floors git short-form abbreviations.
  (#607)
- **Rate limiter no longer self-disables on freshly-booted hosts.** The
  action-window computation underflowed when host uptime was under one hour,
  silently clearing the limit; the window is now preserved. (#604)
- **`forbidden_paths` has a non-removable floor.** System-critical paths
  (`/etc`, `/root`, `~/.ssh`, `~/.aws`, …) are always enforced even if config
  strips the list, and matching is case-folded. The config API no longer accepts
  a `forbidden_paths` override at all. (#610, #620)
- **`pty` and `ssh` no longer execute arbitrary commands ungated.** `pty start`
  and `ssh exec` now route through human approval (deny when no approver backend
  is present), and ssh file transfers are confined to allowed local paths. (#612)
- **Code-executing `git`/`cargo`/`npm` subcommands are classified Medium risk**
  so they prompt under the default policy instead of passing as low-risk. (#609)
- **`proxy_config` is owner-only and its credentials are redacted** in tool
  output. (#606)
- **Authority tools are gated under ReadOnly and refuse a wildcard owner.**
  `manage_permissions` and `issue_pairing_code` now hold a `SecurityPolicy`,
  refuse to grant to `*`, and are blocked at ReadOnly autonomy. (#608)
- **The shell approval flag can no longer self-clear the risk gate.** A
  model-set `approved` field is gone from the tool schema; an allowlisted but
  risk-gated command routes to a human, and a hard-blocked command is refused,
  not model-approvable. (#611)
- **The "Manual / Safest" preset forces every tool to prompt.** A `["*"]`
  wildcard in `always_ask` closes the fail-open where ~40 registered tools were
  auto-approved because the shared catalog only named nine (three of them
  phantom). `cron_remove` is now owner-only. (#613)
- **Session "Always" grants are revoked when autonomy is tightened,** so a grant
  made under a looser policy does not survive a lock-down. (#614)
- **Allow-command entries are validated to a single basename** (CLI and config
  API), rejecting multi-token or glob values that would silently never match, and
  warning on dangerous basenames. (#615)
- **Policy files are written atomically** (temp + rename) so a crash mid-write
  cannot truncate the autonomy/permissions state. (#619)

### Changed

- **An autonomy change now restarts channel listeners** and is part of the
  restart fingerprint, so a tightened policy reaches already-running channels.
  (#621)

### Fixed

- **CLI `status` and the `/autonomy` picker no longer misreport the preset.**
  `status` shows the enforced preset next to the level (so `Manual` and `Smart`,
  both `Supervised`, are distinguishable), and the TUI picker no longer claims
  success when a policy reload fails. (#616)

### Documentation

- **Sandbox/audit docs no longer claim a control that isn't wired.** `traits.rs`
  and module docs previously asserted a sandbox backend and audit logger were
  applied before every shell execution; the docs now state the real scope, and
  `is_path_allowed` / `read_command_allowlist` carry accurate scope comments.
  The `[security.sandbox]` layer, cost cap, and audit/resource limits remain
  configured-but-inert pending a wire-vs-delete decision. (#617, #620)

### Internal

- Policy test cleanup: the dead autonomy-cycle test now runs, the vacuous
  forbidden-path test is retargeted to a real assertion, and a dead fork-bomb
  string check is removed. (#618)

## [0.23.0-alpha] — 2026-08-20

Cron scheduler hardening and honesty pass, consolidating the cron deep-scan
effort. **Config schema v22 → v23** — a new `[cron] max_catchup_age_secs` field
is added on load. The migration is additive and preserves existing values, but a
config once opened by this release will not open in v0.22.x, so this is a
one-way upgrade. Bundles claw-ui **v0.3.20**.

### Added

- **`[cron] max_catchup_age_secs` (default `86400` = 1 day): a staleness gate on
  catch-up runs.** After downtime the scheduler no longer fires a job "late" — a
  due job whose `next_run` is older than the window is skipped instead of run: a
  recurring schedule re-anchors to its next future occurrence and stays enabled,
  a one-shot `at` job is disabled. `0` disables the gate. Firing that does happen
  is coalesced to a single run (missed occurrences are never replayed). (#600)

### Changed

- **A cron run blocked by the security policy is now recorded as `refused`, not
  `error`,** so an operator can tell a command that ran and failed apart from one
  the policy blocked before it ran. The TUI detail panel and the CLI `cron run`
  report render `refused` distinctly. (#599, #601)
- **Creating a shell cron job over HTTP whose command the fire-time gate would
  refuse now returns an advisory `warning`** ("created, but will not run on its
  schedule …") instead of silently succeeding; the job is still created
  unchanged, and the web console surfaces the warning as a toast. (#598, claw-ui
  #65)

### Fixed

- **Cron weekday field now follows standard crontab numbering.** The `cron`
  crate numbers weekdays the Quartz way (Sunday=1..Saturday=7); a 5-field
  crontab expression was passed through without remapping, so every
  weekday-constrained schedule fired one day early (`0 9 * * 1-5` ran Sun–Thu,
  not Mon–Fri) and crontab-Sunday (`0`) was rejected outright. The weekday field
  of 5-field expressions is now translated to the crate's numbering
  (`0`/`7`=Sunday, `1`=Monday … `6`=Saturday), matching standard crontab and the
  documented examples. **Behavior change:** existing weekday cron jobs shift by
  one day (toward the crontab-correct day) on their next reschedule; no stored
  data is migrated. 6- and 7-field crate-native expressions are unaffected.

### Security

- **`arrayref` pinned to `=0.3.9` (last known-good).** The crate — pulled
  transitively via `blake3` and `wa-rs-libsignal` — was compromised on
  2026-08-20: every legitimate version (0.3.5–0.3.9) was yanked the same day and
  a trojaned `0.3.10` was published that depends on `proc-macro1`, a
  proc-macro2 typosquat that pulls an HTTP client (`ureq`) to exfiltrate at
  compile time. The exact pin (plus a `deny.toml` allow-list for the
  yanked-but-immutable, safe 0.3.9) prevents any resolution from reaching the
  malicious version. Do **not** `cargo update -p arrayref` until arrayref
  publishes a verified-clean release. (#602)

## [0.22.3-alpha] — 2026-08-19

One TUI setup fix and one dependency advisory bump. No config schema change —
this release carries no migration and rolls back freely to v0.22.2-alpha.

### Fixed

- **TUI: the setup model list shows the full catalog, not the curated list
  alone.** After picking a provider in `/setup provider`, the model step
  offered only the ~10 curated entries while the same binary's `/model`
  picker, the gateway, and channel routing all served the cache-backed
  catalog (400 openrouter models on a refreshed box). The setup step now
  reads the same catalog, capped at 120 like the CLI wizard, with curated
  descriptions merged; a fresh install with no cache still sees the curated
  list. Also removes a drifted private copy of the per-provider default
  model table whose openrouter default named a model that no longer exists.
  (#569)

### Security

- **Dependencies: `h2` 0.4.13 → 0.4.16** for RUSTSEC-2026-0258 (unbounded
  queueing of empty HTTP/2 DATA frames — denial-of-service class, low
  severity; transitive via hyper/reqwest). (#570)

## [0.22.2-alpha] — 2026-08-18

Three TUI/config bugfixes. No config schema change — this release carries no
migration and rolls back freely to v0.22.1-alpha.

### Fixed

- **TUI: `/model` switches the agent's model, not just the status-bar label.**
  Both the typed form and the picker reported "Model set to: X" while only the
  label changed — every following turn silently ran (and billed) on the old
  model, and neither the config on disk nor the next launch learned about the
  switch. A model switch now persists `default_provider`/`default_model` and
  hot-reloads the running agent through the same path the wizard uses; a wrong
  model fails the next turn with the provider's own error instead of a false
  success. Model ids containing `:` (ollama `llama3:8b`) survive the split.
  (#565)
- **TUI: the setup provider list matches the CLI wizard again.** The TUI kept
  a hand-copied provider table that had drifted 11 providers behind — Kimi
  Code, Qwen Code, OpenAI Codex, Astrai, GLM (CN), MiniMax (CN), Qwen
  intl/US, Z.AI (CN), Synthetic, and OpenCode Zen were fully supported by the
  provider factory but never offered in the TUI. Both surfaces now read one
  shared table. (#566)
- **Config: one decrypt pass shared by startup and the TUI reload.** Startup
  (`load_or_init`) and the TUI's config reload each kept a hand-written list
  of which at-rest-encrypted secrets to decrypt, and the lists drifted:
  reloads rebuilt the agent with encrypted `provider_api_keys` blobs (every
  provider call then answered 401 until restart), and a reloaded Telegram
  channel polled with an encrypted token. Both callers now share a single
  decrypt authority, closing the per-provider key, Telegram bot token, and
  skill literal key gaps at once. (#565, #567)

## [0.22.1-alpha] — 2026-08-18

A single-hardening patch. No config schema change — this release carries no
migration and rolls back freely to v0.22.0-alpha.

### Added

- **Memory: the `memory_recall` tool follows the active conversation on
  interactive surfaces.** With a conversation set (TUI session, console API),
  the explicit recall tool reads through the layered path — the
  conversation's own rows first, the shared unscoped tier as backfill, other
  conversations' rows filtered — matching the scope the injection path
  already uses. Surfaces that serve many conversations through one registry
  (channels, the gateway webhook) deliberately keep the global read: a
  shared scope would race across concurrent turns, and guests cannot invoke
  the tool unless an operator widens `guest_allowed_tools`. (#562)

## [0.22.0-alpha] — 2026-08-17

No config schema change — this release carries no migration and rolls back
freely to v0.21.0-alpha. Memory *behaviour* changes substantially (that is the
point of the release): recall is more selective and conversation echoes never
reach prompts.

### Fixed

- **Memory: auto-saved conversation turns are never injected into prompts.**
  Reproduced live twice: a TUI request for a story was answered with an old
  Telegram request's Python tutorial, and a bare "hello" recalled four stale
  turns and executed tools (`skills_list`, `glob_search`) nobody asked for.
  Every auto-save path stores under the `conversation` category; the context
  builder now excludes that category outright — rows stay stored, reachable
  via `memory_recall`, and pruned by retention. Covers legacy rows on every
  backend with no migration. (#555)
- **TUI: each session's memory reads and writes are scoped to the
  conversation.** The interactive agent ran unscoped: it recalled every
  channel's rows and its auto-saves landed in the shared tier where every
  surface could recall them. Each submit now carries `tui:<session_id>`
  (the same `ConversationKey` format channels use), applied per turn like
  the gateway. (#556)
- **Memory: relevance scores are absolute, so the floor can reject a weak
  set.** Scores used to be rescaled relative to the best hit — the top hit
  always scored 1.0 and something was injected on nearly every turn. Scores
  are now absolute in [0, 1]: cosine for the vector signal, query coverage
  for the keyword paths (BM25 still orders hits; its corpus-dependent
  magnitude — measured near 1e-6 on a small store — cannot be the score),
  match-tier fraction on postgres. A query with no relevant memory injects
  nothing. Keyword-only recall (`embedding_provider = "none"`) is exact-term
  matching; configure an embedding provider for semantic recall. (#558)
- **CI: the weekly Sec Audit cron can file its advisory issue** instead of
  failing with "Resource not accessible by integration" on a zero-vuln
  scan. (#557)

### Added

- **Agent: the interactive system prompt nudges the model to save durable
  facts** (preference, standing decision, project fact, correction) via
  `memory_store` with category `core` and a stable key, the moment the user
  states them — complementing the existing pre-compaction flush. Gated to
  interactive surfaces (channel prompts serve guests, whose words are never
  nudged into durable memory) and to registries that actually carry
  `memory_store`. (#559)

## [0.21.0-alpha] — 2026-08-16

No config schema change — this release carries no migration and rolls back
freely to v0.20.1-alpha.

### Added

- **TUI: drag-select chat text and copy it with Ctrl+C.** Native terminal
  selection died silently in v0.10.0-alpha when mouse capture was enabled for
  wheel scrolling (capture is all-or-nothing — the protocol has no
  "wheel-only" mode). Selection now lives in the app: drag highlights whole
  transcript lines, Ctrl+C with a highlight copies via OSC 52, Ctrl+C without
  one keeps its cancel/quit meaning, Esc clears the highlight first and
  cancels the turn second, a plain click deselects. The copied text is the
  message text itself — no `│` borders, no wrap-injected line breaks, code
  fences verbatim — which is better than the pre-v0.10 native copy ever was.
  Honest limits: OSC 52 delivery can't be confirmed from inside the app and
  GNOME Terminal/VTE don't implement it — the status notice says so, and
  Shift+drag native selection remains the universal fallback. Wheel
  scrolling is untouched.

### Changed

- Web console pin rolls to **claw-ui v0.3.19**; the `unexpected_host`
  console lockout is now documented in the troubleshooting guide.

## [0.20.1-alpha] — 2026-08-16

A single-fix patch. No config schema change — this release carries no
migration and rolls back freely to v0.20.0-alpha.

### Fixed

- **Setup no longer saves a provider it cannot start, and a broken provider
  config no longer locks you out.** Choosing a key-required provider (openai,
  anthropic, gemini without CLI auth) and leaving the API key empty used to
  save silently — and every later launch, including `rantaiclaw setup`, then
  died with `openai: OPENAI_API_KEY required` before any UI existed; the only
  escapes were hand-editing `config.toml` or exporting the env var. Two
  halves: setup now checks whether the chosen provider can actually construct
  keyless (the same check boot performs, so an exported `OPENAI_API_KEY` or
  gemini CLI auth still sails through) and offers re-enter/abort instead of
  saving a broken pair; and the TUI now boots without an agent when the
  provider fails to build — it reports what broke, opens provider setup, and
  the session heals in place once a working config is saved, no restart
  needed. Keyless-capable providers (ollama, openrouter, …) are untouched.

## [0.20.0-alpha] — 2026-08-16

The channels release: a full-subsystem deepscan (plans 115–149) plus
twenty-six follow-ups, covering all sixteen transports. Sixteen security
fixes, forty-one behaviour fixes, six additions, five changes. Every guard
mutation-tested; the TUI, the web console and the Telegram runtime driven
live before this cut.

Minor, not patch: the config schema moves **v18 → v22** and the gateway's
Telegram replies gain a field. **The schema migration is one-way** — once any
command of this release touches `config.toml`, older binaries refuse to start,
and the migrator writes no backup. Take your own copy of `config.toml` first
if you may want to roll back.

Console pin moves to claw-ui **v0.3.18** (Shift+Tab no longer changes autonomy
from a button, honest channel status, a reload banner that matches what the
gateway actually did).

### Operators: read before upgrading

- **Back up `config.toml` before first run.** v18 → v22 is one-way and
  unbacked. This is the single most likely thing to cost you time: a binary
  from v0.19.0-alpha or earlier will refuse a config this release has touched,
  and there is no downgrade path.
- **Six channel allowlists that defaulted to "allow anyone" no longer do.** If
  you configured Discord, Slack, Mattermost, Signal, IRC or QQ through setup
  and never typed an allowlist, that channel answered anyone who messaged it.
  It now denies by default — **re-run setup and enter your ids**, or the
  channel will stop responding to you too.
- **`[channels_config.webhook].port` was removed (schema v21).** Nothing read
  it; the migration drops it silently. No action needed unless you scripted
  against it.
- **Inbound images are budgeted at 20 per sender per 10 minutes.** A sender
  over budget gets a note instead of an image. Not configurable in this
  release, by design.
- **Telegram now reports the numeric user id as the sender, not `@username`.**
  If you keyed anything off the old value — an allowlist entry, a memory scope,
  an external script — it will not match. Numeric ids in `allowed_users` have
  always worked and are unaffected.
- **IRC resolves identity from the services account, not the nick.** On a
  network without account-tag capability, owner authority cannot be granted;
  the channel says so rather than trusting a nick anyone can take.
- **Replies now thread on Discord, Telegram and Mattermost.** Set
  `[channels_config] thread_replies = false` if you preferred flat replies.

### Security

- **A shell approval raised from a chat can now be answered with a bare `ok`
  there — and only there.** `ShellTool` is a `Tool`, and the trait carries no
  originating message, so its approvals registered with no chat attached.
  Unscoped requests are deliberately not resolvable by a bare `ok`/`y`, so the
  only way to answer one from a chat was to name the command (`allow brew`)
  while every other approval took a bare yes. The turn's chat now reaches the
  tool, so a shell approval names where it came from.

  This **widens** what a bare verb can resolve, deliberately. Three things bound
  it: a bare `ok` from a *different* chat is still refused, the owner gate is
  unchanged, and resolution still refuses when more than one pending request
  matches — so two parallel `curl` calls cannot be answered by a guess. Direct
  TUI and CLI runs have no chat and stay unscoped exactly as before.

- **Shift+Tab can no longer change the autonomy level from inside an approval
  prompt.** The approval handler ignores modified keys and Shift+Tab carries
  Shift, so the binding fired while a gate was on screen — and one of its rungs
  is "no prompts". It is now inert while an approval is pending or a turn is in
  flight, the cycle skips "off" entirely (use `/autonomy off`), an accidental
  press no longer force-rewrites hand-edited policy files, and a failed reload
  leaves the previous level in place instead of announcing one that is not in
  force.

- **Approving a tool call no longer widens the allowlist for a call it did not
  resolve.** The grant ran before resolution, and resolution matched by command
  basename — which fails when two calls share one. Since the agent runs tool
  calls in parallel, two pending `curl` calls were ordinary: pressing `A`
  permanently allowlisted `curl`, resolved neither call, and hung the turn
  behind a message claiming the request was no longer pending. It resolves by
  request id now, and grants only after that succeeds.

- **`/pair` no longer writes the pairing code into `sessions.db`.** The store is
  full-text indexed and long outlives the code's window. The code is shown on
  screen and recorded redacted. The channel name is validated (a typo used to
  mint a code under a surface nothing reads), owner-granting is now opt-in
  (`--owner`), and codes are single-use. **Treat any code previously minted
  through `/pair` as recorded and supersede it.**

- **`autonomous_tools` is visible.** The flag that skips the approval gate
  entirely appeared on no TUI or CLI surface, so `permissions show` could read
  "Owners (none)" while every channel message ran tools unprompted. It now heads
  `permissions show`, and `/channels` carries an approval-boundary row.

- **The public channel webhooks verify the bytes they parse.** Linq and
  Nextcloud Talk authenticated a `from_utf8_lossy` copy of the request while
  acting on the raw body — every invalid sequence collapses to `U+FFFD`, so the
  string that was verified was a many-to-one projection of the body that was
  processed. The WhatsApp handler already did this correctly.

- **WhatsApp, Linq and Nextcloud Talk webhooks are rate-limited and
  deduplicated.** Neither existed on any of the three, while `/webhook` in the
  same file has had both since it was written. A redelivery — which the
  platforms perform when an ACK is slow, no attacker required — ran the full
  LLM turn again, and a captured signed POST was replayable indefinitely.
  Nextcloud Talk now also records the nonce it was already given, and each
  handler acknowledges before running the turn so a slow turn no longer causes
  the retry in the first place.

- **WhatsApp Web stopped logging message bodies — including pairing codes.**
  Every inbound body was logged at INFO, and the `/claim` codes that promote
  their holder to owner were logged *before* the pairing handler ran. The
  surviving line is DEBUG and carries a character count. **Expire any
  outstanding pairing codes** (`rantaiclaw channels pair whatsapp` mints fresh
  ones) rather than trusting log cleanup — codes already emitted are burned.

- **The WhatsApp Web pair code and QR are no longer written to a non-TTY.** A
  managed daemon's stderr is captured by the journal, so linking credentials
  were landing in a log nobody chose to hold. They render only for an
  interactive terminal now.

- **The WhatsApp Web allowlist now applies to replies.** It ran only for
  non-JID recipients, and the reply target is always a JID — so every
  agent-driven send bypassed it entirely and the allowlist provided zero
  outbound containment. Groups and broadcasts stay exempt, deliberately and
  documented. A blocked send is now an error instead of a silent success the
  agent recorded as delivered.

- **An unmapped WhatsApp LID no longer passes on a non-empty allowlist.** The
  check read `has "*" || !is_empty()`, so configuring *any* entry admitted every
  unmapped-LID sender. It now needs an explicit `*` or an explicit `lid:<id>`
  entry, and such a sender is reported as `lid:<id>` so it can never be mistaken
  for a phone number in logs or in `approval_owners`.

- **The WhatsApp Web session database is 0600 (parent 0700).** It holds the
  account's long-term Signal keys and was created at the process umask, while
  every other credential store in this repo is 0600. **If the file was
  previously world-readable, re-link the device.**

- **WhatsApp Web pairing refuses to run over an unreadable session.** A corrupt
  session DB looked identical to "no session", so the wizard paired a fresh
  device over existing key material.

- **Telegram reports the numeric user id as the sender, not the `@username`.**
  A Telegram handle can be released and re-registered, and pairing writes
  whichever form the channel reports into `approval_owners` — so whoever took a
  released handle inherited owner authority. The username is kept as an alias,
  so an owner already recorded by handle is still recognised, but the primary
  form is now the one that cannot be transferred.

  **This changes the conversation-scope key, so existing Telegram threads start
  a fresh history.** Nothing is deleted; the old history is keyed under the
  username and simply no longer matched.

  `rantaiclaw permissions show` now flags any non-numeric owner entry while
  Telegram is configured, so you can see which of your entries are transferable
  and re-add them by id.

- **IRC resolves identity from the services account, not the nick.** A nick is
  a first-come lease: anyone who connects while the owner is offline — or
  forces them off with a ghost or a netsplit — takes it, and was resolved as
  that owner with the full toolset and authority to approve shell commands. The
  client now negotiates `account-tag`/`extended-join` (via a proper `CAP LS`
  intersection, so a server missing one capability no longer loses the others),
  uses the account as the sender, and **refuses a message from a nick listed in
  `approval_owners` that carries no account tag**. On a network without
  services that means owner authority over IRC is unavailable — deliberately.
  `approval_owners` for IRC now holds services account names. A literal `*`
  there still means "the operator turned the owner gate off".

- **IRC refuses to send a password over an unverified TLS link.** SASL PLAIN is
  reversible base64 and NickServ IDENTIFY is plaintext, so `verify_tls = false`
  plus any configured password handed the credential to whoever answered the
  connection. That combination now fails at startup unless the new
  `[channels.irc] allow_insecure_tls_with_password` is set, and disabling
  verification always logs a warning naming the server. **Rotate any IRC
  credential already used over such a link.**

  **Config schema v19 → v20.** Additive; the refusal is the default, and the
  migration deliberately does not grant the opt-in on an operator's behalf.

### Fixed

- **A WhatsApp Web message the agent was too busy to take now says so.** When
  the dispatch queue is saturated the inbound message is dropped rather than
  parking the wa-rs protocol loop — the right trade, but it was silent to the
  sender: no reply, no reason, and nothing to distinguish a busy agent from a
  broken bot. The chat is now told, at most once per minute per chat so a burst
  produces one apology rather than one per message. The notice goes out through
  WhatsApp directly, not the agent queue, and is not sent when the runtime is
  shutting down — there is nothing to try again with.

- **`NO_PROXY` is published before the proxies it exempts from.** The four
  proxy variables were written to the process environment in declaration
  order, so for the length of that loop a subprocess could read a proxy with
  no exemption list beside it. The ordering is data now — one list, `NO_PROXY`
  first.

- **WhatsApp Web traffic now honours `[proxy]`.** Its HTTP transport
  (`wa-rs-ureq-http`) built a client with no proxy configuration at all, so an
  operator who routed the agent through a proxy had this one channel quietly
  going direct — including its media downloads. It is replaced by a
  reqwest-backed transport that takes its proxies from the same configuration
  every other channel uses. `ureq` and `ureq-proto` leave the dependency graph
  as a side effect, not as the point.

- **A memory recalled from a private chat no longer surfaces in a group.** The
  layered-memory scope was built from the *sender* while conversation history
  was keyed on the *chat*, so one person's DM, every group the bot shared with
  them, and every forum topic collapsed into a single memory scope — a detail
  stored in private could be recalled into a public room by the same person's
  next message there. Memory now uses the same key as history, by calling the
  same function, so the two cannot drift apart again. Plan 118 fixed this for
  history and recorded that memory still had it.

  **Effect on existing installs**: memory stored under the old sender-keyed
  scope is no longer recalled under the new chat-keyed one. Nothing is deleted,
  and shared/global memory still backfills as before.

- **The daemon's health surface stops reporting a dead channel as healthy.**
  The supervisor's 30-second heartbeat marked every running channel OK
  unconditionally — it never asked the channel anything. `health_check()` was
  implemented with a real network probe by sixteen channels and had exactly one
  caller: the one-shot `doctor channels` command. So an expired bot token, a
  revoked webhook or a workspace the bot had been removed from left the
  listener task alive and the status green, while the channel answered nothing.
  The heartbeat now runs the probe. Two bounds keep that safe: a 10-second
  timeout, so a platform that accepts the connection and never answers cannot
  freeze the status, and **three consecutive failures** before the channel is
  reported unhealthy, so one dropped packet does not flap it. The probe runs in
  its own task, so a slow platform cannot stall message delivery.

- **An image sent to a model that cannot see images no longer breaks the
  conversation.** The vision gate counted image markers across the **whole**
  history, so once a stored turn carried a picture every later message failed
  with `provider_capability_error` too — the chat stayed dead until someone
  cleared its history out of band. Historic images are now replaced with an
  explicit `[image omitted: this model cannot receive images]` note before the
  gate runs; only the turn just sent can still be refused, and its message now
  says the conversation is not stuck.

- **Telegram photos obey the operator's `[multimodal]` limits.** That path
  carried its own 25 MiB constant, checked only `Content-Length` (advisory),
  never sniffed the bytes, and the caller dropped every failure with
  `if let Ok(..)` — a photo that could not be fetched vanished with no reason
  given. It now goes through the shared media policy like Discord, WhatsApp
  Cloud and Linq, and a rejection reaches the user as a note.

- **Configuring a channel in the TUI now starts it.** `/setup channels` wrote
  the config, printed "✓ configured", and left the live runtime untouched for
  the rest of the session — the change detector compared against a config that
  had already been swapped in, so it never saw a change. It now compares before
  the swap, by content rather than by count (rotating a leaked token is
  count-neutral and used to leave the listener polling with the old
  credential), and restarts as soon as the save completes instead of waiting
  for you to press Esc.

- **QQ appears in `/channels`.** It was missing from both of the TUI's private
  channel lists, so configuring it left the count at zero and it showed up in
  neither the configured nor the not-configured section. Both lists are gone;
  the TUI reads the same 16-entry catalog the rest of the runtime does, which
  also fixes Matrix and Lark being offered by setup but never displayed.

- **`/channels` stops claiming a dead runtime is polling.** The status panel
  read the runtime state three times while building one panel (so its rows could
  contradict each other), two teardown paths left the state at "starting" —
  which renders as "running" — and a panic in the channels task left it there
  forever. Per-channel rows are also labelled "runtime …" now, because the state
  they report is process-wide and never was per-channel.

- **Image links no longer vanish from outbound messages.** The renderer's AST
  builder matched neither the image tag nor its close, so the URL was discarded
  on all eighteen channels: an image written in markdown arrived as the bare
  word `chart`, and an alt-less image produced an empty paragraph. Each target
  now spells it its own way — a link on Telegram and Matrix (neither renders an
  inline image from markdown), `![alt](url)` on markdown targets, `alt (url)` on
  the flat ones.

- **A turn with nothing to say no longer records a delivery failure.** The
  splitter guarantees at least one chunk and returns an empty string when there
  is nothing to emit; the send paths posted it, Discord answered "cannot send an
  empty message", and the dispatch loop logged a failed delivery. Reachable from
  whitespace-only content, an image-only paragraph, and a reply that was
  entirely a tool-call block.

- **WhatsApp Web survives a restart.** Every listener restart leaked a live
  client, a sync worker and a device-saver onto the same SQLite session file —
  N restarts, N concurrent writers on one Signal store. The listener now aborts
  and awaits any previous handle first, drops the stray `ctrl_c` arm that
  reported a clean exit independently of the shutdown token, classifies terminal
  events instead of swallowing them in `_ => {}`, and clears the client so
  `health_check` can report false on a dead session.

- **WhatsApp Web pairing terminates.** The declared `timeout` was never read, so
  `PairEvent::Timeout` had exactly one occurrence in the repo — the arm that
  handles it.

- **WhatsApp Web snapshots are readable.** `snapshot_db` copied a WAL database
  without its sidecar, which is what produced the malformed key blobs the
  connect path then panicked on. It uses `VACUUM INTO` now, and a malformed blob
  is an error rather than a panic inside the SQLite row callback.

- **The WhatsApp Web mutation-MAC cache round trips.** `value_mac` was stored
  JSON-encoded and read back raw. The table is derived state, so it is cleared
  once on upgrade and the app-state sync repopulates it.

- **Long replies are no longer lost on Slack, Mattermost, WhatsApp and
  Nextcloud Talk.** Only three of eighteen channels split; the rest posted the
  whole rendered reply in one request, so any answer past the platform cap
  failed the *entire* send and you got nothing at all. Four more now split, each
  against a documented limit (Slack 4000, Mattermost 16383, WhatsApp 4096,
  Nextcloud Talk 32000). The others are deliberately left unsplit — no
  authoritative limit was found, and a wrong constant fails sends in a way that
  looks like an outage.

- **WhatsApp, Linq, Lark and DingTalk carry the platform message id** instead of
  minting a UUID per inbound message, so a redelivery is detectable rather than
  running the agent again on a message it already answered.

- **The Slack health probe can fail for a revoked token.** Slack answers
  `auth.test` with HTTP 200 and `{"ok": false}`, so a status-only probe reported
  healthy for exactly the condition it existed to catch.

- **The Linq chat id is percent-encoded** in the three URLs that interpolated it
  raw. It arrives on the inbound webhook and the request carries a bearer token.

- **A failed profile-root lookup is logged on every channel.** The helper was
  copy-pasted into fifteen files and the iMessage copy had dropped its error log,
  so a profile-resolution failure there presented as "no pairing code matched".

- **DingTalk stopped reconnect-storming.** A WebSocket *error* was reported to
  the supervisor as a clean exit, and the clean-exit arm marks a health error
  *and* resets the backoff — one event read as both failure and success. An
  expired ticket or a rate limit therefore reconnected every two seconds
  forever, never escalating toward the 60-second cap, burning the exact API
  budget backing off would protect. A transport fault now returns `Err`; a
  server-side `Close` stays a clean exit.

- **Signal's backoff resets on a working stream, not on a bare connect.** It
  reset the moment the HTTP response was 2xx, before a single event was read,
  and then slept a literal two seconds after the stream ended rather than using
  the backoff at all.

- **Signal no longer drops non-Latin messages.** Any SSE chunk that split a
  multi-byte character failed to decode and was discarded whole. The stream is
  now buffered as bytes and split on line boundaries, so a partial character
  simply waits for the rest of itself.

- **Signal refuses an unroutable reply target.** Anything that was not an E.164
  number or a UUID was treated as a group id, so a typo or a truncated
  identifier was sent to signal-cli as a group. `group:` is now the only route
  to a group, and `send` reports a clear error otherwise.

- **QQ's dedup evicts the oldest id, not an arbitrary one.** Eviction walked an
  unordered `HashSet` under a comment claiming it dropped the oldest, so a
  just-inserted id could be discarded — and a dedup miss costs a complete extra
  LLM turn plus a duplicate reply.

- **DingTalk ACKs a frame before filtering it.** Empty content, a consumed
  pairing code and an unpaired sender all skipped the ACK, so DingTalk
  redelivered frames from exactly the population the pairing flow exists to
  serve.

- **DingTalk's session-webhook map is bounded and validated.** It stored two
  entries per message forever and ignored the expiry DingTalk ships alongside
  them. Entries now carry that expiry and are swept; a URL that is not an HTTPS
  DingTalk endpoint is refused rather than stored, and the read lock is no
  longer held across the outbound POST.

- **Pairing grants access immediately on DingTalk, QQ, Nextcloud Talk and
  Matrix.** Their allowlists were plain `Vec<String>`, so a successful
  `/bind`/`/claim` was persisted but did nothing until the daemon restarted.
  They now also honour a console or CLI allowlist edit at runtime.

- **Telegram typing indicators no longer fight between chats.** One typing slot
  was shared by the whole channel, so starting typing for chat B silently killed
  chat A's indicator — and with the runtime's parallel message path, concurrent
  chats are the normal case. Handles are now keyed by recipient. The channel's
  own 4-second refresh loop is gone as well: the runtime already calls
  `start_typing` on a 4-second cadence, so every tick aborted the task spawned
  four seconds earlier and spawned another.

- **Telegram streaming drafts are no longer truncated for CJK and emoji.** The
  draft was gated and cut in *bytes* against a *character* limit, so a
  non-Latin reply was cut at roughly a third of its intended length. The
  neighbouring `finalize_draft` had this right already.

- **IRC replies stopped vanishing after a disconnect.** The write half survived
  the listener, so `send()` wrote into a half-closed socket and returned
  `Ok(())` with the reply lost and no error anywhere. Every exit from the
  session now clears it, and `send()` reports "IRC not connected" instead.

- **IRC no longer floods itself off the network.** Reply chunks went out
  back-to-back, which most servers disconnect as excess flood — so a long reply
  failed more reliably than a short one. Lines are now paced after a short
  burst. The `433` nickname-in-use retry is capped as well, instead of
  producing an unbounded NICK flood against a server that rejects every
  candidate.

- **The IRC health check no longer opens a connection per heartbeat**, which was
  the single most reliable way to get the bot K-lined, and said nothing about
  whether the live session worked. It now reports on that session.

- **IRC allowlist edits reach the running channel** (`apply_allowed_senders`).

- **Email now requires an authenticated sender before it honours `From:`.**
  The header was taken verbatim as the identity — no SPF, DKIM, DMARC or
  `Authentication-Results` check existed anywhere in the channel — so anyone
  who could deliver mail into the configured mailbox chose who the agent
  thought was talking, including an address listed in `approval_owners`.
  `Authentication-Results` is now parsed, and `dmarc=pass` or an aligned
  `spf=pass`/`dkim=pass` is required. Mail claiming an owner address is
  refused when it did not authenticate, **regardless of configuration**; the
  new `[channels.email] require_authenticated_sender` (default `false`)
  extends the same requirement to plain chat. Refused mail is dropped with a
  warning, never renamed to the shared identity `"unknown"`.

  **Config schema v18 → v19.** Additive with a serde default, and the default
  is the previous behaviour, so existing mailboxes keep working; only the owner
  path tightens unconditionally.

- **Email no longer hands SMTP credentials to a plaintext transport.** With
  `smtp_tls = false` the password went out in the clear with no warning. The
  transport now branches three ways and refuses credentials over plaintext; a
  credential-less local relay still builds.

- **The mailbox password no longer renders in `Debug` output.** `EmailConfig`
  derived `Debug` over the plaintext credential, so one `debug!(?config)` wrote
  it to the log stream. **Rotate any mailbox password that may already sit in
  retained logs** — the fix stops new leaks, it cannot recall old ones.

- **Email stopped losing mail and stopped refetching it forever.** Unparseable
  messages were filed `\Seen` alongside good ones and vanished; a batch where
  *every* message failed to parse flagged nothing at all, so the next poll
  returned the same UIDs indefinitely. Unparseable UIDs now get `\Flagged` as
  well, leaving UNSEEN while staying visible for review.

- **Email timestamps were off by up to ±14 hours.** The date was rebuilt into a
  `NaiveDate` and read as UTC, discarding the header's offset.

- **`<script>` and `<style>` bodies no longer reach the agent's prompt**, and
  HTML entities in mail bodies are decoded rather than passed through raw.

### Added

- **Linq images are fetched under the media policy instead of handed to the
  agent as a URL.** The channel emitted `[IMAGE:<the platform's URL>]`, which
  meant the image either silently never loaded (remote fetch is off by default)
  or was fetched with no size cap and its type taken from the payload — the
  exact combination `docs/security/inbound-media-policy.md` exists to prevent.
  It now goes through the same bounded fetch, byte sniffing and visible
  rejection as Discord and WhatsApp Cloud.

- **Discord and WhatsApp Cloud accept inbound images.** A screenshot sent to the
  bot on either platform was dropped without acknowledgement; the agent could
  already reason about images, it just could not receive them anywhere people
  send them. Both channels now fetch the attachment, sniff its real type from
  the bytes, and hand it to the multimodal path as a `data:` URI. Rejections —
  too large, wrong type, fetch failed — appear as a note in the message instead
  of silence. The rules are written down once in
  `docs/security/inbound-media-policy.md`, not per channel.

- **Email accepts inbound images.** An image attached to an email never reached
  the agent. The only attachment handling sat in a fallback branch that runs
  when a message has *neither* a text nor an HTML body — so a screenshot
  attached to an ordinary email, which is nearly all of them, was dropped
  without a word. Attachments now go through the same policy as every other
  channel, and because the IMAP message already carries the decoded bytes there
  is no fetch, no credential and no attacker-chosen host involved. Parts that
  neither claim to be an image nor look like one — calendar invites, vCards,
  delivery reports — are left alone rather than annotated, since an email's
  attachment list carries protocol furniture a chat platform's does not.
  Anything that is, or claims to be, an image still always produces a marker.
  `require_authenticated_sender` is unchanged: attachments are read only after
  the sender has been accepted.

- **Inbound images are budgeted per sender: 20 images per 10 minutes.** The
  media policy named this as its own known gap — inbound media was an unmetered
  cost lever for anyone the allowlist admits, and on a group channel that is a
  wider set than the operator pictures. The count is kept per
  channel-qualified sender (`discord:<id>`, `email:<address>`), so one
  identifier reused on two platforms does not share an allowance, and it is
  charged **before the download**, so an exhausted sender costs no bandwidth.
  Past the budget an attachment becomes a note naming the wait, like every other
  rejection. Both numbers are constants in `src/channels/media.rs`, not config
  keys — there is no schema change and nothing to set. Telegram and WhatsApp
  Cloud each make one authenticated lookup before the fetch; both check the
  budget before that call too, so an exhausted sender cannot make it either.

- **The gateway reports whether a channel save restarts the runtime.** The
  Telegram connect/allowlist and disconnect replies gain `restarts_runtime`,
  the same decision the human-readable `note` already carried. A console
  cannot branch on prose, so it guessed — and the web console's own hint said
  every save reloads the runtime while this reply said it does not, both on
  screen about the same click. The note is now derived from the flag, so the
  two cannot drift.

- **Replies thread on Discord, Telegram and Mattermost.** The threading seam
  existed and was plumbed through every dispatch site, but exactly one channel
  (Slack) filled it — so in every busy group the bot's replies landed flat.
  Discord now anchors on the prompting message (`message_reference`), Telegram
  on `reply_parameters` for text sends, and Mattermost moved off packing
  `"channel_id:root_id"` into the recipient onto the typed field, with its
  observable behaviour unchanged. `[channels_config] thread_replies` (default
  `true`, schema v22) turns it off without turning off the channel;
  `[channels_config.mattermost] thread_replies` still overrides it. The
  remaining nine channels are designed, not built — see
  `docs/project/2026-08-14-threading-design.md`.

### Changed

- **Setup no longer collects two credentials that nothing uses.** Slack's
  `app_token` (for a Socket Mode path this build does not implement) and Lark's
  `encrypt_key` (which the channel now refuses to start with, since it cannot
  decrypt event bodies) were both prompted as secrets. Neither prompt remains.
  A Slack config that still carries `app_token` logs a startup warning saying it
  is ignored, rather than accepting it in silence.

- **`[channels_config.webhook].port` was removed (schema v21).** Nothing read
  it: the webhook arrives on the gateway's own listener (`[gateway].port`), so
  the key told operators to open a firewall port nothing binds and then the
  callback silently never arrived. An existing config that still carries it
  loads unchanged — serde ignores the key — so there is nothing to do. The setup
  wizard no longer asks for it.

- **Setup no longer defaults a channel allowlist to "allow anyone".** Six
  provisioners pre-filled the allowlist prompt with `*`, and three of them also
  mapped an *empty* answer to `*` — under a prompt whose own label read
  "empty = deny all". Pressing Enter through setup therefore opened the channel
  to every sender on the platform. The prompts now start empty, an empty answer
  stays empty, and both an empty list and a `*` list produce an explicit
  warning. Typing `*` still works and is still honoured.

  This tightens an exposure surface rather than widening one, so no config
  schema change or version bump is involved — the affected defaults are setup
  prompts, not `config.toml` values. Channels already configured are untouched;
  this only changes what a *new* setup run writes. If you relied on pressing
  Enter to get an open channel, type `*` at the prompt instead.

- **Setup refuses to save a credential the platform rejected.** Every probing
  provisioner used to warn and persist anyway, so a typo'd, expired or revoked
  token was written to `config.toml` with the same "configured" state as a
  working one. A 401/403 now stops the write unless you explicitly confirm.
  A *transport* failure (DNS, timeout, offline) is treated as inconclusive and
  still defaults to saving, so air-gapped and offline installs keep working.

- **A provisioner that stops early no longer counts as success.** Emitting a
  failure and then returning `Ok(())` made both setup drivers install the core
  skill and save the config, producing a false "channel is set up" signal.

## [0.19.0-alpha] — 2026-08-11

The Knowledge Base release: 29 fixes and features from a full-subsystem audit
(plans 086–114), every guard mutation-tested, every surface driven live (TUI
via tmux, web console via browser automation) before this cut.

Minor, not patch: config schema moves **v17 → v18** (`[knowledge] enabled`),
the CLI gains a new surface (`kb status|enable|disable`, TUI `/kb`), and two
KB API responses gain fields. **The schema migration is one-way** — after any
command of this release touches `config.toml`, older binaries refuse it.

Console pin moves to claw-ui **v0.3.17** (activation screen, honest empty
states, accurate upload accept list).

### Operators: read before upgrading

- **Every existing knowledge base must be re-embedded once.** Chunks are now
  embedded with their metadata prefix and tagged `<model>+meta1`; `kb drift`
  reports your whole pre-upgrade corpus as stale **by design**. Run
  `rantaiclaw kb re-embed --include-current` (calls your embedding provider
  once per chunk — costs money on paid providers). Rolling back the binary
  after a re-embed needs the matching `kb.db` backup restored with it.
- **The KB now has an explicit on/off switch.** Fresh installs start OFF; an
  install that already carries an embedding key (config or
  `KB_EMBEDDING_API_KEY` env) migrates **ON** automatically. While off, KB
  routes answer `503 kb_disabled` and the agent is not told the KB exists.
  Deactivating keeps your credentials; removing a key is a separate action.
- **A `kb.db` whose recorded embedding dimension disagrees with
  `KB_EMBEDDING_DIM` now refuses to open**, naming both values. That is a
  pre-existing corruption surfacing, not a regression: either restore the
  original dimension or start a new database.
- `KB_INTELLIGENCE_RESOLUTION=fuzzy` (documented but never implemented) now
  fails config load instead of silently behaving as `exact`.

### Added

- `[knowledge] enabled` (schema v18) with an intent-preserving migration;
  gateway `GET/PUT /config/knowledge` carries it, and activation live-probes
  the embedding key so a rejected credential is never persisted (mirrors the
  Telegram `getMe` pattern).
- CLI `kb status` (read-only — never rewrites `kb_meta`), `kb enable`
  (refuses without a resolvable key), `kb disable` (credentials kept); data
  subcommands answer a parseable `kb_disabled` TOON error with exit 1 while
  off. TUI `/kb` shows the same status and toggles.
- `KB_VISION_MODEL` — image ingestion's model is a config knob instead of a
  hardcoded constant (default unchanged: `openai/gpt-5-mini`).
- Model registry documentation: known-good embedding model/dimension pairs,
  the safe model-change procedure, and a per-provider verified compatibility
  matrix (`docs/reference/kb.md`, `docs/reference/kb-providers.md`).
- Graph API capability block now answers *why* a graph is empty:
  `credential_configured`, `graphrag_enabled`, `resolution` (additive).
- Re-extract reports `failed_chunks` + `error`, and answers `502
  extraction_failed` when every chunk failed — a total failure is no longer
  indistinguishable from a document with no entities.

### Fixed

- **Agent search output** carries the full retrieval context and the RAG
  citation-discipline block instead of 120-character previews; a zero-hit
  search states whether the scope is empty or nothing crossed the threshold.
- **Chunks are embedded with their Category/Topic/Section prefix** on all
  three paths (HTTP ingest, CLI ingest, bulk re-embed) — the pipeline's
  design intent, previously reaching zero of them.
- **GraphRAG can see LLM-extracted entities** (mentions were stored with a
  NULL chunk index the SQL join can never match) and **relations survive
  casing/punctuation mismatches** between the model's entity and relation
  arrays; unmatched relations are counted, not silently dropped.
- **Group-scoped vector search finds chunks that rank outside the global
  top-K** — the KNN is now constrained to the group's rowids (sqlite-vec
  0.1.9 `rowid IN`), so a small knowledge base in a large corpus no longer
  returns zero results.
- Graph node selection orders by the same deduplicated degree it displays;
  entity counts report the stored (deduplicated) set; group document counts
  and drift totals exclude soft-deleted documents, so `kb drift` can reach
  `in_sync` again after a console delete.
- Membership rows validate both the group and the document inside the insert
  transaction (foreign keys are off in SQLite here).
- A key entered in the console reaches **every** KB consumer — query
  expansion, contextual retrieval, and the LLM reranker read the unified
  `chat_api_key` instead of raw env; a credential-less reranker is skipped
  with one warning instead of erroring per query.
- The ambient KB hint follows the operator's intent (`enabled`), not the
  existence of `kb.db`; the KB context cache is keyed on the credentials, so
  a key changed from any surface takes effect without a restart.
- The KB 32 MiB upload body limit applies to the upload route alone — other
  KB routes return to the standard 64 KiB cap (unauthenticated callers could
  previously make the gateway buffer 32 MiB per request on any KB route).
- Saving a KB key no longer restarts the gateway mid-request.
- Contextual retrieval and the RAG instruction block, both shipped dead, are
  wired; the standalone query rewriter, dead with a live env knob, is
  removed (`KB_STANDALONE_QUERY_ENABLED` no longer exists).
- Hygiene: character (not byte) thresholds in OCR-fallback detection for
  non-Latin scripts; heading blocks no longer leak body text into section
  paths; hybrid-merge substitutes repeated phrases in document order; graph
  edge filtering pushed into SQL; LLM extraction runs concurrently
  (bounded by `KB_EMBED_CONCURRENCY`); honest error messages for the OCR
  feature gap; bare-word extractor sentinels fail at config load.

### Changed

- Console pin moves to claw-ui **v0.3.17**: the KB panel is an activation
  screen while the KB is off (no more stacked error panels), a rejected key
  shows inline on the form, Deactivate keeps the key, the graph/drawer empty
  states name the actual cause, and the upload picker only offers formats
  the backend accepts.

## [0.18.4-alpha] — 2026-08-10

One security fix (#444) and the console pin that completes it: an API key
stored in `api_url` was held on disk in plaintext and rendered in the web
console's base-URL field.

Patch rather than minor: no new surface and no config schema change, so this
rolls back freely. The one behaviour change worth knowing is that a
credential-shaped `api_url` is removed from `config.toml` on the next load —
see the note below, and rotate the key if this applies to you.

Console pin moves to claw-ui **v0.3.16**, which stops the base-URL field
holding a value the gateway has stopped returning. Without it the key stays
on screen until a page reload even after this release withholds it.

### Security

- **An API key stored in `api_url` is no longer kept on disk or shown in the web
  console.** `api_url` is written to `config.toml` in plaintext, unlike `api_key`,
  which is encrypted at rest. v0.18.0-alpha started rejecting credential-shaped
  writes at the config API, but that guard is write-only: every config that
  already held such a value kept it, and `GET /api/v1/secrets` returned it
  verbatim into the console's **API base URL** field — a plain-text input, not a
  password one — so the key was displayed in the browser.

  Observed on a real profile: `api_key = "enc2:…"` (encrypted) next to
  `api_url = "sk-or-…"` (an OpenRouter key, plaintext).

  Three layers now apply one rule — credential-shaped values are never stored,
  never echoed, always warned about:

  | layer | behaviour |
  | --- | --- |
  | `Config::load_or_init` | drops the value between read and parse, writes the cleaned config back, and warns naming the file and telling the operator to rotate the key |
  | `GET /api/v1/secrets` | withholds a credential-shaped `api_url` so the console cannot render it |
  | `rantaiclaw doctor` | new `config.api_url` check reports a value that is not a usable URL |

  A malformed-but-harmless value (a typo, a bare hostname) is deliberately
  *kept*: it is not a secret, and dropping it silently would hide the operator's
  mistake. That is the case the new `doctor` check reports.

  **Operators: if a key was ever stored in `api_url`, rotate it.** It was held
  unencrypted and rendered in the browser; removing it does not undo that.
  Restart the daemon after upgrading so the running process stops holding the
  old value in memory.

### Changed

- **Console pin moves to claw-ui v0.3.16.** The Providers form mirrored
  `GET /secrets` into the base-URL field behind a truthy guard, so it only ever
  filled the field and never emptied it. A value the gateway stopped returning
  stayed on screen until a page reload — which is exactly what the withholding
  above causes. Both fields also gained real labels; they sit next to each
  other, one takes a URL and one takes a credential, and pasting a key into the
  wrong one is what created the finding above.

## [0.18.3-alpha] — 2026-08-09

One fix: `doctor models` reported a passed check for a provider it could not
reach. This is the other half of the Ollama finding from v0.18.0-alpha — that
release made the probe able to fail, and left the verdict still saying it
passed.

### Fixed

- **A failed model probe no longer reports as a passed check.** `doctor models`
  printed `✅ model catalog check passed` for a provider it never reached.
  Observed on a machine with no Ollama running: the fetch failed, the command
  fell back to a previously-cached list, and the run summary counted it among
  the "ok". An operator had no way to learn their provider was down.

  `run_models_refresh` returned `Result<()>`, which collapsed four outcomes into
  one `Ok` — three of which involve no successful fetch. It now reports which
  one it hit, so `doctor models` can grade it:

  | what happened | before | now |
  | --- | --- | --- |
  | fetched live from the provider | `✅ passed` | `✅ passed (N models)` |
  | cache inside its TTL, no request made | `✅ passed` | `✅ cached catalog is fresh (provider not contacted)` |
  | provider returned an empty catalog | `✅ passed` | `⚠️ stale — nothing verified` |
  | the fetch failed outright | `✅ passed` | `⚠️ stale — provider unreachable, nothing verified` |

  The run summary gains a `stale` count, kept separate from `ok`.

  `models refresh` is unchanged: its job is to hand back a usable catalog, and
  falling back to a cached list still does that. Only the *diagnostic* command
  changes, because only it claims to have verified anything.

### Changed

- **`doctor models --provider <name>` now exits non-zero when that provider
  served only a stale cache.** It asks whether the provider is reachable, and a
  previously-cached list does not answer that. A reachable provider still exits
  zero. If you script this command, a provider that is intentionally offline
  some of the time will now be reported as a failure.

### Notes

- No config schema change, and the console pin stays at claw-ui `v0.3.15`. This
  release rolls back freely.
- `ModelRefreshOutcome` and `StaleCacheReason` are new public types, and
  `run_models_refresh`'s return type changed. All in-tree callers are updated;
  external callers of the library API would need to adjust.

## [0.18.2-alpha] — 2026-08-08

Four memory fixes. The first one changes what reaches the model, so read it even
if you skip the rest.

Every fix here was reproduced by a failing test before it was written, and each
regression test was checked by restoring the old behaviour and confirming the
test goes red — the counts below say which tests actually discriminate and which
only guard against the fix over-reaching.

### Fixed

- **Forgetting a core memory now removes it from the prompt too.** `MEMORY.md` is
  injected into every system prompt, and on the `sqlite` and `lucid` backends it
  is a *projection* of the `core` rows rather than the store itself. Only the CLI
  re-projected after a write. A memory deleted through the agent's own
  `memory_forget`, the TUI's `/memory remove`, or `DELETE /api/v1/memory/{key}`
  left the authoritative store and stayed in the file the model reads:

  ```
  <!-- rantaiclaw:memory:begin -->
  - rotation_note: staging credentials rotate weekly
  <!-- rantaiclaw:memory:end -->
  ```

  The projection is otherwise rebuilt only when a backend is constructed. For
  `rantaiclaw run` that is the next process; for the gateway and the TUI, both
  long-lived, it was the rest of the process lifetime — and a session started
  inside that process read the stale file. The store side was the mirror image: a
  `core` memory written mid-session was not in the injected file at all.

  All seven write paths now re-project. Eight of the ten new tests fail against
  the previous behaviour, one per call site. The `markdown` backend is
  deliberately excluded — it owns `MEMORY.md` directly.

- **The `markdown` backend replaces instead of appending, and forgets every
  copy.** Storing a key twice wrote two lines, which inflated `count()`, showed
  the key twice in `list()`, and left `get()` returning whichever copy sorted
  first. `forget` then stopped at the first file that matched, so a key present
  in both `MEMORY.md` and a daily log lost one copy, kept the rest, and still
  reported success — `memory_forget` answered "Forgot memory: k" about an entry
  `get()` would still return. Since that tool exists partly to delete sensitive
  data, a false success there is worse than a missing feature.

  `SqliteMemory` and `PostgresMemory` both upsert on `key`; `Memory` is one
  trait, so this was a contract divergence rather than a backend flavour. A
  re-store under a different category now moves the entry, matching what sqlite's
  upsert does to `category`.

  Only reached when `[memory] backend = "markdown"`; the default is `sqlite`.
  Existing duplicate lines collapse on the next write of that key — no migration.

- **`memory stats` no longer prints a total its own breakdown contradicts.**
  `Total:` came from `count()` while the `By category:` block was built from
  `list()`, which is capped at 1000 rows. Past the cap the two disagreed with
  nothing saying the breakdown was partial — 1100 stored entries reported
  `Total: 1100` above categories summing to 1000. The block is now labelled
  `(most recent N of M)` when the page is short, matching the wording
  `memory list` already used.

  The same command also swallowed a `count()` failure as `Total: 0`, which is
  indistinguishable from an empty store. `Health:` does not cover that gap:
  sqlite's health check is `SELECT 1` and survives a damaged `memories` table.
  It now reads `unavailable (<cause>)`.

  **If you parse this command:** `Total:` is no longer always an integer, and the
  category header can carry a suffix. It is a human-facing diagnostic, not a
  documented machine interface.

- **`memory_forget` consults the autonomy gate before it reads the store.** The
  `contains` selector resolves by scanning every entry, and that ran before the
  policy check. A read-only or rate-limited caller was answered out of memory
  contents — `'deploy' matches 2 memories (b, a); be more specific` — instead of
  being told it was refused, which is an instruction to retry a call that can
  never complete. Nothing was ever deleted; the gate did stop the mutation, just
  late. The scan also happened outside anything the rate limiter accounts for,
  since `enforce_tool_operation` is what records the action.

### Notes

No config schema change: `schema_drift` passes without a snapshot update, so this
release carries no migration and rolls back cleanly.

## [0.18.1-alpha] — 2026-08-08

**Nothing in this release changes how the binary behaves.** Both commits are
test-only; the shipped artifact is byte-for-byte equivalent in behaviour to
0.18.0-alpha. It exists so the fixes below are carried on a tag rather than only
on `main`. If you install RantaiClaw, you can skip it.

It matters if you run the test suite from source.

### Fixed

- **Unit tests no longer write into the operator's own `~/.rantaiclaw/`.** Five
  tests treated a `TempDir` as isolation while the code under them resolved its
  destination from the process `HOME`, so every `cargo test --lib` appended to
  real state:

  - Two wrote to `sessions.db`. `open_session_store` and
    `open_cli_session_store` resolve the session database from
    `ProfileManager::active()` — from `HOME` — not from the `Config` handed to
    them, so a synthetic `Config` isolated nothing. Each run left a
    `[cron:test-job cron-job] Say hello` session (dangling at
    `message_count = 1`, the provider having failed as the test asserts) and a
    `hello` / `test-model` session. On one machine these had reached 267
    sessions — 88% of that profile's history — and read as a runaway cron job
    rather than test residue.

  - Three wrote `active_workspace.toml`. `run_quick_setup_with_home` takes
    `home` as a parameter and every write honours it except the last:
    `persist_workspace_selection` resolves its destination from `HOME` instead.
    The marker landed in the real `~/.rantaiclaw/` naming a tempdir deleted
    moments later. That file precedes `~/.rantaiclaw/config.toml` in the
    resolution order, so a stale one shadows the real config — the split-brain
    `active_workspace_marker_is_temp_leak` already existed to catch, which is
    why the symptom was a warning on every CLI invocation rather than a broken
    install.

  Each fix pins `HOME` under the crate-shared `test_env::ENV_LOCK` **and asserts
  the pin took**, so it cannot rot into a no-op — which is exactly how a sibling
  test pinned in 0.12 kept looking fixed while the one beside it leaked. Removing
  either pin now fails its test with the real path in the message.

  Verified by row count against a real profile: an unpatched 0.18.0-alpha binary
  takes the session table 39 → 41 on those two tests alone; patched, 41 → 41, and
  a full `cargo test --lib` (4097 tests) leaves both the session database and the
  workspace marker byte-identical.

## [0.18.0-alpha] — 2026-08-07

The provider/model catalog, audited by diffing it against what the providers
actually serve rather than by reading it. Six changes; the security one first.

### Security

- **The model probe no longer prints `api_url` into its error output.**
  `rantaiclaw doctor models` printed a live provider API key in plaintext on its
  `[llamacpp]` line. Four independent links produced it and each is closed:
  `run_models_refresh` handed the *global* `config.api_url` to every provider
  probe, and `resolve_live_models_endpoint` trusts that argument unconditionally
  for llama.cpp — so a sweep built llama.cpp's endpoint out of whatever the
  active provider had stored there. The fetch error then echoed the endpoint
  verbatim. The value was **not transmitted** (an unparseable URL fails inside
  the HTTP client before a socket opens), but it reached stdout, and therefore
  terminal scrollback and CI logs.

  Endpoints are now parsed before the request is built and reduced to
  scheme + host + path in any error — `userinfo` and query strings are dropped,
  and a value that does not parse as a URL is withheld entirely.

  **If you ran `doctor models` on an affected build, rotate the key.** An
  operator whose `api_url` already holds a credential keeps that stored value
  until they next set it; nothing rewrites config on upgrade.

### Changed

- **`PUT /api/v1/secrets` now rejects an `api_url` that is not an http(s) URL,
  and one that looks like an API key.** Any non-empty string was previously
  accepted and written to `config.toml` **in plaintext**, while the `api_key`
  in the same request body is encrypted at rest. Validation runs before any
  mutation, so a rejected body leaves the whole config untouched. This is a
  contract change: a request that used to return 200 can now return 400.
- **A live model list is authoritative; the curated list is a seed.** The
  catalog previously appended every curated id the live list lacked. Five of the
  twelve curated OpenRouter entries were absent from that provider's live
  catalog — two of them (`meta-llama/llama-spark`, `openai/gpt-5.5-codex`) exist
  nowhere at all — so the union manufactured options that fail at call time.
  Once you have run `models refresh`, the list you see is the provider's own.
- **Providers with no curated catalog report an empty list** instead of a single
  entry literally named `default`, which was not a model id on any of them
  (`synthetic`, `opencode`, `doubao`, `copilot`, `lmstudio`, `ovhcloud`).
- **Default models changed for five providers.** Two pointed at models that do
  not exist: `venice` (`zai-org-glm-5.1` → `zai-org-glm-5-2`; Venice separates
  version parts with dashes) and `nvidia` (`meta/llama-spark` →
  `meta/llama-3.3-70b-instruct`; NVIDIA NIM serves no `llama-spark`). Three more
  were absent from their own provider's picker, so setup wrote a `default_model`
  the operator could not re-select: `ollama`, `llamacpp` and `bedrock`.
  Existing configs are not rewritten — a profile already holding one of these
  keeps it until you change the model.
- **Bedrock model ids use one format.** Its four-entry list carried three, two
  of which omit the `-v1:0` suffix Bedrock requires. Bedrock has no live model
  discovery, so curated is its entire catalog and a malformed id there can never
  be corrected by a refresh.
- Refreshed the OpenRouter, Venice, NVIDIA, astrai and Ollama curated lists
  against live catalogs from those providers. The setup wizard's provider-tier
  labels no longer name specific model versions (they advertised "GPT-4o, o1,
  o3", "Grok 3" and "Gemini 2.0 Flash & Pro" while the lists one file over said
  otherwise). Knowledge-base image ingestion moves off `gpt-4o-mini`.

### Added

- **`rantaiclaw models refresh --all`** refreshes every registered provider in
  one sweep, continuing past providers that lack a key or live-discovery
  support. This existed only as `doctor models` — the command nobody reaches for
  when they want to update a model list. `--all` conflicts with `--provider`,
  always forces a live refresh, and `--help` states that the sweep sends each
  provider's configured (or env-supplied) key to that provider's own endpoint.

### Fixed

- **The TUI `/model` picker reads the model cache.** It was built from the
  curated list alone, so `models refresh` and `doctor models` — both of which
  write `models_cache.json` — had no effect on the TUI at all. On a profile
  whose cache held 400 live OpenRouter models the picker still offered 12.
- **Anthropic completions no longer down-tier models the match arm never
  named.** `with_anthropic_max_tokens` enumerated the *high* tier and let
  everything else fall lower, so `claude-opus-4-8` received 64k instead of 128k
  and the Claude 5 family received 4096 — a 16x undershoot. Both truncate a long
  generation silently: the operator sees a short answer, not an error. Known
  lower tiers are now enumerated instead, and an unrecognized `claude-*` logs a
  warning rather than quietly taking the floor.
- **A remote-Ollama refresh performs a real probe.** That branch returned a
  hardcoded ten-entry list which was then cached and reported as
  `✅ model catalog check passed` — observed passing on a machine with no Ollama
  running. A probe that cannot fail is not a check.
- The channel runtime's in-chat `/model` reply no longer carries its own copy of
  the cache path, deserialization structs and lookup. All four surfaces — TUI,
  CLI, channels, gateway — now resolve one catalog.

### Notes

- **No config schema change**, and the bundled console stays at claw-ui
  `v0.3.15`. Like v0.17.1-alpha and unlike v0.17.0-alpha, this release rolls
  back freely.
- Two invariants were added to keep this class of drift from returning: every
  provider's default must appear in that provider's own curated list, and every
  Bedrock id must carry its version suffix. The only prior coverage exercised a
  single provider, which is why the defects went unnoticed. Correcting the data
  also required correcting three existing tests that had pinned the broken
  values in place.
- Not addressed: the cost pricing table (`get_default_pricing`) has zero overlap
  with any current default model, so enabling cost tracking leaves every model
  you actually use unpriced. `[cost] enabled` is `false` by default, so nothing
  is broken today. Tracked for a follow-up that can verify real prices.

## [0.17.1-alpha] — 2026-08-06

Two defects on the update path itself, found by taking v0.17.0-alpha on a real
install rather than by reading the code.

### Fixed

- **A successful update no longer ends in a fatal-looking error.** After
  printing `✓ updated` and `✓ daemon service restarted`, the run finished with
  `Error: Failed to migrate config schema`. Everything had in fact worked; the
  error came from the post-update console notice, which spawned a child with
  inherited stderr. That child loads config on its way to the check, moments
  after the binary was replaced, so it can fail for reasons unrelated to the
  update that just succeeded. The last thing on screen was `Error:` directly
  under a line explaining how to roll back — inviting an operator to undo a
  working update. The notice is advisory and now stays silent when it cannot
  run.
- **`--backup` produced no tarball.** It wrote the archive inside the directory
  tree it was archiving, so `tar` read the file it was still writing and failed
  the whole run with "file changed as we read it" — reported only as a `⚠`,
  while what was lost is the artifact you would restore from. The snapshot
  directory is now excluded from the archive.

### Notes

- No config schema change, and the bundled console stays at claw-ui `v0.3.15`.
  Unlike v0.17.0-alpha — which migrated the config to schema v17 and is
  therefore one-way — this patch can be rolled back freely.

## [0.17.0-alpha] — 2026-08-06

The memory subsystem, audited by running it rather than reading it.

Most of what follows was found by driving the binary against a real store —
not by reading code, and not by a failing test. Several defects returned
confident wrong answers, which is why a green suite had never caught them.

### Added

- `memory reindex` re-embeds entries the current embedding model cannot use,
  so changing embedding provider or dimensions no longer silently disables
  vector search for everything stored before the change.
- `GET /api/v1/memory` accepts `category` and `q`. `q` routes through the
  backend's ranked recall and composes with `category`; entries carry `score`
  when a search ranked them. Both are additive — absent behaves as before.
- `POST`, `GET /{key}` and `DELETE /{key}` on `/api/v1/memory`: the console
  had been calling write endpoints that did not exist.
- The agent reports which stored memories shaped a turn. The TUI prints
  `↺ recalled N memories: …`; the console shows them as chips beside Sources.
  Emitted only when something was actually injected.
- `/memory stats` in the TUI, and `--category` on `/memory add` — the CLI, the
  API and the console could all pick a category; the terminal could not.

### Fixed

- **A turn no longer recalls the question it is answering.** Auto-save writes
  each user message to memory before recall runs, so the store held a verbatim
  copy of the question. Being a perfect lexical match it took the top rank, and
  scores normalise *relative to the best hit* — so one self-echo pushed every
  curated fact under `min_relevance_score`. Measured on a live store, the same
  query returned one entry (its own question) with auto-save on, and five
  curated facts with it off. Now the echo is dropped **before** the threshold
  and the survivors are re-ranked.
- `/memory recall project 2024` searched for `project`. A trailing token was
  parsed as a positional limit, so any query ending in a number silently lost
  it. Limit is now `--limit N`.
- `/memory list <category>` reported the whole store's count beside a filtered
  body — `(121, listing the most recent 1)`. A filtered list now reports the
  filtered count.
- One conversation's memory no longer reaches another's prompt on a shared
  channel.
- Memory backends now honour the contract they advertise: `forget` really
  forgets on markdown, and an unrecognised `backend` is a startup error rather
  than a silent fallback to a different store with different semantics.
- The memory schema was declared twice and had drifted; the sqlite backend
  could fail to open. There is now one definition.
- Narrow terminals no longer clip the fields that matter most — the autonomy
  indicator used to become an ambiguous single letter at 60 columns.

### Changed

- Relevance scores are normalised per result set on every backend, so
  `min_relevance_score` means the same thing everywhere: "at least this
  fraction as good as the best hit".
- Timestamps are stored in UTC and rendered to second precision.
- `MEMORY.md` is a one-way projection of the store's core memories, written
  between markers; anything outside them is preserved byte-for-byte.
- The response cache was removed. It was never wired up, and its key had no
  scope dimension.
- Config schema is now v17 (the response-cache keys are migrated away).
- Bundled console moves to claw-ui `v0.3.15`: the memory panel gains search,
  category filtering and paging — every entry is reachable, where it
  previously stopped at 100 with no way forward.

### Notes

- Channels inject memory context only on a conversation's **first** turn. This
  is pre-existing behaviour and is unchanged here; it is documented so it is
  not mistaken for a regression.
- The self-echo fix changes what every turn sends the model. That is the point
  of it, and it is the blast radius.

## [0.16.4-alpha] — 2026-08-03

The terminal's skill screens, audited by driving them rather than reading them.

### Fixed

- **A failed ClawHub search was silent.** The error was logged and the previous
  results were left on screen — indistinguishable from a search that succeeded
  and returned the same thing. A failure you cannot see is one you act on. It
  now says so beside the title, and names the root cause (`Connection refused`)
  rather than our own "GET clawhub search" context.

- **A search gave no sign it was running.** Six to sixteen seconds against the
  live registry with the stale list still showing and nothing moving; you could
  not tell whether Enter had registered. Installing already animated a spinner,
  so searching — the slower of the two — was the one without feedback.

- **`↓` bounced between the last two entries of a long list.** The end-of-list
  wrap returned to the top of the last *page* instead of the top of the list.
  Latent for as long as a page was the whole screen; reachable once a two-row
  entry halved the stride.

- **Rows were clipped mid-word at the border.** They are cut with an ellipsis
  now, so a cut reads as a cut. The fit is measured in display cells rather
  than characters — a Chinese summary occupies twice the width a character
  count budgets for it, and ClawHub returns those.

- **Literal `\n` escapes appeared verbatim** inside ClawHub summaries, where a
  publisher had written them into their own frontmatter.

- **The skill detail panel explained every skill with a summarizer's example.**
  `weather` suggested `e.g. summarize today's standup notes`. It names the
  skill in front of you now, and gained `Source`, `Folder` and `Tools`.

- **`/skills new` and `/skills edit` did nothing.** Only the singular `/skill`
  accepted them, so the plural fell through to the picker, which preselected
  nothing and said nothing. Both spellings route to the same handlers now.

### Changed

- **`/help` shows each command's invocation form.** Two dozen commands
  implement `usage()` and nothing rendered it — its only readers were two error
  paths — so `/skill new`, `/skill edit` and `/skill install` were documented
  in a string no user could reach. Commands that take no arguments still show
  their bare name.

- **Pickers and info panels size to their contents** instead of taking the
  whole screen. Five skills used to sit at the top of a forty-six-row box.

- **Installed skills show where they came from** — `yours`, `@publisher`,
  `bundled`, `git`, `local`. After installing `@steipete/weather` the row read
  simply `weather`, so the publisher you chose on the install screen was gone
  by the time you looked at what you had. ClawHub rows are marked `installed`
  or `@other installed`, since the gateway refuses to overwrite another
  publisher's directory and an install that cannot happen should not be
  offered.

### Notes

Terminal-side only. No gateway, API, or configuration change, and the console
pin stays at claw-ui v0.3.14.

Two of the tests written for this shipped green against the bug they were
meant to catch: ratatui clips at the border whatever it is handed, so
asserting that a row stops there passes for a hard mid-word cut too. They were
found by mutating the fix away and watching them stay green, and every test
here was re-checked the same way.

## [0.16.3-alpha] — 2026-08-03

You could not type a space into the skill authoring form. This fixes that, and
rebuilds the Skills panel around it.

### Fixed

- **A space could not be typed into the skill form.** `Kopi Pagi` came out as
  `KopiPagi` — in Name, in Description, and in every Instructions step. Any
  multi-word value was unreachable, which is most of them.

  The form deliberately holds no state of its own: each keystroke writes the
  whole field into the `SKILL.md` document and reads it straight back, which is
  what lets the Form and Markdown views share one source and keeps
  hand-written sections intact. But both halves of that round trip normalized
  — the writer trimmed, and so did the reader — so a trailing space was
  deleted before the next character could arrive after it. Normalization
  belongs at save, not at every keypress; only line breaks are stripped now,
  since those are the one thing that genuinely breaks a line-oriented
  frontmatter parser. Whitespace at the ends never mattered: the loader trims
  it either way.

- **`Add step` did nothing once a step existed.** Same defect from the other
  direction — the writer filtered empty items out, so a newly added blank row
  disappeared before it could be typed into, and clearing a step's text
  deleted the row out from under the cursor.

### Changed

Ships as claw-ui v0.3.14, which this release pins.

- The left rail reads **Skills**, not *ClawHub Skills*. Installed skills also
  come from bundled packs, git, local paths, and the user's own hand; naming
  the marketplace made the section look like it was only for browsing someone
  else's work. Route ids are unchanged, so `#skills` still resolves.

- The Skills panel is rebuilt around the authoring form. `Write` is reachable
  from both views instead of only Installed — it used to disappear exactly
  when a user with nothing installed most needed it. The installed list gained
  search and origin badges (`yours`, `@publisher`, `bundled`, `git`, `local`),
  the ClawHub error state gained the retry it never had, and the editor moved
  from a modal to a drawer carrying a running size against the gateway's 64 KB
  body cap — a limit that previously surfaced only as a `413` after a failed
  save.

- Smaller corrections in the same pass: `Needs a name.` no longer greets an
  untouched field, labels are bound to their inputs, `Enter` continues the
  step list, the uninstall prompt names the skill rather than its directory,
  and the nav badge follows your own writes instead of reporting the count
  from page load.

### Notes

The gateway is untouched — `/api/v1/skills*` is unchanged, and this is a
console pin bump plus its release.

The regression test types character by character through the same write/read
cycle the component performs. That is the only shape in which this reproduces:
asserting on a single write passes either way, which is why the existing suite
was green throughout.

## [0.16.2-alpha] — 2026-07-31

The skill authoring form shipped unreachable. This makes it work.

### Fixed

Three defects in the web console's skill editor, all found by driving it with
a real browser rather than reading the code. Ships as claw-ui v0.3.13, which
this release pins.

- **The form never opened when creating a skill.** Clicking `Write` went
  straight to the markdown view, under a message saying the file's structure
  had been changed by hand — about a template the editor had generated itself
  a moment earlier. The check deciding whether the form can be used rejected a
  blank `name:`, which is exactly what a new skill starts with. The form,
  which is the feature, was unreachable.

- **The title heading was written blank.** Typing a name updated the
  frontmatter but not the `#` heading, so skills created through the console
  landed on disk with a bare `#` as their visible title. That heading is part
  of the body the model reads, so it was not only untidy.

- **The pencil always opened the markdown view.** The editor's view was stored
  state pushed by an effect: while a skill's content was still loading the
  document was empty, empty does not parse, so the effect switched to markdown
  once and nothing ever switched back. A momentary condition latched
  permanently.

### Notes

None of the three was reachable from the unit suite as it stood. The first had
a test that passed a name the editor never supplies, so the failing path was
never exercised; a second test asserted the buggy behaviour outright. The
third lived in the ordering of an async fetch against a React effect, which no
function-level test can observe.

A skill created through v0.3.12 has a blank `#` title on disk. Harmless, and
editing and re-saving it now fixes it.

## [0.16.1-alpha] — 2026-07-31

Four providers could be configured but never answered, `doctor` blamed your
network for it, and setup was sending API keys to two domains that do not
exist.

### Security

- **Onboarding sent freshly-entered API keys to unregistered hostnames.** The
  setup flow validates a key by sending it as a bearer token to a
  `/v1/models` URL. The host came from a table in
  `onboard::provision::provider` that had drifted from the one the client is
  actually built with — and two of its entries named domains that do not
  resolve: `api.zPUmlw.com` for Z.AI and `api.moonshot.io` for Moonshot
  International.

  Nothing leaked: DNS failed before any connection, so those keys were never
  transmitted and **no rotation is warranted on account of this**. The
  exposure was latent — either name could be registered by anyone, and from
  that moment every setup run selecting those providers would have handed over
  a working key.

  The table is gone. Setup now resolves the endpoint from the same source the
  provider client uses, so the set of hosts that can receive a key is exactly
  the set the agent already talks to. Where no endpoint is known the key is
  saved unvalidated with a message saying so, rather than sent somewhere
  guessed.

  Three further entries pointed at the wrong host without being fictional:
  `vercel`, `glm`, and `cohere`.

### Fixed

- **groq, xAI, Venice, and Vercel AI Gateway sent every message to a 404.**
  `OpenAiCompatibleProvider` appends `/chat/completions` to the configured base
  URL verbatim, and these four shipped with a base missing the path their
  vendor serves on. They could be selected, shown as ready, and then failed on
  every single request with no indication why.

  | provider | was | now |
  |---|---|---|
  | groq | `api.groq.com/openai` | `api.groq.com/openai/v1` |
  | xai | `api.x.ai` | `api.x.ai/v1` |
  | venice | `api.venice.ai` | `api.venice.ai/api/v1` |
  | vercel | `api.vercel.ai` | `ai-gateway.vercel.sh/v1` |

  Two were not simply missing `/v1`: Venice serves on `/api/v1` (the `/v1`
  path answers 402), and Vercel's gateway is on a different host entirely.

- **`doctor` turned a provider's name into a URL.** Its endpoint table held 8
  of the 33 providers in the catalog, and anything absent fell through to
  using the provider name itself as an address — `minimax` became
  `minimax/models`. reqwest cannot build a request from that, and its refusal
  was reported as `network error: builder error`, pointing you at your
  connection when nothing had been sent. Roughly twenty providers hard-failed
  this way on a healthy install.

  The check now says what is true: a provider it has no endpoint for is
  reported as not probed, rather than probed wrongly. Region-varying families
  (minimax, GLM, Moonshot, Qwen, Z.AI) resolve from the same constants the
  client is built with, so `minimax` and `minimax-cn` no longer collapse to
  one endpoint.

- **`doctor` probed GLM on the wrong host.** `glm` and `zhipu` are the same
  provider under two names and the client talks to `api.z.ai`, but the check
  probed `open.bigmodel.cn` — so a green tick there proved nothing about the
  configured client. Only the explicit `-cn` aliases belong on bigmodel.

### Notes

Recorded rather than guessed at: `qianfan`'s base (`aip.baidubce.com`)
redirects to a Baidu error page, so it is wrong too, but the replacement its
URL pattern suggests was not confirmed against documentation. Four further
providers — cloudflare, doubao, together, cohere — answer identically on every
path, so unauthenticated probing cannot establish whether their base is
correct; each needs a real key to confirm.

## [0.16.0-alpha] — 2026-07-31

Write and edit your own skills — from the web console, from the TUI, or by
hand.

Skills could be created from chat (`author_skill`) and nowhere else. Anyone
who wanted to sit down and write one, or fix a typo in one they wrote last
week, had to edit files by hand and hope. Both surfaces now offer it, and
both refuse to touch a skill someone else manages.

### Added

- **A `Write` button and a per-card pencil in the web console.** The editor
  has two views over one document: a form for name, description, tags, and
  instructions, and the raw markdown. Its entire state is the `SKILL.md`
  text — the form reads values out of it and patches them back — so moving
  between views cannot lose a section you wrote by hand. When a file's
  structure no longer matches what the form can locate, the form view is
  hidden rather than shown broken, and editing continues in markdown.
  Requires claw-ui v0.3.12, which this release pins.
- **`/skill new "<name>"` and `/skill edit <name>` in the TUI**, handing the
  file to your `$EDITOR`. No form: TUI users already have an editor, and a
  form there would be a worse one inside it. It also means pasting a prepared
  `SKILL.md` finally works — the TUI is suspended while the editor runs, so
  the composer's paste handling is not involved at all. `/skill edit` accepts
  either the display name or the directory name.
- **Three gateway routes carrying the console editor**:
  `GET`/`PUT /api/v1/skills/{slug}/content` and `POST /api/v1/skills`. All
  three are owner-scoped like their siblings *and* refuse any skill you did
  not author, with `403`. That gate is load-bearing: a skill's whole file
  becomes part of the agent's system prompt on the next load, so a route that
  rewrites one rewrites the agent's standing instructions.
- **`.origin.json`, recording who put each skill on disk** — `authored`,
  `clawhub`, `bundled`, `git`, or `local`. Written at every install path.
  Skills that predate it are classified from their directory's shape, and
  that inference is replaced by a real marker the first time the skill is
  saved. `GET /api/v1/skills` reports it as `origin`, alongside a new `slug`.

  This is what the edit affordances gate on. Before it, a skill you wrote, a
  bundled pack member, and a folder a third party copied in were
  **byte-identical on disk** — so there was no honest way to decide whether
  Edit should appear. Editing the wrong one loses the work silently: bundled
  skills are re-seeded by the next `setup` run, vendor-managed ones by their
  installer.

### Fixed

- **The API could create a skill it could not then disable or delete.** Skill
  routes were addressed by manifest `name`, which is free text, and
  `validate_slug` — which they run it through — rejects spaces. So a skill
  called `Kopi Pagi` answered `400` on `PUT .../enabled` and `DELETE`, while
  `GET`, which has no such guard, worked. The CLI never had the bug. Latent
  until now because ClawHub slugs are already slug-shaped; this release ends
  that, since every console-authored skill gets a human display name. All
  skill routes now address by directory slug, with a name fallback on the
  read routes so existing clients keep working. The `[skills.entries.<name>]`
  config key is unchanged — the routes resolve a slug and hand the name down.
- **A skill with a blank `description:` was described as `---`.** The
  frontmatter parser drops empty values, so the lookup missed and the
  fallback scanned from the top of the file and returned the frontmatter
  fence. Cosmetic in `skills list`, but not only cosmetic: the description is
  what the model reads to decide when a skill applies.
- Web console `Disable` and `Uninstall` now work on skills with a display
  name containing a space — the client half of the addressing fix above.

### Notes

Not included, and deliberately: skills still live in two directory roots
(`profiles/<p>/skills/` and `<workspace>/skills/`), and the write side now
targets only the first. Consolidating them, and the third-party installer
work that depends on it, is a separate effort.

## [0.15.2-alpha] — 2026-07-31

Make the always-on core skill actually always on, and stop a profile's paths
ignoring the profile.

### Fixed

- `owner-permissions` is installed on the setup paths users take. It is the
  sole always-on core skill — it teaches the agent the owner/guest model
  behind `manage_permissions` and `issue_pairing_code`, both of which are
  registered unconditionally, so without it the tools work but the agent has
  no manual for them. Only the headless section installed it, and `setup`
  reaches that section only when stdin is not a terminal; with one it launches
  the TUI overlay instead. The skill described as always-on was, in practice,
  almost never installed.
- Configuring a channel installs it too. `section/channels.rs` had always done
  this once a multi-user channel existed — "even if the skills section was
  skipped" — but none of the fifteen channel provisioners did, and those are
  what the TUI runs. A multi-user channel is the whole reason those tools
  exist, so this was the case that mattered most.
- A `Profile`'s paths resolve from its own `root` instead of re-deriving them
  from `name` through the global home on every call. Production layout is
  unchanged and a test pins that equivalence; what changes is that a profile
  pointed at a scratch directory now stays there. The provisioner smoke tests
  had been leaving a `test` profile in the developer's real `~/.rantaiclaw`,
  visible in `rantaiclaw profile list`, with contents that depended on what had
  run before.

No config keys, no API surface, and no CLI syntax changed.

## [0.15.1-alpha] — 2026-07-30

Remove a skills-onboarding branch that could never execute.

`SkillsSection::run` carried an interactive path calling into a dialoguer flow
that browsed ClawHub, multi-selected from the listing, and asked which
publisher a shared slug meant. Nothing could reach it: `setup <topic>` matches
a provisioner first and returns, so `setup skills` runs the provisioner and
never touches the section, while a bare `setup` reaches it only when stdin is
not a terminal — and with a terminal the TUI setup overlay runs instead. The
branch was therefore entered only where dialoguer has no terminal to prompt
on.

That left three implementations of skills onboarding for one job. This removes
the one that cannot run, along with `clawhub::install_many` and its report
types, whose only caller it was.

No behaviour changes. ClawHub browsing during setup was already directed to
the TUI's `/skills install`, by both the provisioner and the overlay, and
headless installs already work through `rantaiclaw skills install @owner/slug`.

The publisher prompt added to that branch in v0.15.0-alpha was real code on an
unreachable path; the parts of that release that are live — publisher-qualified
references, the `409` candidate list, per-skill provenance, and the agent
tools — are untouched.

## [0.15.0-alpha] — 2026-07-30

Make ClawHub skills installable again, and make it clear whose code you are
installing.

ClawHub now namespaces skills per publisher, so a bare slug no longer
identifies a skill: `GET /skills/<slug>` answers `409 AMBIGUOUS_SKILL_SLUG`
when several people publish it. That is 18 of the top 20 slugs, and the client
only ever sent bare ones — so installing `weather`, `github`, or
`obsidian` failed on every surface, with an error that read
`clawhub returned status 409 Conflict` and said nothing about why.

### Added

- `skills install` and `skills inspect` accept a publisher-qualified
  reference (`@steipete/weather`) alongside a bare slug. The owner is sent as
  `?owner=` on every endpoint an install walks.
- An ambiguous slug now reports the candidate publishers, annotated with
  install counts and ClawHub's official marker so the choice is an informed
  one. The TUI and the setup wizard turn that list into a prompt; the web
  console into a picker.
- `POST /api/v1/skills/install` answers `409 ambiguous_skill_slug` with a
  `matches` array instead of a generic `500`. Each entry carries a
  `reference` the client can send straight back.
- `GET /api/v1/skills` reports a `clawhub` object per installed skill (owner,
  slug, version, reference), read from a new `.clawhub.json` marker. Omitted
  when unknown — absence means unattributed, not "not from ClawHub".
- `skills_search` returns a ready-to-use `reference`; `skills_install`
  accepts it and, on an ambiguous slug, answers with the exact references to
  retry.

The publisher is never chosen automatically. Installing a skill stages remote
code the agent will later read and act on, and popular slugs attract
look-alike forks — one of the four `weather` publishers is a verbatim copy of
the top one, same display name, same summary.

### Fixed

- `skills update` re-fetches from the publisher a skill was installed from,
  rather than resolving the slug again and possibly swapping authors.
- Installing over a slug held by a different publisher is refused instead of
  reported as already installed.
- Batch installs report their failures. They went to `tracing::warn!`, which
  no console renders, so the onboarding wizard printed an empty
  "Installed from ClawHub:" line and no reason — the common outcome, since
  the listing it browses reports no publisher.
- The TUI install picker distinguishes same-slug results, installs the one
  shown, and no longer discards the publisher prompt on a keystroke.
- The picker's hint describes what its keys actually do, and PgUp/PgDn move a
  screenful instead of a fixed five rows.
- The web console marks installed per publisher, and its "official" badge no
  longer shares a colour with "installed".

### Changed

- Bundled console pinned to claw-ui `v0.3.11`.
- Removed the alt-screen render paths orphaned when chat moved to the
  alt-screen: they had no callers and carried a second, better-looking picker
  renderer that never drew.

## [0.14.0-alpha] — 2026-07-29

Make an autonomy change reach every surface without a restart. `[autonomy]`
had ten fields; only two could be refreshed on a running process, each through
its own bespoke override slot. The other eight were read straight off the
struct and stayed frozen at whatever was on disk when the process started —
so editing them saved to config and changed nothing.

Minor bump: cron tools no longer accept an `approved` argument, the Strict
preset now refuses `shell` at the gate rather than removing it from the
registry, and scheduled cron jobs are subject to the risk gate for the first
time. No config schema change (stays 16); the claw-ui pin moves to `v0.3.10`.

### Fixed

- **The whole `[autonomy]` section now refreshes on a running policy.** All ten
  fields move into one slot swapped as a unit, so a reload reaches
  `forbidden_paths`, `workspace_only`, `block_high_risk_commands`,
  `require_approval_for_medium_risk` and the budgets — not just `level` and
  `allowed_commands`. Process state (the rate-limit window, `/allow` grants,
  the approval registry) is deliberately excluded and survives a refresh.
- **The rate limit is enforceable on the gateway again.** The web console
  rebuilt its policy every turn, which reset the hourly window with it, so
  `max_actions_per_hour` never tripped there — a budget of 20 allowed 200
  actions. Regression shipped in 0.13.0-alpha.
- **The channel approval gate follows a live autonomy change.** It cached the
  boot level, so tightening from Full to Supervised left the gate open until a
  restart. Fail-open on the path where an arbitrary chat sender is the caller.
- **Switching between Manual and Smart takes effect on channels.** Both are
  `Supervised` and differ only by `always_ask`, which was cached at
  construction, so the switch was a no-op — and Smart to Manual is a
  tightening.
- **The channel system prompt no longer briefs the model on a stale preset.**
  The safety section is re-rendered per turn against the live policy, so the
  gate and the briefing move together.
- **The approval prompt names the command the gate actually rejected.** It read
  the boot allowlist while the gate read the live one, so after a reload that
  narrowed the list it named the wrong command — approving it would not have
  helped. `/allowlist` showed the same stale list, now relabelled "Config
  allowlist".

### Security

- **Cron tools can no longer approve themselves.** `cron_add`, `cron_run` and
  `cron_update` exposed `approved` as a tool parameter, so the model filled it
  in: a call refused for needing explicit approval could be re-sent with
  `approved: true` and pass. The parameter is gone from all three schemas.
- **Scheduled cron jobs now pass the risk gate.** The scheduled path checked
  autonomy, the allowlist and forbidden paths but never the risk
  classification, so a job the same policy would refuse from an interactive
  turn ran unchallenged at fire time.

### Changed

- **Strict refuses `shell` at the gate instead of unregistering it.** The tool
  stays listed and is denied on call with a policy reason, so the model reports
  the real cause rather than "I don't have that capability" — and leaving
  Strict mid-session restores it without a rebuild. Strict enforces the same
  set of refusals as before; the two characterization tests exist to prove it.

## [0.13.0-alpha] — 2026-07-27

Make the autonomy preset mean the same thing on every surface. A preset
switched in the TUI was invisible in the web console because the two wrote
the same four-rung ladder into `config.toml` with different encodings. Minor
bump: `strict` now enforces `readonly` rather than `supervised`, which is a
real change in what that preset blocks. No config schema change (stays 16);
the claw-ui pin moves to `v0.3.9`.

### Fixed

- **Autonomy preset encoding is now shared between the TUI/CLI and the web
  console.** `rantaiclaw autonomy <preset>`, the TUI's `/autonomy` and
  Shift+Tab now write `[autonomy].always_ask` alongside `level`, which is the
  pair the console reads. Previously `manual`, `smart`, and `strict` all
  collapsed onto `supervised` with `always_ask` untouched, so the console
  resolved every TUI-set preset to "Manual" and a switch made there produced
  no visible change at all.
- **`strict` enforces read-only.** It maps to `AutonomyLevel::ReadOnly`
  instead of `Supervised`, so every tool gated on `can_act()` is refused —
  file writes, `http_request`, browser, cron, tasks, `memory_store`, ssh,
  pty, skill installs — not just `shell` being unregistered. This matches
  what the preset already claimed, what the docs described, and what the web
  console has always sent for that rung.
- **The Strict system prompt describes the whole refusal.** It previously
  mentioned only `shell`, so the model kept offering writes and fetches the
  policy then refused. It also no longer asserts `shell` is absent from the
  tool list — a preset switched mid-session can leave it listed while every
  command is denied.
- **Setup now applies the approval preset it asked you to pick.** Both
  onboarding paths wrote `<profile>/policy/*.toml` and stopped; the runtime
  gate reads `config.autonomy`, so a fresh install that chose Strict, Manual,
  or Off ran under the default `supervised`. The marker is now mirrored into
  the config, read back from disk so an existing policy file wins over the
  offered preset.
- **The gateway's webhook path follows autonomy changes without a restart.**
  Its tool registry was built once at startup, pinning every tool's
  `SecurityPolicy` to the boot level. Because `ApprovalManager` treats
  `readonly` as blocked elsewhere, the strictest setting failed *open* — no
  approval prompt and a boot-pinned `can_act()` that still said yes. The
  registry is now built per turn, matching the console chat path, which
  already constructed a fresh agent per request and was never affected.

### Changed

- `[autonomy].always_ask` is now written by preset switches and by
  `rantaiclaw setup approvals`. `smart` clears it, which drops the default
  `ssh`/`pty` always-ask pair — the encoding the web console has always
  written for that rung.
- Documented `[autonomy]` defaults for `auto_approve` and `always_ask`
  corrected; both were listed as `[]`.

### Notes

- Existing installs keep their current `config.toml` until the next preset
  switch or `setup approvals` run; nothing is rewritten on upgrade.
- Operators parked on `strict` who relied on file writes or network tools
  should move to `smart`.
- The companion console fix ships in claw-ui `v0.3.9`; run
  `rantaiclaw ui update` to pick it up.

## [0.12.0-alpha] — 2026-07-25

Keep the optional web console (claw-ui) in sync with the binary — without
forcing it. Adds a proper `ui update` command and non-intrusive "a newer
console is available" notices. Minor bump: new `ui update` CLI subcommand
(runtime-contract addition). No config schema change (stays 16); the claw-ui
pin is unchanged (v0.3.8).

### Added

- **`rantaiclaw ui update`** — refresh the web console to this binary's pinned
  claw-ui release. Idempotent (a no-op "already up to date" when the installed
  version matches the pin) unless `--force`; `--check` reports availability
  without downloading. Clearer than re-running `ui install` to update.
- **Web-console version marker** — `ui install`/`ui update` record the installed
  claw-ui tag in a `.version` file, so drift against the binary's pin is
  detectable.
- **Freshness notices (non-forcing)** — `ui start` offers to update a lagging
  console (an interactive `[y/N]` prompt on a TTY, a one-line notice otherwise),
  and a successful `rantaiclaw update` reports when a newer console is available.
  Neither auto-installs — updating is always an explicit `ui update`.

## [0.11.0-alpha] — 2026-07-25

CLI usability and polish. Three new read commands (`integrations list`, `models
list`, `config show`), a batch of display and honesty fixes across the command
surface, and a consistent minimal-mono restyle of the main read commands. Minor
bump: new CLI subcommands (runtime-contract additions). No config schema change
(stays 16).

### Added

- **`integrations list`** — browse all integrations grouped by category; the bare
  `integrations` command now defaults to this instead of erroring with a usage
  message.
- **`models list [--provider <ID>]`** — view a provider's cached/curated model
  catalog (default model marked) with no network call.
- **`config show`** — print the active configuration as JSON with every secret
  redacted, reusing the gateway's two-layer secret scrubber.

### Fixed

- **Logs no longer pollute stdout** — on non-TTY/piped runs the tracing subscriber
  writes to stderr, so `rantaiclaw <cmd> | …` output stays clean for scripts.
- **`status` lists all 16 channels** — driven by a shared roster so it can no
  longer disagree with `channel list`; unconfigured channels show a neutral `○`
  instead of a red `❌`.
- **`cron list` renders schedules cleanly** — a `Display` impl for `Schedule`
  replaces the raw `Cron { … }` debug dump.
- **`autonomy` (no-arg) reports the enforced level** from `config.toml` (matching
  `status`/`doctor`) and warns when the preset marker has drifted — display only;
  enforcement was always driven by `config.autonomy.level`.
- **`insights` can't panic** on a short or non-ASCII latest-session id.
- **`channel add`/`remove` help is honest** — states that CLI add/remove redirect
  to `onboard`/config-edit and lists all 16 channel types.

### Changed

- **Minimal-mono CLI restyle** — a shared `cli_style` layer gives `status`,
  `autonomy`, `cron list`, `models list`, `channel list`, `insights`,
  `session list`, `skills list`, and `permissions show` consistent dim section
  headers, aligned fields, and `●`/`○` status dots. Color is applied only on a
  TTY; piped output stays ANSI-free.

## [0.10.0-alpha] — 2026-07-24

Full skills lifecycle across every surface. `install`/`enable`/`disable`/`update`/
`remove` now behave consistently in the CLI, the TUI, and the gateway API; remote
skills carry an explicit trust boundary; and several install-path hardenings land.
Minor bump: new CLI subcommands, new gateway skill-management routes, and a config
schema bump (15 → 16).

### Added

- **`skills enable` / `skills disable` CLI commands** — flip a skill on or off
  without editing config by hand; skill entries now match case-insensitively.
- **Gateway skills management API** — `install`, `enable`, `disable`, and
  `uninstall` routes (`POST`/`PUT`/`DELETE /api/v1/skills*`) plus read-side status
  fields, so the web console's skills panel drives real actions instead of a
  read-only list.
- **TUI skills lifecycle parity** — enable/disable toggle with live reload,
  unified name matching, and a gated-row UX for skills blocked by policy.
- **Remote-skill trust boundary** — the open-skills source is pinned to an
  explicit ref, remote entries are de-duplicated and shown compactly, and provider
  `api_key` is stored at rest (config schema **15 → 16**).

### Fixed

- **`skills remove` is a true uninstall** — removes across all roots (bundled,
  ClawHub, and `install`ed), and no longer 404s when the target skill was
  previously disabled.
- **`skills update` is non-destructive** — atomic swap that never deletes the
  existing copy before the fetch succeeds, so a failed update can't leave a skill
  missing.

### Security

- **Install-path hardening** — `install-deps` downloads are anchored to the target
  directory and sha256-verified; ClawHub installs enforce the security scan and
  require sha256 + an HTTPS base URL.
- **Skill write-tools gated** — authoring/write tools require the matching autonomy
  level, are rate-limited, and are owner-only; `author_skill` frontmatter list
  values are sanitized to prevent injection.

### Notes

- Pins claw-ui **v0.3.8** (unchanged) for `ui install`.

## [0.9.1-alpha] — 2026-07-23

Tool-approval UX is made honest and consistent across the TUI and the web
console, and the web console can now approve shell commands instead of hanging.
Patch bump: behavior/label fixes plus a backward-compatible `always` field on the
approvals API.

### Fixed

- **TUI approval** — the `[Y]` chip now reads "yes (session)" (Y allowlists the
  basename for the whole session, not "once"); `/deny` cancels the entire turn
  like the inline `N`/`Esc` key; and concurrent blocked commands no longer strand
  an approval off-screen (the box advances to the next still-queued request).
  Corrected a stale "auto-deny on timeout" comment and dropped inert cascade code.
- **Web console** — a Supervised `shell` command not on the allowlist no longer
  hangs the turn: its command-level approval is surfaced through the same
  in-browser modal + `POST /api/v1/approvals/{id}`, mirroring the TUI (one modal
  per command; cascading `a && b` prompts per blocker).

### Added

- **Web-console approval parity with the TUI** — the tool-approval modal gains an
  **Always** option (`POST /api/v1/approvals/{id}` accepts `{ approve, always }`;
  back-compatible — `{ approve }` still works), a Deny that cancels the turn, and
  an "Always" grant that persists across the conversation's messages.

### Notes

- Requires claw-ui **v0.3.8** for the console "Always" button (the pinned default
  `ui install` fetches).

## [0.9.0-alpha] — 2026-07-22

Scheduled tasks ("cron") become a first-class, cross-surface feature: create and
manage recurring or one-shot jobs — shell **or** agent — from the HTTP API, the
CLI, the TUI, the web console, and conversationally from a chat channel, with the
agent's scheduled output delivered back to the chat it was asked in. Minor bump:
new runtime-contract surfaces (API routes, CLI flags, TUI command) plus one agent
tool removed.

### Added

- **Gateway** — `/api/v1/cron*` HTTP API: list / create / update / delete a job,
  force-run (`POST /cron/{id}/run`), and read run history (`GET /cron/{id}/runs`).
  Auth-gated like the rest of `/api/v1`.
- **CLI** — `rantaiclaw cron add|add-at|add-every|once` gain `--agent` (create an
  agent job; the positional is the prompt) and `--model`; new `cron run <id>`
  (force-run + record) and `cron runs <id> [--limit]`.
- **TUI** — `/cron` opens an interactive jobs picker; a job's detail panel exposes
  `[r]` run · `[p]` pause/resume · `[d]` delete; `/doctor` reports scheduler health.
- **Web console (claw-ui)** — a Schedules panel: create shell/agent jobs, edit,
  pause/resume, run-now, and view run history (requires the paired claw-ui release).
- **Channels** — conversational scheduling: when asked on an announce-capable
  channel (Telegram/Discord/Slack/Mattermost) to send a recurring message, the
  agent creates a `cron_add` agent job whose output is delivered back to that chat.

### Changed

- Cron engine fixes: one-shot shell jobs no longer re-fire; in-flight guard against
  overlapping runs; agent-job timeout; `[scheduler].enabled` gate honored.

### Removed

- The redundant `schedule` agent tool (shell-only, no delivery) is removed in favor
  of the delivery-capable `cron_add` (+ `cron_list/remove/update/run/runs`). Both
  wrote the same store; keeping the weaker one caused models to schedule jobs that
  never delivered. Migration: use `cron_add`.

### Fixed

- Deterministic channel delivery: a `cron_add` from an announce-capable channel now
  defaults `delivery` to the origin chat even when the model omits it, so scheduled
  messages reliably arrive instead of landing only in run history.

## [0.8.3-alpha] — 2026-07-20

The per-platform reply rendering that v0.8.2-alpha introduced for Telegram is now
wired to the rest of the channels. Every channel except Matrix renders the
agent's GitHub-Flavored Markdown into the platform's own dialect instead of
leaking `**bold**`/`##`/tables as literal text. This changes outbound behavior on
twelve channels; it is versioned as a patch.

### Changed

- **Discord, DingTalk, Mattermost** render replies as `StdMarkdown` — CommonMark
  markup is kept; tables become an aligned ASCII grid in a fenced block on
  Discord/DingTalk (which have no native tables) and stay native pipe tables on
  Mattermost. Discord's naive char-count splitter (which could cut a code fence
  in half) is replaced by the fence-aware splitter.
- **Slack and WhatsApp (Cloud + Web)** render replies as `LightMarkup` — the
  single-char markup these platforms actually use: `**bold**` → `*bold*`, links
  → Slack's `<url|text>` or WhatsApp's `text (url)`, tables → an ASCII grid.
  Slack output escapes `&`/`<`/`>` as its `text` field requires.
- **Signal, QQ, Linq, IRC, iMessage, Nextcloud Talk, Lark, Email, CLI** strip
  markup to readable `Plain` text (headings uppercased, emphasis removed, links
  → `text (url)`, tables → aligned ASCII). IRC keeps its own 512-byte PRIVMSG
  line splitter, now fed the rendered text.
- See `docs/reference/channels.md` → "Reply Formatting" for the full matrix.

### Notes

- **Matrix is intentionally not wired** — it already renders GFM natively via
  `matrix-sdk`, so nothing leaks, and the `channel-matrix` feature currently
  cannot be built (`matrix-sdk 0.16` overflows the type-check recursion budget,
  which is why CI omits `--all-features`). A render target is deferred until the
  feature builds again.
- DingTalk's `\*literal\*` escaping is not verified against a live DingTalk
  client; if its markdown parser shows the backslash, that escaping will be
  dropped in a follow-up.

## [0.8.2-alpha] — 2026-07-19

Telegram replies now render as HTML instead of shipping raw markdown, so
headings, rules, and tables stop leaking as literal text. This does change the
Telegram channel's outbound behavior; it is versioned as a patch.

### Changed

- **Telegram renders replies as HTML.** `#`/`##`/`###` headings become bold,
  `---` rules become a line, runs of blank lines collapse, and code blocks and
  tables render as `<pre>` — instead of leaking `#`/`---`/`|` through Telegram's
  legacy `parse_mode=Markdown`. Each chunk carries a plain-text twin that is
  sent as a fallback if Telegram rejects the HTML, and streaming draft edits are
  rendered as plain text mid-response.
- The agent's markdown is now rendered per platform through a shared `format`
  library, selected via a new `render_target()` method on the `Channel` trait.
  Only Telegram is wired so far; every other channel keeps its current behavior
  (the plain-text baseline default). Matrix wiring is written but held back until
  `matrix-sdk` builds under `--all-features` again.

### Notes

- Not yet verified against a live Telegram bot at release time — the rendering
  is covered by unit tests and CI, but the actual send has not been exercised
  end-to-end. Verify on a real chat when installing this build.

## [0.8.1-alpha] — 2026-07-19

A focused fix to the interactive TUI chat composer so paste and the input box
stay in sync, matching Claude-Code-style behavior. Patch bump — no runtime
contract (config / CLI / provider / channel) changes.

### Added

- **Dynamic composer height.** The inline chat input now grows to fit its
  content (1–6 text rows) and shrinks back, instead of a fixed 2-row box.

### Fixed

- **Cursor no longer drifts on wrapped lines.** Wrapping and caret placement now
  derive from one shared layout pass, so the terminal cursor always sits on the
  real character.
- **Paste works under tmux.** Multi-line pastes are reconstructed from raw key
  events when the terminal does not deliver bracketed paste, and collapse to a
  `[Pasted text #N +M lines]` placeholder instead of splitting into many turns.
- **No ghost composer box.** Resizing the inline viewport now clears the box at
  its real tracked position, fixing duplicate top-borders that accumulated on
  every grow/shrink.
- A lone `Tab` in the composer no longer inserts a literal tab character.

## [0.8.0-alpha] — 2026-07-18

A large accumulated batch spanning multiple review/hardening sprints since
0.7.15-alpha. The headline is a broad security sweep of the exposure surface
(two RCE-class allowlist bypasses, two SSRF vectors, three secret-leak paths),
alongside profile isolation, per-channel markdown rendering, and a provider-auth
parity fix for the rig-core migration. Minor bump (not patch) because several
changes alter runtime contracts — see **Changed** for the behavior flags.

### Security

- **Command-allowlist bypass hardening.** Closed two allowlist-completeness
  gaps that allowed arbitrary command execution past the shell high-risk gate:
  `find -execdir/-exec` and `git --upload-pack=`/short-flag smuggling both
  reached a shell without gate review. The gate now inspects the effective verb
  after global flags and rejects the exec-delegating forms.
- **SSRF defense on outbound fetch tools.** `http_request` and `browser` now
  pin the resolved address and block DNS-rebinding / redirect-to-internal
  (link-local, loopback, RFC1918) so a hostile URL cannot pivot to gateway or
  cloud-metadata endpoints.
- **Secret-leak fixes.** Config redaction now covers the IRC / Lark / WhatsApp
  credential stems it previously missed; channel config no longer echoes secret
  values in diagnostics; MCP subprocesses are spawned with a cleared
  environment (`env_clear` + explicit allowlist) so provider keys don't leak to
  third-party MCP servers.
- **Secret-file permissions.** The master key / secret store is written `0600`
  without a world-readable window (TOCTOU-safe create).
- **Webhook signature enforcement is fail-closed.** Unsigned / bad-signature
  inbound webhook requests are rejected rather than processed.
- **Inbound image handling is workspace-confined** and guarded against
  decompression-bomb payloads.

### Added

- **Per-profile data isolation.** `sessions.db` and `kb.db` (knowledge base)
  now live under the active profile directory instead of a shared global path,
  with a WAL-checkpoint-first migration on load. WhatsApp defaults are also
  per-profile.
- **Channel markdown rendering.** A shared formatting library renders agent
  output per channel (light-markup, standard-markdown, and HTML variants for
  platforms that need it) instead of leaking raw markdown.
- **Knowledge-base OCR ingestion** for image documents.
- **Gateway credential-awareness.** Switching to a provider with no usable
  credential now surfaces a warning instead of silently failing later.
- **TUI paste handling** collapses large pastes and shreds them from scrollback.

### Changed

- **Anthropic/Gemini provider auth parity restored (rig-core migration).** The
  default provider path routes special auth modes correctly again: Gemini
  `GEMINI_API_KEY`/`GOOGLE_API_KEY` env keys resolve, Gemini CLI OAuth and
  Anthropic setup-tokens (`sk-ant-oat01-`) route to the legacy providers (which
  the rig client cannot serve), and Anthropic prompt caching is re-enabled on
  the rig path. Consequence: **`anthropic-custom` now requires an API key**, and
  the legacy provider modules are permanent (their planned removal is
  cancelled). Setup-token / CLI-OAuth requests do not stream (documented
  tradeoff); the API-key path is unchanged (streaming + native tools).
- **`GET /api/v1/providers` now requires a bearer token.** It was the only
  `/api/v1` data route without an auth check; it now honors the same pairing
  gate as the rest of the API.
- **Shell commands now inherit common tooling env vars.** The shell tool's env
  allowlist (`SAFE_ENV_VARS`) was so narrow that `kubectl`, `docker` (remote /
  rootless), `aws`/`gcloud`, `git`-over-ssh-agent, and proxied commands failed
  with "not found" / "no credentials" even in the TUI. It now also forwards the
  HTTP(S) proxy vars, `KUBECONFIG`, `DOCKER_HOST`, `SSH_AUTH_SOCK`,
  `GIT_SSH_COMMAND`, `AWS_PROFILE`/`AWS_REGION`/`AWS_DEFAULT_REGION`,
  `GOOGLE_APPLICATION_CREDENTIALS`, `XDG_RUNTIME_DIR`, and `KRB5CCNAME`. These
  are functional pointers (paths / sockets / selectors), never secret values —
  API keys and tokens are still stripped (local-capability widening, CLAUDE.md §3.6).
- **README no longer teaches `allow_public_bind = true`** in its example; the
  exposure boundary stays localhost-by-default.
- **Bundled claw-ui console pinned to v0.3.4** (the `ui install` default). Picks
  up the render-time `</think>` / `[IMAGE:…]` strip fixes and the
  provider-switch no-credential toast that pairs with the gateway
  credential-warning above.

### Fixed

- **Anthropic `max_tokens` regression.** The default (rig) Anthropic path sent
  `max_tokens: None`, which the API rejects for every non-claude-4 model
  ("max_tokens must be set for Anthropic") — so all claude-3.x requests errored
  before being sent. Fixed with a per-model default.
- **Streaming UTF-8 chunk-boundary splits** in the OpenRouter / OpenAI-compatible
  providers no longer abort a stream when a multibyte character lands on a
  buffer boundary.
- **MCP supervisor backoff** no longer resets its retry counter on every respawn
  (runaway restart loop) and honors the configured backoff.
- **Service install (systemd --user)** now captures `PATH` /
  `WorkingDirectory` at install time, so tools like `kubectl` resolve when the
  agent runs as a service.
- **Failing-provider hot-reload** no longer drops the configured autonomy level.
- **Docker tool timeout** escalates to `SIGKILL` after `SIGTERM` instead of
  hanging.
- **Flaky-test env-lock fragmentation.** Consolidated ~17 per-module env mutexes
  into one crate-shared lock so channel-owner / pairing / persona / config tests
  stop clobbering each other under parallel `cargo test`.
- Numerous smaller correctness fixes across channels, gateway config
  lost-update, think-tag stream handling, and the agent tool-loop
  force-summary path.

### Performance

- HTTP client reuse across runtime-proxy calls, lazy-compiled regexes, a
  batched knowledge-base ingest transaction, and a lighter rerank helper.

## [0.7.15-alpha] — 2026-07-13

### Fixed

- **Stopping a web-chat turn now actually stops the work.** Cancelling a
  long-running prompt (e.g. an install) — or hitting the shell timeout — used to
  leave the underlying subprocesses running, so the agent kept "thinking" about
  the cancelled prompt and the next turn stalled. The native runtime now runs
  each shell command as its own process group and reaps the **whole group**
  (SIGTERM → grace → SIGKILL) on cancel/timeout; docker containers are stopped
  via signal forwarding; and a pending tool approval is aborted together with
  the turn (#172, #174, #177).
- **Chat session persistence is atomic and concurrency-safe.** Turns are written
  in a single `IMMEDIATE` transaction with a busy-timeout, and a cancelled,
  errored, or empty turn is no longer half-persisted (#173).
- **pty / ssh session hygiene.** Unique default pty session names (no cross-turn
  collision that destroyed another turn's session), no orphaned session on a
  cancelled `start`, and ssh exec now closes its channel on timeout and evicts
  dead sessions from the registry (#175, #176).
- **Shell timeout raised 60s → 10min**, with clearer tool-result reporting
  (stderr folded in on success, exit code surfaced on failure) and a bounded
  read to cap output memory (#174).

### Changed

- **Console bumped to claw-ui v0.3.2.** Hardens web-chat cancel/cleanup (no UI
  wedge, no context bleed, no stuck streaming), adds a mobile off-canvas sidebar
  and a focus-trapped tool-approval modal, and lands a batch of accessibility +
  rendering fixes (icon aria-labels, skip link, keyboard-operable session rows,
  `<think>`/`[object Object]` render guards). `ui install` now pins v0.3.2 by
  default.

## [0.7.14-alpha] — 2026-07-12

### Fixed

- **Web-console login over a LAN IP no longer gets stuck.** The console now
  ships claw-ui **v0.3.1**, which marks the `rc_session` cookie `Secure` based
  on the request's real protocol instead of unconditionally (the prebuilt
  release always runs `NODE_ENV=production`). Browsers no longer drop the
  session cookie over plain `http://` at a LAN IP, so login persists and reaches
  the chat page. `ui install` pins v0.3.1 by default.
- **`rantaiclaw uninstall --all` / `--purge` no longer orphans the web console.**
  Uninstall stopped the daemon but not the `ui start` console, which is tracked
  separately in `~/.rantaiclaw/ui/.run` — so the full-tree wipe removed that file
  out from under a still-running process, leaving it holding the port and
  untrackable by `ui stop`. Uninstall now stops the console before the wipe.

## [0.7.13-alpha] — 2026-07-12

### Added

- **Configurable web-console bind address (`[ui] host` / `ui start --host`).**
  The console binds `127.0.0.1` (loopback) by default; set `[ui] host = "0.0.0.0"`
  (or a specific IP), or pass `ui start --host <addr>`, to reach it from other
  devices on your LAN. `ui start` output adapts: a loopback bind prints the
  `ssh -L` port-forward hint; a network bind prints the reachable LAN URL plus a
  login-state note (🔒 when a console login is set, ⚠ otherwise — enable one with
  `rantaiclaw setup login`). The console is a full agent-control surface, so the
  default stays loopback and LAN exposure is an explicit operator opt-in.

### Fixed

- **`rantaiclaw ui install` no longer orphans a running console.** It now stops
  the running console (via its `.run` PID file) before wiping the install dir, so
  reinstalling (e.g. after `update`) no longer leaves an untrackable process
  holding the port.

## [0.7.12-alpha] — 2026-07-12

### Added

- **`rantaiclaw ui start` prints an SSH port-forward hint on remote hosts.** The
  web console binds `127.0.0.1` only, so on a VM accessed over SSH it isn't
  reachable from your local machine. When a remote session is detected (via
  `SSH_CONNECTION`), `ui start` now prints a ready-to-copy
  `ssh -L <port>:127.0.0.1:<port> <user>@<server-ip>` command plus the URL — on
  both the fresh-launch and already-running paths. The bind stays loopback-only;
  no exposure change.

## [0.7.11-alpha] — 2026-07-12

### Changed

- **The web console now installs from a prebuilt, signed release instead of
  building from source.** `rantaiclaw ui install` downloads a SHA256- and
  cosign-signed claw-ui standalone artifact, verifies it (failing closed on a
  missing signature), and extracts it; `rantaiclaw ui start` serves the
  production build with `node server.js` bound to `127.0.0.1`. This removes the
  on-machine `git clone` + JS build (and its `npm audit`/`sharp` noise), gives
  the console the same SHA256 + cosign supply-chain guarantee as the binary
  updater, and makes installs fast. Notes: `--ref` now selects a **release
  tag** (was a git ref), and **`node`** is now a prerequisite for `ui start`.

## [0.7.10-alpha] — 2026-07-11

### Fixed

- **The TUI no longer leaves empty "Untitled" sessions on launch.** `TuiContext`
  opened a `"tui"` session in the store before any input, so opening and closing
  the TUI (or `/new`) with no message left empty, untitled 0-message sessions
  accumulating in `session list` and the web console's session sidebar (a shared
  `sessions.db`). Session creation is now deferred until the first message is
  persisted; resume (`--resume` / `/resume`) still binds the existing session
  immediately, and titling/multi-turn are unchanged.

## [0.7.9-alpha] — 2026-07-11

### Fixed

- **Channel owners are recognized under any of their identity forms.** The owner
  gate matched only the single sender the runtime resolved (username-preferred
  for Telegram), while the per-channel chat allowlist checks every form — so an
  owner added by numeric id was silently treated as a guest whenever that sender
  also had a username. Owner matching now checks every form via `can_approve_any`
  and `ChannelMessage.sender_aliases` (`/claim` already stored both). No
  permission is widened: matching stays case-sensitive with `@` stripped, and
  `*`/empty-list semantics are unchanged.
- **Channel agents no longer self-refuse owner-only tools.** When an approval
  owner chats, the channel system prompt now states the sender is a verified
  owner, so cautious models stop declining owner-only tools (`manage_permissions`,
  `issue_pairing_code`) without calling them. The runtime gate remains the sole
  enforcer; non-owner turns get no owner context.
- **A leaked temp-dir workspace marker no longer shadows the active profile.** An
  `active_workspace.toml` pointing under the OS temp dir (e.g. left by a
  non-hermetic test) is ignored with a warning, preventing a config split-brain
  where owner/config edits appeared not to apply until the marker was removed.

## [0.7.8-alpha] — 2026-07-11

### Added

- **Knowledge Graph API now exposes an intelligence capability signal.** Both
  `GET /api/v1/kb/graph` and `GET /api/v1/kb/documents/{id}/intelligence` return
  a `capability { intelligence_enabled, extraction_model }` block so the console
  can distinguish "extraction disabled" from "no entities yet" instead of an
  indistinguishable empty graph. The model name is not a secret; additive — no
  existing field changed.
- **Scope-aware graph statistics.** `/graph` stats gain `corpus_entities`,
  `corpus_relations`, and a `truncated` flag (scope-wide, honouring `?group=`)
  alongside the existing `total_nodes`/`total_edges`, so the console can render an
  honest "showing N of M" rather than presenting a capped count as the total.
  Graph edges now carry a `weight` (merged duplicate relation rows), surfaced on
  the API and in the `kb graph` CLI output (JSON + TOON).
- **Hard node ceiling for graph queries.** `GET /api/v1/kb/graph?limit=` is now
  clamped by a server-side `GRAPH_HARD_CAP` (5000), independent of `limit` and
  `KB_GRAPH_MAX_NODES`, bounding the returned node set.

### Fixed

- **Graph edges are de-duplicated by `(source, target, relation_type)`** and node
  `degree` is recomputed from the deduped set, so repeated per-document
  extractions no longer inflate edges or degree.
- **`GET /api/v1/kb/documents/{id}/intelligence` returns `404` for a missing
  document** instead of `200` with empty arrays (which was indistinguishable from
  a document that exists but has no entities), matching `GET /documents/{id}`.

## [0.7.7-alpha] — 2026-07-10

### Added

- **`rantaiclaw ui start` now self-heals a stale or foreign process on the
  gateway port** instead of blindly reusing whatever is listening. It probes the
  gateway's public `GET /api/v1/version` (which now also reports an opaque
  `config_fingerprint` of the loaded config) and: reuses a current gateway;
  restarts one running a stale binary version or stale config (e.g. an
  out-of-date login `password_hash` after a failed hot-reload); and errors —
  never signalling the process — when the port is held by a foreign or
  unidentified app. Both stop paths are identity-guarded against PID reuse.

### Changed

- **Default gateway port is now `9393`** (was `3000`, which collides with other
  local dev servers such as Next.js/Vite). Configs written by rantaiclaw are
  unchanged — they serialize `port` explicitly and keep their value; only fresh
  configs (or hand-written configs omitting `[gateway] port`) pick up the new
  default. Bumps the config schema to **v12** (no migration action needed).
  Docker/compose images keep an explicit `3000` (container-isolated) and are
  unaffected.

### Fixed

- **The TUI console login gate now renders full-screen** instead of being clipped
  inside the inline chat viewport (the password field and hint were cut off and
  the welcome splash bled through behind it). It takes over the terminal via the
  alt-screen path like the first-run wizard, with a centred, padded card; the
  banner + chat return after a successful unlock.

## [0.7.6-alpha] — 2026-07-09

### Added

- **Optional single-operator console/TUI login (username + password).** A new
  `[gateway.login]` config section (`username`, argon2 `password_hash`) gates the
  web console (claw-ui) and the TUI when a password is set — enable or disable it
  with `rantaiclaw setup login`. `POST /login` verifies the credential and issues
  the same bearer token that already guards `/api/v1/*`; the public
  `GET /api/v1/auth/info` reports only `{ "login_required": bool }` (never the
  username). Verification is stateless — the gateway keeps no login session;
  repeated failed attempts are rate-limited and locked out. When login is enabled,
  `rantaiclaw ui start` no longer auto-injects a token, so the browser prompts for
  the password. Default-off: with no `password_hash`, behavior is unchanged.
  - Requires a claw-ui build that ships the login page (posts to `/login`).
  - Adds the `argon2` dependency (one-way password hashing).
  - Bumps the config schema to **v11** (additive; no migration action needed).

### Fixed

- **Console-login build/test regressions caught post-merge.** Restored the
  `#[cfg(feature = "tui")]` gate on the `SetupOverlayState` re-export (the new
  login-gate import had displaced it, breaking `--no-default-features` /
  hardware-only / browser-native builds), and updated the setup-orchestration
  tests for the new `login` section (canonical order, section count, and the
  valid `setup <topic>` list). Also satisfied the strict clippy delta gate.

## [0.7.5-alpha] — 2026-07-08

### Added

- **`GET /readyz` readiness endpoint.** Returns 200 when every supervised
  component is healthy and 503 (with the offending component names) when any
  is in the `error` state, so a Kubernetes/compose readiness probe can pull a
  crash-looping instance out of rotation. `/health` is unchanged (liveness).

### Fixed

- **Agent-chat API metrics now reach `/metrics`.** `POST /api/v1/agent/chat`
  (sync and streaming) built its agent with a throwaway per-request observer,
  so its metrics were never scraped. It now uses the gateway's shared observer.

### Internal

- Added deterministic tests for the self-update integrity gates
  (`compute_sha256`, `verify_sha256`, `verify_installed_binary`).

## [0.7.4-alpha] — 2026-07-08

### Changed

- **The daemon now shuts down gracefully on `SIGTERM`, not just Ctrl+C.**
  `systemctl stop` / `launchctl stop` / a plain `kill` send `SIGTERM`, which
  the daemon previously took as an immediate terminate — skipping its cleanup
  and leaking auto-managed containers (e.g. SearXNG) plus a stale daemon
  sentinel that confused `profile use`/handoff. It now runs the full graceful
  path on either signal, and the generated systemd unit sets
  `KillSignal=SIGTERM` + `KillMode=mixed` + `TimeoutStopSec=30` to bound the
  stop.
- **The gateway drains in-flight HTTP requests on shutdown.** On stop, the
  gateway stops accepting new connections and lets in-flight requests (webhook
  processing, API calls, streaming chats) finish — bounded to 8s — instead of
  the connection being severed mid-request.

### Security

- Bumped `calamine` 0.30 → 0.36 (quick-xml → 0.41), removing the vulnerable
  parser (RUSTSEC-2026-0194/0195, DoS-class) from the `kb-office` xlsx path,
  and `crossbeam-epoch` → 0.9.20 (RUSTSEC-2026-0204).

## [0.7.3-alpha] — 2026-07-07

### Fixed

- **The web console self-heals a stale gateway token.** `ui start` reused the
  token remembered in `.env.local` without checking it still works; a token
  issued by a previous gateway instance (an update or restart that reset
  `paired_tokens`) was rejected with 401 on every request, so the console
  showed *"Gateway Offline"* until `.env.local` was cleared by hand. `ui start`
  now probes an authed endpoint with the stored token and, only on an explicit
  401/403, drops it and re-pairs via the on-demand pairing path — fresh
  installs, updates, gateway restarts, and switching between `rantaiclaw ui
  start` and wrapper launchers (e.g. Copilot's `copilot-web`) all recover with
  no manual steps. Transient probe failures keep the token (fail-safe), and a
  valid token is never re-paired.

## [0.7.2-alpha] — 2026-07-07

### Security

- **`GET /api/v1/config` no longer leaks per-provider API keys.** The endpoint
  cleared every other at-rest secret but missed `config.provider_api_keys` (a
  per-provider key map, decrypted in memory), so its "redacted" response
  returned every provider key in plaintext to any authenticated client — and
  into the web console's browser response. `provider_api_keys` is now redacted
  like the rest. Key *presence* is still available via `GET /api/v1/secrets`.

### Fixed

- **The web console reflects a provider (or any config) changed in the TUI
  without a daemon restart.** The gateway served `GET /api/v1/config` from the
  config it loaded at startup and never watched `config.toml`, so a TUI edit
  didn't reach the console until a restart. The gateway now hot-reloads its
  running config when `config.toml` changes (same decrypt pass as startup). The
  `config.toml` watcher moved from `tui/` to `config/` so both surfaces share it.
- **The web console now pairs against an already-running gateway.** `rantaiclaw
  ui start` only auto-paired when it spawned the gateway itself (reading the
  one-time code from its own log); against a running daemon it skipped pairing,
  wrote an empty token, and the console got 401 *"Gateway requires pairing…"* —
  the common fresh-install case. It now mints a short-lived on-demand `gateway`
  pairing code and exchanges it via `POST /pair` (which the gateway already
  honours from the store), so it pairs whether or not it started the gateway,
  and can re-pair after a lost `.env.local` without a restart. `require_pairing`
  stays authoritative.

## [0.7.1-alpha] — 2026-07-06

### Fixed

- **`uninstall` stops a running daemon before wiping its data.** A daemon bound
  to a profile rewrote its dir every few seconds, so `uninstall` looked like it
  did nothing — the profile reappeared immediately. It now reads each target
  profile's `.daemon_active` sentinel and signals live foreground daemons
  (SIGTERM→SIGKILL, with the PID confirmed to be a rantaiclaw daemon via
  `/proc/<pid>/cmdline` before any signal) before removing data; service-managed
  units are still torn down via `service uninstall`.
- **`uninstall --purge` removes a bootstrap-copied `~/.cargo/bin` binary.** A
  binary the installer *copied* into `~/.cargo/bin` was misclassified as a cargo
  install, so `--purge` refused it and advised `cargo uninstall rantaiclaw` —
  which fails with "did not match any packages". `classify` now confirms cargo
  actually records the binary (via `.crates2.json`/`.crates.toml`) before
  deferring; untracked binaries are removed directly. Genuine cargo installs
  still defer.
- **Shell-rc cleanup only touches the installer's own PATH block.** It matched
  any line containing "rantaiclaw" — missing the installer's real amendment
  (whose PATH export has no "rantaiclaw" in it) while clobbering the user's own
  aliases/config. It now comments out only the single PATH line directly beneath
  the `# Added by RantaiClaw installer` marker, and is idempotent.
- **`uninstall` now reports the still-installed binary + how to remove it**, so a
  data-only uninstall no longer reads as a no-op (the binary self-recreates a
  fresh `~/.rantaiclaw` on next launch).
- Fixed a test-only daemon-teardown fork bomb: under `cargo test`,
  `current_exe service uninstall` re-ran every test matching "uninstall", each
  spawning again. Guarded with `cfg!(test)`; production behaviour is unchanged.

## [0.7.0-alpha] — 2026-07-04

### Added

- **Configure the Knowledge Base from setup, onboard, and the gateway.** KB API
  keys (embedding + optional OCR/vision) now live in a `[knowledge]` config
  section, encrypted at rest like `api_key`. Set them via the `rantaiclaw setup
  knowledge` wizard section, the interactive first-run wizard's Integrations
  step (so bare `rantaiclaw setup` / `onboard` offers KB), or the gateway
  `GET`/`PUT /api/v1/config/knowledge` endpoints (presence-only responses, keys
  never returned). Env `KB_EMBEDDING_API_KEY` / `KB_EXTRACT_VISION_API_KEY`
  still override config at load; `OPENROUTER_API_KEY` remains the final
  fallback. Previously KB keys were environment-variable-only. Schema bumped to
  v10 (additive). A missing key now surfaces a clear `kb_not_configured` message
  instead of a raw failure.

### Fixed

- `reload_config` now decrypts the `[knowledge]` keys (like `Config::load_or_init`),
  so a wizard/`setup knowledge` run leaves the running agent with usable KB
  credentials instead of a raw encrypted blob until restart.

## [0.6.99-alpha] — 2026-07-03

### Fixed

- **Setup banner now shows the RantaiClaw wordmark.** The `rantaiclaw onboard`
  quick-setup and interactive wizard rendered a stale ASCII wordmark; the banner
  now displays RANTAICLAW, sourced from the shared onboarding banner asset
  (borders and tagline unchanged).
- **Firmware sketch headers rebranded to RantaiClaw.** The Arduino Uno and Uno-Q
  bridge sketch header comments now read RantaiClaw (comments only; no functional
  change).

## [0.6.98-alpha] — 2026-07-01

### Added

- **Manage a Telegram channel from the web console.** `POST /api/v1/channels/telegram`
  now fully manages Telegram rather than only connecting experimentally:
  `bot_token` is optional, so you can update `allowed_users` without re-entering
  it; connect / update / disconnect trigger a managed-daemon reload so the change
  applies without a manual restart; and the bot token is now **encrypted at rest**
  in `config.toml`, like `api_key`. The console's Channels panel gains a full
  Telegram card (connect, editable allowlist, disconnect) and lists the remaining
  channels as "under development". (#121)

## [0.6.97-alpha] — 2026-06-30

### Fixed

- **Re-extraction now refreshes entity confidence; hard delete cleans up the
  graph.** `upsert_entity` used `ON CONFLICT(canonical_key) DO NOTHING`, so a
  re-extract (e.g. after the confidence-prompt fix) could never lift a stale
  value — cross-document entities created by an older binary stayed at 0%
  because they are never garbage-collected. It now does
  `DO UPDATE SET confidence = max(confidence, excluded.confidence)`, keeping
  first-seen identity but lifting confidence to the highest across mentions.
  Separately, a **hard** `delete_document` now clears the document's
  `entity_mention` / `entity_relation` rows and GCs orphaned entities in the
  same transaction (previously it left them behind); **soft** delete still
  preserves intelligence since the document is recoverable. Re-extract after
  upgrading to refresh existing confidences. (#119)

## [0.6.96-alpha] — 2026-06-30

### Fixed

- **`rantaiclaw ui install` no longer aborts on a dirty managed checkout.** The
  console install prefers `bun`, and `bun install` rewrites the tracked
  `bun.lock` on every run, leaving `~/.rantaiclaw/ui` dirty; a bare
  `git pull --ff-only` then failed — and a user's global `pull.rebase = true`
  turned `--ff-only` into a rebase that aborts with "you have unstaged changes".
  The update path now discards local churn (`git checkout -- .`) and pins
  `pull.rebase=false` before the fast-forward, since the checkout is
  tool-managed (not for hand edits). Still `--ff-only`, so genuinely diverged
  history errors loudly. (#117)

## [0.6.95-alpha] — 2026-06-30

### Added

- **KB GraphRAG — graph-augmented retrieval (off by default).** The SP-2
  knowledge graph now improves answers, not just visualisations. When
  `KB_GRAPHRAG_ENABLED=true`, retrieval matches query terms to graph entities
  (case-insensitive name match, ≥3 chars — no LLM), expands one hop along
  relations (capped by `KB_GRAPHRAG_MAX_NEIGHBORS`, default `20`), and feeds the
  chunks that mention those entities into the existing **RRF fusion** as a third
  ranked list alongside the vector and BM25 arms. Graph candidates never replace
  the other arms, and a chunk already found by vector/BM25 keeps its score and
  metadata. The handle is attached at both retrieval build sites — the CLI
  `kb search` path (which the agent shells out to) and the `POST /api/v1/kb/search`
  HTTP endpoint — so enabling the flag improves chat answers with no other change.
  New `IntelligenceStore::graph_expand_chunks`. Fail-soft: a graph error degrades
  to plain vector+BM25 retrieval. When disabled, retrieval is bit-for-bit
  unchanged. Env-only config, no schema drift. (#115)

### Fixed

- **Document Intelligence confidence no longer collapses to 0.** The extractor
  prompt's structural example used `"confidence":0.0`, which the model echoed
  back verbatim — every entity/relation surfaced as 0% in the graph UI. The
  prompt now uses realistic non-zero examples and an explicit "never 0"
  instruction, and parsed confidences are sanitised (non-positive/NaN → `0.5`,
  clamped to `(0, 1]`) so a single misbehaving response can never resurface as
  0%. Re-extract existing documents after upgrading to refill their confidence.
  (#114)

## [0.6.94-alpha] — 2026-06-30

### Added

- **KB cross-document Document Intelligence (off by default).** A new
  `src/kb/intelligence/` subsystem extracts entities + relations from ingested
  documents (one LLM call per chunk, fail-soft, plus a pure-Rust regex pass for
  emails/URLs) and resolves the *same* entity across documents into a single
  global node by canonical key — a real cross-document knowledge graph, beyond
  the per-document scoping of the TS parent. Entities, mentions and relations are
  stored in three new sqlite tables (additive `kb.db` migration, schema_version
  1→2) behind a focused `IntelligenceStore` trait. New endpoints
  `GET /api/v1/kb/documents/{id}/intelligence`, `GET /api/v1/kb/graph`,
  `POST /api/v1/kb/documents/{id}/re-extract`, and CLI `kb intelligence` /
  `kb graph` (TOON). When `KB_INTELLIGENCE_ENABLED=true`, extraction runs as a
  fire-and-forget task at ingest, so ingest latency and reliability are
  unaffected. Configured via env only — `KB_INTELLIGENCE_ENABLED` (default
  `false`), `KB_INTELLIGENCE_MODEL` (default `openai/gpt-4.1-nano`),
  `KB_INTELLIGENCE_RESOLUTION` (default `exact`), `KB_GRAPH_MAX_NODES` (default
  `200`) — so the config schema fingerprint is unchanged. Graph-aware retrieval
  (GraphRAG) and embedding-based fuzzy resolution are deferred. The web console
  ships a Knowledge Graph explorer + per-document intelligence drawer in the
  separate `claw-ui` repo.

## [0.6.93-alpha] — 2026-06-29

### Fixed

- **WhatsApp owner is recognized over LID.** The inbound WhatsApp sender was the
  opaque LID (e.g. `+207550217756908`), never the real phone number, so it never
  matched `approval_owners` — the operator was silently treated as a guest and
  every owner-only feature (cron, permissions, owner commands) was unavailable,
  surfacing as empty/"no final answer" replies. The sender is now resolved
  LID→phone-number via wa-rs's `lid_pn_cache` (the same mapping the reply-target
  fix uses), so owner and allowlist matching run on the real number. Unmapped
  LIDs keep the prior unverifiable-allowlist behavior. You can now also set your
  real number in `allowed_numbers` instead of `*`.

## [0.6.92-alpha] — 2026-06-29

### Added

- **Channel config applies immediately.** Finishing WhatsApp setup now
  (re)starts the daemon automatically, and `rantaiclaw service start` restarts an
  already-running service instead of a silent no-op — so a channel/config change
  takes effect without a manual restart. New `service::apply_channel_config`
  (restart if installed, else install + start; quiet so it is safe in the TUI
  setup overlay).

### Fixed

- **One process per channel (single-runner).** A TUI now defers channel startup
  to a live daemon (via the `.daemon_active` sentinel), and every channel
  listener holds an advisory per-channel lock. Prevents two processes (daemon +
  TUI) from running the same channel — the cause of duplicate/contradictory
  WhatsApp replies, `Telegram getUpdates 409 Conflict` flapping, and gateway
  `:3000` "address already in use" spam.
- **Replies are answer-only.** The user-facing message never contains the
  internal `[Used tools: …]` annotation (kept in history) and is never empty —
  a graceful fallback is sent when the model ends a turn after tool calls with
  no final text.

## [0.6.91-alpha] — 2026-06-29

### Fixed

- **WhatsApp Web now answers LID-addressed chats.** WhatsApp delivers many
  direct chats via a privacy LID (`<id>@lid`, not a phone number); replies were
  sent to the bare LID JID, which lands in a hidden thread the recipient never
  sees — the bot appeared to "type but never reply". Replies and the typing
  indicator now resolve the LID to the phone-number thread via wa-rs's learned
  LID↔PN mapping, falling back to the original JID for groups and unmapped LIDs.

## [0.6.90-alpha] — 2026-06-26

### Fixed

- **KB design/scan-heavy PDFs now extract via OCR.** A port regression
  (`UnpdfExtractor` returned `pages: None`) collapsed the per-page sufficiency
  heuristic, so image-layout PDFs (brochures, scans) were accepted with thin
  text and never routed to OCR — they ingested as semantically-thin documents
  the agent could not read. Restored real page counts and added a
  text/file-size density guard so large low-text PDFs route to the vision-LLM
  extractor. Vision OCR now also falls back to the embedding API key when its
  own key is unset.
- **KB retrieval surfaces more documents per query.** A single answer could
  cluster in a few documents; retrieval now fetches a wider candidate pool and
  caps chunks per document so multi-document questions span more sources.
- **Ingest no longer leaves orphan 0-chunk documents** — the document row is
  rolled back if chunk storage fails.

### Added

- **Reliable KB enumeration.** The retrieval context now prepends the full
  document inventory, so "what's in this knowledge base?" lists every document
  regardless of which chunks were retrieved.
- **Ingest observability.** Extraction quality (chars / pages / low-text
  density) is logged and returned in the ingest response so poor extractions
  are visible instead of silent.

### Security

- Bumped `lopdf` 0.34/0.38 → 0.42.0 ([RUSTSEC-2026-0187], PDF-parser
  stack-overflow DoS on crafted input — the KB parses untrusted uploaded PDFs)
  and `quinn-proto` → 0.11.15 ([RUSTSEC-2026-0185], remote memory exhaustion).

[RUSTSEC-2026-0187]: https://rustsec.org/advisories/RUSTSEC-2026-0187
[RUSTSEC-2026-0185]: https://rustsec.org/advisories/RUSTSEC-2026-0185

## [0.6.89-alpha] — 2026-06-23

### Changed

- **Easy-mode defaults — RantaiClaw is now useful out of the box (config schema v9).**
  Fresh installs ship with local capability tools **enabled** instead of
  deny-by-default, so the agent can search the web and fetch URLs without an
  operator editing config first:
  - `[web_search] enabled = true`
  - `[browser] enabled = true`
  - `[http_request] enabled = true`, `allowed_domains = ["*"]` (new allow-all
    wildcard), `max_response_size = 5 MiB`, `timeout_secs = 20`
  - `[autonomy] block_high_risk_commands = false` (e.g. `curl`/`wget` run; they
    still pass the normal allowlist/approval path)

  **Unchanged (secure at the exposure boundary):** autonomy `level` stays
  `Supervised`; gateway pairing, localhost bind, `allow_public_bind = false`,
  and rate limits are untouched — exposing the agent to the network is still
  opt-in. **Existing configs are not modified**: the v8→v9 migration preserves
  any values you set explicitly; only omitted keys pick up the new defaults.
  The engineering protocol (`CLAUDE.md` §3.6) was rewritten to match: usable by
  default for local capability, deny-by-default only at the exposure boundary.

## [0.6.88-alpha] — 2026-06-23

### Fixed

- **Channel conversations now survive a daemon restart.** Per-sender
  conversation history (user + assistant turns, keyed `channel_sender`) was
  held only in memory and rebuilt empty on every boot, so restarting the
  channels daemon wiped every live thread (e.g. Telegram "forgot" the
  conversation). History is now persisted write-through to a `channel_history`
  table in the existing `brain.db` and reloaded at startup, so threads resume
  exactly where they left off across restarts. Enabled automatically when the
  memory backend is `sqlite`; markdown/none backends keep the prior in-memory
  behavior. Persistence failures degrade gracefully (log + in-memory only) and
  never block message handling; stored history is bounded by the existing
  history cap. A dedicated `ChannelHistoryStore` opens its own WAL connection
  with `busy_timeout` so it coexists with the memory backend's connection.

## [0.6.87-alpha] — 2026-06-23

### Fixed

- **Autonomy level now hot-reloads on running channels — no daemon restart.**
  Switching the approval preset (`rantaiclaw autonomy off`/`smart`/`strict`/…)
  previously only took effect for a freshly-started `channels run`/daemon: the
  per-message config reload synced the command *allowlist* but never the
  autonomy *level*, so e.g. `autonomy off` left the live Telegram daemon still
  enforcing the old `Supervised` gate until restart. The level is now shared
  via an interior `Arc<RwLock>` (mirroring `runtime_allowlist`) and re-applied
  on each config-file change, so all channel surfaces pick it up at the next
  message. Reads go through `SecurityPolicy::effective_autonomy()`; the channel
  reload calls `set_autonomy()`. (Command allowlist, approval owners, and the
  guest gate already hot-reloaded; `forbidden_paths` and the medium/high-risk
  approval flags still require a restart by design — they narrow the security
  boundary and are applied at boot only.)

## [0.6.86-alpha] — 2026-06-23

### Added

- **Native MiniMax embedding provider (`embo-01`) for semantic memory.** Set
  `[memory] embedding_provider = "minimax"` (with `embedding_model = "embo-01"`,
  `embedding_dimensions = 1536`) to enable vector recall using MiniMax. The
  embedding API key reuses the main MiniMax provider key — no second credential
  to enter. Uses MiniMax's native request format (`texts` + `type: "db"`) and
  response envelope (`vectors` + `base_resp`), so non-zero `base_resp.status_code`
  surfaces as an explicit error. Defaults to the global base
  `https://api.minimax.io/v1`; override with `MINIMAX_EMBED_BASE_URL` (e.g. the
  CN base `https://api.minimaxi.com/v1`). A `GroupId` is optional and only sent
  when `MINIMAX_GROUP_ID` is set. Verified live against the global endpoint.

## [0.6.85-alpha] — 2026-06-23

### Fixed

- **Telegram permission setup no longer silently fails.** `approval_owners`
  matching now strips a leading `@` the same way the `allowed_users` gate does,
  so a hand-written `approval_owners = ["@dramnerf"]` actually authorizes sender
  `dramnerf` (it previously did a raw compare and silently denied, leaving the
  operator unable to approve anything — the bot looked dead). Matching stays
  case-sensitive, identical to `allowed_users`, so the two gates never disagree.
- **Telegram config error messages named the wrong section.** "Missing
  `[channels.telegram]`" / "check `[channels.telegram]`" now correctly say
  `[channels_config.telegram]` — following the old text created an ignored
  section and left the bot unconfigured.
- **Config file is now written `0600`.** `Config::save()` restricts the file to
  the owner before publishing it (it carries bot tokens / API keys); previously
  the daemon only *warned* that the on-disk config was world-readable.
- **Corrected inaccurate `[autonomy]`/`[agent]` documentation.** The
  `autonomy.level` doc said `read_only` (mistyping it errors with "unknown
  variant"); it now says `readonly`. Stale `Default:` annotations were fixed
  (`max_tool_iterations` 10→25, `max_actions_per_hour` 100→200), and
  `max_cost_per_day_cents` is now documented as tracked-for-reporting-only — it
  is not enforced as a hard stop in the agent loop.

### Added

- **`rantaiclaw channel unbind-telegram <identity>`.** Removes a username,
  numeric id, or the `*` wildcard from the Telegram allowlist — so you can lock
  an open (`["*"]`) allowlist down to explicit entries without hand-editing
  `config.toml`. Warns when the removal empties the allowlist.
- **Actionable remediation in blocked / rate-limited / path-policy errors.**
  When a tool is blocked, rate-limited, denied on a channel, or hits a
  path-policy wall, the error now names the concrete knob to fix it
  (`rantaiclaw autonomy full` / `[autonomy].allowed_commands` /
  `[autonomy].max_actions_per_hour` / `[channels_config].approval_owners` /
  `autonomous_tools` / the workspace + `forbidden_paths` policy) instead of
  dead-ending. Applied across the shell, file, pdf, cron, glob, schedule, and
  task tools.

## [0.6.84-alpha] — 2026-06-19

### Fixed

- **In-chat approvals no longer get stuck.** Approving a gated tool/command over
  a channel now accepts forgiving replies — a bare `/approve`, `approve`, `yes`,
  `y`, `ok` (or `/deny`, `no`) resolves the single pending request, and naming
  the command resolves the one pending tool — instead of requiring the exact
  `/approve <tool>` / `/allow <basename>` token, which silently hung to the
  5-minute auto-deny. With multiple requests pending, the bot lists them and asks
  you to pick one. Owner-authority is unchanged (only owners approve; deny is
  honored from anyone).

### Added

- **Live config reload for the channel runtime — no restart.** `rantaiclaw
  channels run` now hot-reloads owners (`approval_owners`), the guest capability
  ceiling (`guest_allowed_tools`/`guest_allowed_commands`), and the owner command
  allowlist (`autonomy.allowed_commands`) when `config.toml` changes — CLI / TUI
  `/permissions` / chat edits apply on the next message (~instantly), reusing the
  existing per-message config-stamp reload. (Removing a command from the allowlist
  still takes effect on restart — the live sync only widens.)
- **Manage the owner command allowlist from the permissions surface.** A new
  `allow-command` target on `rantaiclaw permissions`, the `/permissions` TUI
  command, and the owner-only `manage_permissions` chat tool edits
  `autonomy.allowed_commands` — the command BASENAMES an owner may run without an
  approval prompt (e.g. `permissions add allow-command kubectl`, or ask the bot
  "let me run kubectl"). Basenames here, not globs — globs are the guest
  `command` list.

## [0.6.83-alpha] — 2026-06-19

### Changed

- **Raised default limits that were cutting chats off mid-answer.** These are
  the values applied to configs that don't set them explicitly (existing configs
  with explicit values are unaffected):
  - `[autonomy] max_actions_per_hour`: `20` → `200` (hourly tool-call budget —
    the old default was exhausted quickly, surfacing as "Rate limit exceeded"
    mid-turn).
  - `[agent] max_tool_iterations`: `25` → `50` (per-turn tool-loop cap — long
    multi-tool tasks no longer stop early with a "reached maximum tool calls"
    message).
  - `[channels_config] message_timeout_secs`: `300` → `600` (per-turn channel
    budget; still scales up to 4x with tool-loop depth).
  - `[reliability] provider_retries`: `2` → `3` (a transient provider/network
    blip is less likely to fail the whole turn).

  Security-by-default is unchanged: approval gating (`autonomous_tools=false`,
  empty `approval_owners`), `require_approval_for_medium_risk`, and the shell
  allowlist keep their conservative defaults.

## [0.6.82-alpha] — 2026-06-18

Universal, on-demand pairing codes: mint a fresh code without restarting the
daemon, and self-onboard via `/bind` / `/claim` on every multi-user channel.

### Added

- **On-demand pairing codes (no daemon restart).** `rantaiclaw channels pair
  [--channel <name>] [--ttl <min>] [--max-uses <n>] [--no-owner]` mints a
  time-windowed, multi-claim code into a shared on-disk store; a running daemon
  picks it up on the next `/bind`/`/claim` with no restart. Also mintable by an
  owner from chat (owner-only `issue_pairing_code` tool) and from the TUI
  (`/pair`).
- **Universal `/bind` + `/claim`.** Self-onboarding now works on Telegram,
  Discord, Slack, Mattermost, Matrix, Signal, WhatsApp (Cloud + Web), IRC, Lark,
  DingTalk, QQ, Linq, Nextcloud Talk, and iMessage. `/bind <code>` grants chat
  access; `/claim <code>` also makes the sender an approval owner. Each channel
  keys on its native identity (numeric id / username / phone / contact) and
  appends to that channel's allowlist + `approval_owners`, effective immediately
  (no restart). Multiple owners can claim one code within its TTL window.
- **Gateway pairing on demand.** `--channel gateway` mints a code the gateway
  `POST /pair` accepts in addition to its startup code — add an API/console
  client without restarting the gateway.

### Security

- Pairing codes are surface-scoped (a code for one channel can't claim on
  another), SHA-256-hashed at rest in a `0600` store, and bounded by TTL +
  max-uses. `issue_pairing_code` is owner-only (`GuestGate::OWNER_ONLY_TOOLS`),
  so guests can't mint codes. No `config.toml` schema change.

## [0.6.81-alpha] — 2026-06-18

### Fixed

- **Changing a provider's API key in the console no longer 401s the other
  provider.** There was a single shared `api_key` (the active provider's key);
  switching the active provider in the console kept the old key, so e.g. an
  OpenAI request was sent with the MiniMax key → `401 invalid_api_key` ("rig
  openai completion failed"). Resolution also short-circuited on any non-empty
  key without consulting the provider's env var.

### Added

- **Per-provider API key store** (`provider_api_keys`, encrypted at rest like
  `api_key`; config schema v5→v6, additive). The console now saves each
  provider's key separately; switching the active provider carries that
  provider's key (and preserves the previous one). Credential resolution is now
  provider-aware (`Config::resolve_key_for_provider`): per-provider key →
  top-level `api_key` only for the active provider → provider-specific env var.
  Existing single-provider configs are unaffected.

## [0.6.80-alpha] — 2026-06-18

### Fixed

- **OpenAI: removed phantom model ids that 404'd.** The catalog pointed the
  `openai-codex` provider default at `gpt-5.5-codex` and listed `gpt-5.5-codex`
  and a bare `gpt-5.3` under `openai` — none of which exist on the OpenAI API
  (verified against `/v1/models` with a live key). Replaced with real ids:
  `gpt-5.3-codex` (newest codex that actually exists) is now the `openai-codex`
  default and recommended entry, and `gpt-5.4` replaces the bogus entries in the
  `openai` list. Added regression tests asserting the phantom ids never reappear.
  (The phantom `gpt-5.5-codex` predated the recent model refreshes — it was
  introduced in #45.)

## [0.6.79-alpha] — 2026-06-18

### Added

New flagship models across providers added to the curated catalog (setup wizard,
`/model` picker, provisioner). Model IDs were sourced from the `rig-core` model
constants where available and cross-checked against provider docs otherwise; the
providers below have no credentials in this environment, so IDs could not be
live-API-tested (unlike MiniMax-M3 in 0.6.78):

- **Anthropic**: `claude-opus-4-8` (rig-verified). Default stays `claude-sonnet-4-6`.
- **DeepSeek**: `deepseek-v4-pro` (new default) + `deepseek-v4-flash` (rig-verified).
- **Qwen**: `qwen3.7-max` + `qwen3.7-plus` (new default).
- **GLM / Z.ai**: `glm-5.2` (new default).
- **Moonshot**: `kimi-k2.7-code`. Default stays `kimi-k2.6`.

OpenAI (gpt-5.5), xAI (grok-4.1), Mistral, and Cohere were already current. GPT-5.6
(unreleased) and Claude Fable 5 (suspended) were intentionally excluded.

## [0.6.78-alpha] — 2026-06-18

### Added

- **MiniMax M3** is now the recommended MiniMax model. Added `MiniMax-M3` to the
  curated model catalog (setup wizard, `/model` picker, provisioner) and made it
  the default for the `minimax` provider, replacing `MiniMax-M2.7` (now listed as
  "previous flagship"). The ID was verified live against the MiniMax API; a
  `MiniMax-M3-highspeed` variant was checked and intentionally **not** added
  because the API rejects it (does not exist yet).

## [0.6.77-alpha] — 2026-06-18

Agent-authored skills: tell the bot "make me a skill that does X" and it
scaffolds a ready-to-use skill for you.

### Added

- **`author_skill` tool** — the write-side counterpart to the read/install
  skill tools. The agent creates a brand-new local skill from a plain-language
  request and writes a loader-valid `SKILL.md` into the active profile, where
  it loads on the next turn. Only `name` + `description` are required; the tool
  fills in sensible default instructions when none are given, so even a minimal
  call yields a complete, well-structured skill. Slugs are sanitized to a
  filesystem-safe form (no path traversal), an existing skill is never
  overwritten without `overwrite: true`, and the tool is approval-gated by name
  like `skills_install`.

## [0.6.76-alpha] — 2026-06-18

### Changed

- **Knowledge Base is now in the default build.** `kb` (sqlite-vec vector store
  - PDF/markdown/image ingestion) moved into the default feature set, so a
  classic install/build ships the `rantaiclaw kb` command (search / ingest /
  list / get / delete / drift / re-embed) without `--features kb`. Verified to
  cross-compile on all six release targets. Costs ~5MB of binary size (≈31MB);
  the release binary-size safeguard was raised one tier (30→35MB, advisory
  25→30MB) per the documented floor-history policy.

## [0.6.75-alpha] — 2026-06-17

Per-role channel permissions: owners get the full toolset; everyone else who
can chat is a "guest" under a configurable capability ceiling. Applies to every
multi-user channel, configurable via CLI, TUI, the onboarding wizard, or by
asking the bot in chat (owners only).

### Added

- **Guest capability ceiling** (`[channels_config] guest_allowed_tools` /
  `guest_allowed_commands`) — non-owner turns may use skills + read-only tools
  plus any allowlisted tools, and (for `shell`) only allowlisted command globs
  (e.g. `kubectl get *`). Out-of-ceiling calls are denied outright — never
  escalated to an owner — and the ceiling applies regardless of
  `autonomous_tools`. Enforced in the shared agent loop (`GuestGate`) on every
  polling channel and gateway/webhook channel; owners and the CLI/console
  operator are unrestricted. Config schema v4 → v5 (additive migration).
- **`rantaiclaw permissions`** CLI — `show`, `add`/`remove <owner|tool|command>
  <value>`; persists and reloads a managed daemon.
- **`/permissions`** TUI command (aliases `/perms`, `/owners`) — show or
  add/remove; the running runtime reloads on save.
- **Onboarding wizard** prompts for owners + the guest ceiling after a
  multi-user channel is configured.
- **`manage_permissions`** owner-only tool + bundled `owner-permissions` skill —
  owners can set ownership and the guest ceiling by asking the bot in chat.

### Security

- `manage_permissions` is hard-gated: `GuestGate::OWNER_ONLY_TOOLS` always denies
  it (and `delegate`/`ssh`/`pty`) for non-owners, regardless of the guest
  allowlist; refuses to remove the last owner from chat; serializes its writes.
- Guest shell commands reject all `$` (command substitution, `$VAR` env
  exfiltration, `$'…'` ANSI-C injection) and chaining/redirect/subshell/tab
  metacharacters before glob matching.

## [0.6.74-alpha] — 2026-06-14

Unified agent runtime: the TUI, CLI, channels, and gateway/console now share
one prompt builder and one agentic loop, with a single owner-gated approval
model across surfaces.

### Added

- **Unified approval model** — pluggable `ApprovalBackend` with all four
  surfaces wired: CLI prompt, auto-deny, **in-chat owner `/approve`** for
  polling channels (`ChatRelayApprovalBackend`), and an **in-browser modal**
  for the console SSE chat (`WebModalApprovalBackend` + `POST /api/v1/approvals/{id}`).
- **Owner-authority gate** (`can_approve` / `[channels_config] approval_owners`)
  — the requester is not automatically allowed to approve; secure-by-default
  (no owner ⇒ approval-required tools auto-deny).
- `PUT /api/v1/personality` now accepts the full persona (name/role/tone/avoid),
  not just the preset — enabling live persona switching from a console.
- Layered, conversation-scoped memory (`recall_layered` + `ConversationKey`).

### Changed

- Collapsed the two agent loops into one `run_structured_loop`
  (`ConversationMessage` + `ToolDispatcher`); channels/gateway/CLI/delegate use
  a thin adapter, behavior-preserving.
- Channel system prompts run through the same `SystemPromptBuilder` as the TUI,
  with surface-accurate Safety/preset text (owner approval, not the TUI's Y/N/A).
- Strict preset shell-filter parity applied across CLI, gateway, and channels.

## [0.6.40-alpha] — 2026-05-14

Approval policy preset rename: drop the `L1` / `L2` / `L3` / `L4`
prefixes and use the verbal labels directly (`Manual` / `Smart` /
`Strict` / `Off`). The `L1`–`L4` naming implied a hierarchy that did
not exist — `L4 — Off` reads counter-intuitive next to `L1 — Manual`,
and three of the four presets all map to the same runtime
`supervised` enum value. The new labels carry the meaning instead.

### Changed

- `PolicyPreset` enum variants renamed: `L1Manual` → `Manual`,
  `L2Smart` → `Smart`, `L3Strict` → `Strict`, `L4Off` → `Off`.
- On-disk preset identifiers changed: `preset = "L1"` … `"L4"` are now
  written as `preset = "manual"` … `"off"`.
- Preset bundle files renamed under `src/approval/presets/`:
  `policy_l1.toml` → `policy_manual.toml`, `policy_l2.toml` →
  `policy_smart.toml`, `policy_l3.toml` → `policy_strict.toml`,
  `policy_l4.toml` → `policy_off.toml`.
- Setup wizard dropped the `L1 —` / `L2 —` / … prefix; menu now reads
  `Manual — prompt for every tool call`, etc.
- `Off` preset (formerly `L4`) warning text updated to use the new
  label.
- Pillar docs (`docs/pillars/{1-setup,3-tools-approvals}.md`) and
  README autonomy section updated to use the verbal preset names.

### Compatibility

- `PolicyPreset::from_str_ci` continues to accept the legacy
  `L1`/`L2`/`L3`/`L4` ids so existing `<profile>/policy/autonomy.toml`
  files written by pre-v0.6.40 releases still load without
  hand-editing.
- The setup wizard rewrites the file with the new label on next
  `setup approvals --force`.

## [0.6.8-alpha] — 2026-05-07

UI consistency cut driven by the v0.6.7 tester recommendation: *"Change
the shitty on chat ui or infos to proper tui comp ui."* Seven info
commands now open dedicated TUI panels instead of dumping `System:`
chat blobs. Three picker/wizard polish fixes. One alias dropped.

### Added

- **`InfoPanel` widget** at `src/tui/widgets/info_panel.rs` — bordered
  modal matching the `list_picker` visual language: sky-bold title,
  optional subtitle, sectioned typed rows (`KeyValue` / `Status` / `Bullet`
  / `InlineList` / `Plain` / `Spacer`), scrollable when content overflows,
  Esc closes, ↑/↓/PgUp/PgDn scroll. Brand colors stay in sync with
  `list_picker` and `setup_overlay` so the surfaces feel like one app.
- New `CommandResult::OpenInfoPanel(InfoPanel)` variant; `TuiApp.info_panel`
  field; render integration in both inline and fullscreen paths;
  alt-screen toggle picks up the panel.

### Changed

- **`/channels`** — text-blob → InfoPanel. Sections: Always available /
  Runtime (auto-start state) / Configured (per-channel status with the
  same icon-vocabulary as `/doctor`) / Not configured (compact comma-
  list) / Logs.
- **`/config`** — text-blob → InfoPanel. Sections: Runtime / Persisted
  with pointer at `~/.rantaiclaw/profiles/<active>/config.toml`.
- **`/doctor`** — text-blob → InfoPanel + content expansion. Was
  3 trivial checks (session store, model, TUI); now adds Channels
  (auto-start state + each configured channel), Skills (count loaded),
  Workspace (`~/.rantaiclaw/`, `profiles/`).
- **`/insights`** — text-blob → InfoPanel. Sections: Sessions (total +
  current age) / Messages (total + current + per-session avg) / Tokens
  (this session).
- **`/status`** — text-blob → InfoPanel. Sections: Agent / Session.
- **`/usage`** — text-blob → InfoPanel. Sections: Tokens / Model
  (active + context window).
- **`/skill`** (no args) — text-blob → InfoPanel listing all loaded
  skills with descriptions; usage hint section. `/skill <name>` opens
  a per-skill detail panel.

### Polish

- **First-run wizard welcome footer**: "skip any step with Esc" → "Esc
  to cancel". Esc on Welcome quits the wizard (there's nothing to skip
  yet); the wording was misleading. Mid-step screens still say "skip"
  which is correct semantics there.
- **List picker cross-page navigation**: pressing ↓ at the last item
  of a page now advances to the first item of the next page (and
  symmetric for ↑ at the first item of a non-first page). Pre-v0.6.8
  ↓ wrapped to row 1 of the same page, leaving testers stuck on
  page 1 of 3 in the ClawHub picker without realizing PgDn was
  required to advance.
- **`/personality` picker** now opens on the actual current preset and
  marks that row with `· current` in the secondary line. Pre-v0.6.8
  the picker hardcoded `Some("default")` as the preselect, ignoring
  whatever was actually saved in `<profile>/persona/persona.toml`.

### Removed

- **`/platforms` alias** — was a v0.6.4 alias for `/channels` for
  muscle memory, but tester feedback flagged the duplicate output as
  noise. The single canonical command is `/channels`.

### Compatibility

- No on-disk-state changes. No new deps.
- `CommandResult::OpenInfoPanel(...)` is additive; existing callers
  using `Message(...)` continue to render as inline chat lines.

## [0.6.7-alpha] — 2026-05-07

Two TUI fixes from v0.6.6-alpha tester feedback. One UX gap deferred
(ClawHub picker default selection) for v0.6.8.

### Fixed

- **Channel events leak into the local TUI scrollback** — every incoming
  channel message ("[telegram] from @user: ..."), the "Processing
  message..." progress line, every reply ("Reply (4208ms): ..."), and
  delivery failures were `println!`/`eprintln!` to stdout. In TUI mode
  stdout is the alt-screen, so the channel chatter corrupted the
  rendering and exposed Telegram conversations the local user wasn't
  meant to see. v0.6.7 routes all four through `tracing::info!` /
  `tracing::error!` instead. Channel activity is now visible only in
  `~/.rantaiclaw/logs/tui-YYYY-MM-DD.log`. Daemon-mode operators who
  relied on stdout for live message tracing should now `RUST_LOG=info`
  - tail the log file. (`src/channels/mod.rs` lines ~1324, ~1374,
  ~1563, ~1589.)

### Added

- **Restart-needed cue when channels are added/removed mid-session** —
  `reload_config` now compares channel count before vs after and pushes
  a `⚠` system message into chat scrollback if it changed. Tester report
  was "Telegram works only after restarting `rantaiclaw`" — true, and
  the cue makes the requirement visible. Auto-restart of the
  `start_channels` task is the v0.6.8 follow-up; doing it cleanly needs
  `start_channels` to accept a cancellation token to avoid orphaning
  supervised listener tasks.

### Deferred

- ClawHub picker installs 0 skills despite "✓ Installed from ClawHub"
  banner. Picker likely defaults to nothing-selected; user pressed
  Enter without picking. Fix is a UX adjustment in `src/onboard/section/skills.rs`
  — either default-check top-3 skills or warn on empty selection. Will
  land in v0.6.8.

### Compatibility

- No on-disk-state changes. No new deps.

## [0.6.6-alpha] — 2026-05-07

Diagnostic upgrade for the channel auto-start path. Tester reported v0.6.5
showed "polling" for Telegram in `/channels` but the bot still didn't
reply — meaning the dispatch happened but `start_channels` either errored
mid-build or the listener silently failed. Pre-v0.6.6 had no way for the
user to see what went wrong; the warn was logged to a file the user
didn't know to check.

### Added

- `src/channels/auto_start_state.rs` — global Mutex<AutoStartState> with
  variants `NotDispatched`, `Starting`, `Terminated`, `Failed{message}`.
  The TUI auto-start callback marks the state through the spawn lifecycle.
- `/channels` now reads the snapshot and shows one of:
  - `running` — start_channels is past the build phase and likely in the
    dispatch loop
  - `starting…` — within the first 5 seconds of startup
  - `FAILED — see error below` + the formatted error chain
  - `stopped (dispatch loop exited)`
  - `configured · not started in this process`
- Footer hint at the bottom of `/channels` always points at
  `~/.rantaiclaw/logs/tui-YYYY-MM-DD.log` for full provenance.

### Fixed

- `/channels` no longer reports `polling` when the spawn task errored.
  Tester report: "Telegram still not working even though it reports to
  polling." Status was misleading; this gives an honest answer.

### Compatibility

- No on-disk-state changes. No new deps.

## [0.6.5-alpha] — 2026-05-07

Build-pipeline fix. v0.6.3-alpha and v0.6.4-alpha binaries reported their
version as `0.6.2-alpha` because Swatinem/rust-cache was restoring a
target/ from a previous v0.6.2-alpha build, and cargo's incremental
compilation didn't re-emit `main.rs` with the new `CARGO_PKG_VERSION`
even though Cargo.toml had been bumped. The binaries were otherwise
identical functionally — they had all the v0.6.3 + v0.6.4 fixes — but
the version string was wrong, which testers flagged as confusing.

### Fixed

- **Wrong `--version` output on alpha builds** — `pub-release.yml` now
  runs `cargo clean -p rantaiclaw --target <target>` between the cache
  restore step and the build step. This invalidates only the
  `rantaiclaw` package's incremental-compilation fingerprint while
  leaving dependency builds cached, so `env!("CARGO_PKG_VERSION")`
  re-expands fresh against the current `Cargo.toml`. Build-time impact:
  ~30-60 sec extra on cache-warm runs (the rantaiclaw crate recompiles
  from scratch instead of incrementally). Negligible on cache-cold
  runs. (`.github/workflows/pub-release.yml`.)

### Compatibility

- **No source code changes.** This is a CI-only fix. The shipped binary
  is functionally identical to v0.6.4-alpha; only the `--version` output
  is corrected. If you trust your v0.6.4-alpha build is doing the right
  thing functionally (e.g. Telegram replies), it's the same code.

## [0.6.4-alpha] — 2026-05-07

Follow-up to v0.6.3-alpha tester feedback. Fixes the channel deadlock
(Telegram bot configured but never replied), makes the channel state
visible, and lands the deferred back button.

### Fixed

- **Telegram / Discord / Slack / etc. don't reply when running bare
  `rantaiclaw`** — the TUI process was the canonical "all-in-one"
  runtime in user expectations, but it was only running the local-chat
  agent actor. Configured channels needed a separate `rantaiclaw daemon`
  to be polled, which wasn't documented or discoverable. v0.6.4 spawns
  `start_channels` as a background task alongside the TUI when any
  channel is configured. Failure-mode discipline: channel-startup
  errors are logged but don't crash the TUI; the user can still chat
  locally. (`src/tui/app.rs` `run_tui`.)
- **`/platforms` always reported "TUI active" only** — was a hardcoded
  string. Now reflects the actual `channels_config` from
  `<profile>/config.toml` and indicates whether each channel is
  configured + whether the TUI is polling it. Refreshes on
  `reload_config` so post-`/setup` runs see the new state.
  (`src/tui/commands/config.rs`.)

### Added

- **`/channels` command** — first-class command to list configured +
  active channels. `/platforms` now aliases to `/channels`.
- **Back button in the first-run wizard** — `Ctrl+B` walks the phase
  history one step back. Safe cases (PickChannels ↔ PickIntegrations
  ↔ Welcome) work fully. RunningProvisioner steps are skipped on
  rewind (the running task wrote to `config.toml`; surgical rewind
  isn't safe). For redoing a required section, `Esc` + re-run with
  `/setup <section>` remains the supported path. (`src/tui/first_run_wizard.rs`
  `back()`, `src/tui/app.rs` Ctrl+B handler.)

### Compatibility

- No new deps. No on-disk-state changes vs v0.6.3-alpha.
- Bare `rantaiclaw` now uses more memory + CPU when channels are
  configured (it spawns the channel listeners). For TUI-only mode
  with no channels, the auto-start branch is a no-op.

## [0.6.3-alpha] — 2026-05-07

Bug-fix cut driven by Sulthan + Alifia's first round of v0.6.1-alpha
testing (`bugs-123.pdf`). Five tester-reported bugs fixed; one
deferred (back-button navigation needs wizard rework).

### Fixed

- **Provider 401 immediately after `/setup provider`** — `reload_config`
  was reading the encrypted `config.toml` and pushing it straight to
  the agent actor without running the secret-decrypt pass that
  `Config::load_or_init` performs at startup. The agent received an
  encrypted blob in `config.api_key`, the HTTP request builder rejected
  the malformed Authorization header, and OpenRouter / OpenAI
  responded "401 Unauthorized: Missing Authentication header". Reload
  now runs the same `decrypt_optional_secret` pass for `api_key`,
  `composio.api_key`, `browser.computer_use.api_key`,
  `web_search.brave_api_key`, `storage.provider.config.db_url`, and
  every `agents.*.api_key`. (`src/tui/app.rs` `reload_config`)
- **`/skills` shows "No skills loaded" even after the starter pack
  installed** — v0.5.0 introduced a per-profile skills dir
  (`<profile>/skills/`) but the loader still looked at the v0.4.x
  workspace-level path (`<workspace>/skills/`). The bundled installer
  - ClawHub both write to the new path; the picker was reading from
  the old one. Loader now checks both, profile-level wins on conflict,
  deduped by name. Empty-state hint corrected to point at the actual
  v0.5.0+ path. (`src/skills/mod.rs` `load_workspace_skills`,
  `src/tui/commands/skills.rs`)
- **`/skill` and `/skills` produced identical output** — both opened
  the same picker. `/skill` (no args) now prints usage + an inline
  list of loaded skills; `/skills` keeps the interactive picker.
  `/skill <name>` unchanged. (`src/tui/commands/skills.rs`)
- **`/resume` shows "Resumed session ... (N messages)" but no
  history** — messages were loaded into `context.messages` but never
  pushed into the scrollback display queue. The user saw a fresh-looking
  TUI even though the agent had the history. Resume now replays each
  loaded message into `scrollback_queue` so the conversation actually
  appears. (`src/tui/app.rs` `ListPickerKind::Session` arm)
- **ClawHub install fails with 404 on auxiliary files** — a stale
  upstream `README.md` reference in a manifest was breaking the entire
  install. SKILL.md remains required (a skill without it is rejected
  per the bundled-format contract); other files (README, LICENSE, etc.)
  are now best-effort with a `tracing::warn!` on 404. (`src/skills/clawhub.rs`)

### Deferred

- **No back button in the wizard / setup picker** — substantial state-
  machine work to add reverse navigation across the seven setup steps.
  Filed as a follow-up; for now testers can `Esc` to cancel and re-run
  the section.

### Compatibility

- No new deps. No on-disk-state changes vs v0.6.2-alpha.
- Skills installed under the v0.4.x `<workspace>/skills/` layout still
  load (back-compat path retained).

## [0.6.2-alpha] — 2026-05-06

Lifecycle commands — closes the "how do I uninstall?" / "how do I update?"
completeness gap surfaced during v0.6.1-alpha tester onboarding. New module
`src/lifecycle/` with two commands.

### Added

- **`rantaiclaw uninstall`** — remove profile data, optionally the binary.
  Default scope is the active profile only; `--all` removes the entire
  `~/.rantaiclaw/` tree; `--purge` adds binary self-deletion. `--keep-secrets`
  preserves `.secret_key` for re-install. `--dry-run` prints the plan and
  exits 0. Coordinates with the daemon service unit (calls `service uninstall`
  automatically when present). Best-effort: comments out PATH amendments the
  installer may have added to `~/.bashrc` / `~/.zshrc` / `~/.profile` /
  `~/.config/fish/config.fish` with a date-stamped marker.
- **`rantaiclaw update`** — self-replace the binary against a published
  GitHub release. Verifies SHA256 against `SHA256SUMS`. Atomic swap on
  Unix (rename + rename, with `.old` backup and rollback on failure). On
  Windows, stages the new binary as `<exe>.new.exe`; the next launch
  detects and self-swaps before doing anything else.
  Flags: `--check`, `--channel stable|prerelease`, `--to <tag>`,
  `--allow-downgrade`, `-y/--yes`. Honors `RANTAICLAW_RELEASE_BASE_URL`
  for testing against staging or self-hosted releases.
- Refuses self-modification on cargo-managed binaries (`~/.cargo/bin/`)
  with a hint to use `cargo install rantaiclaw --force` or
  `cargo uninstall rantaiclaw` instead.

### Changed

- `src/main.rs` short-circuits `Update` and `Uninstall` before
  `Config::load_or_init` so they work on partially broken installs.
- Every launch applies a pending Windows update before doing anything
  else (no-op on Unix; cheap stat call on Windows).

### Compatibility

- **No deps added.** Implementation reuses existing `reqwest`, `sha2`,
  `hex`, `tempfile`. Archive extraction shells out to `tar` (Linux/macOS
  native, ships in Windows 10 1803+). This keeps the Cargo.toml dep
  surface unchanged from v0.6.1-alpha — a deliberate alignment with the
  bloat-audit "no new deps for one feature" rule.
- Configs and on-disk state from v0.6.1-alpha load unchanged.

### Tests

- `src/lifecycle/binary_path.rs` — InstallKind classification + cargo
  refusal.
- `src/lifecycle/uninstall.rs` — dry-run, default-active-profile-only,
  `--all` full wipe, `--keep-secrets` preserves `.secret_key`, shell rc
  amendment is commented out (not deleted).
- `src/lifecycle/update.rs` — semver comparison incl. prerelease ordering,
  SHA256SUMS line parsing for multiple formats, tag normalization.

## [0.6.1-alpha] — 2026-05-06

Alpha cut for **Sulthan + Alifia** to start E2E testing on real hardware. No
runtime behavior changes vs v0.5.3; this is a docs + PM-alignment build that
ships the first feature-grouped task structure under v0.6.0 — Product
Completeness Beta in ClickUp.

### Added

- **9 pillar docs** under `docs/pillars/` — one per product surface, with
  competitor-parity matrix vs OpenClaw + Hermes-agent, maturity table,
  architecture diagram, trait extension point, CLI/config, and roadmap.
  Pillar 1 = Setup, 2 = Providers, 3 = Tools/Approvals, 4 = Skills/MCP,
  5 = Channels, 6 = Memory/Profiles, 7 = Gateway/Daemon, 8 = Install/Release,
  9 = Documentation.
- **`docs/project/codebase-bloat-audit-2026-05-06.md`** — date-stamped
  source-code bloat audit (top 10 findings, dep hit list, module split
  candidates, niche features to feature-gate).
- **`docs/project/docs-cleanup-plan-2026-05-06.md`** — proposed lean docs
  structure aligned with ClickUp pillars (Phase A delivery).

### Changed

- `docs/README.md` rewritten as a 30-second decision-tree entry hub. Dropped
  the multilingual mirror claim that was never implemented.
- `docs/SUMMARY.md` rewritten as a unified TOC reflecting the new IA
  (start / reference / pillars / operations / security / hardware /
  contributing / project).
- `CLAUDE.md` §4.1 amended to drop EN/ZH/JA/RU parity claim and document the
  new pillar-anchored doc system + archive convention for superseded planning
  artifacts.

### Moved

- `docs/superpowers/{plans,specs}/*` (9 files, ~7,600 LoC of dated planning
  artifacts that were superseded by shipped releases v0.5.0–v0.5.3) →
  `docs/project/archive/superpowers/{plans,specs}/`. Content preserved per
  CLAUDE.md §4.1 archive convention.

### Compatibility

- **No runtime changes.** Configs and on-disk state from v0.5.3 load
  unchanged.
- Binary version string is now `0.6.1-alpha`; downstream tooling that
  pin-matches on `0.5.x` will need to widen the pattern.

## [0.5.3] — 2026-04-30

Model-default refresh — every provider's wizard menu and quick-mode
default now points at the actually-current generation. Older
generations stay in the menus as fallbacks for users on older API
tiers (with explicit `(previous flagship)` / `(legacy)` suffixes).

### Changed

- **OpenAI**: `gpt-5.2` → `gpt-5.5`. Codex variant: `gpt-5-codex` →
  `gpt-5.5-codex`. Menu adds gpt-5.3 / 5.2 / 5.1-codex-mini as
  fallbacks. (#45)
- **Anthropic**: `claude-sonnet-4-5-20250929` → `claude-sonnet-4-6`.
  Menu adds `claude-opus-4-7` and keeps `haiku-4-5` + legacy
  `sonnet-4-5`. (#40 → #45 verified)
- **Gemini / Google**: `gemini-2.5-pro` → `gemini-3-pro`. Adds
  `gemini-3-flash`; previous tier kept. (#45)
- **Moonshot / Kimi**: `kimi-k2.5` → `kimi-k2.6`. Older revisions stay
  in the menu. (#45)
- **GLM / Z.AI**: `glm-5` → `glm-5.1`. (#45)
- **MiniMax**: `MiniMax-M2.5` → `MiniMax-M2.7` (with M2.7-highspeed
  variant). (#45)
- **Qwen**: `qwen-plus` → `qwen3.6-plus`; coder track moves to
  `qwen3.6-coder-plus`. (#45)
- **Meta / Llama family** (groq, fireworks, together-ai, nvidia,
  llamacpp): default flips from the `llama-3.3-70b` family to
  **`llama-spark`** — Meta's latest generation. (#45)
- **OpenRouter / Venice / Astrai** curated lists pick up
  cross-provider entries: `gpt-5.5`, `gpt-5.5-codex`, `gemini-3-pro`,
  `gemini-3-flash`, `kimi-k2.6`, `glm-5.1`, `meta-llama/llama-spark`.
  (#45)
- **Bedrock**: `…sonnet-4-5-20250929-v1:0` → `…sonnet-4-6-v1:0`. (#45)

### Compatibility

- **Backward compatible.** Explicit `--model` overrides and existing
  configs are honored unchanged. Only the *next* `onboard` run picks
  up the new default for users who didn't pin one.
- DeepSeek left at V3.2 pending confirmation on the newer model id —
  if you have it, drop the name and the wizard wires it in next.

## [0.5.2] — 2026-04-29

Setup-flow polish + visual fixes from a real end-to-end audit. Every
fix is testable today; the audit doc that drove the batch lives at
`docs/superpowers/specs/2026-04-29-setup-audit.md`.

### Added

- **Hermes-style splash for `agent` + `setup`** — `RANTAICLAW` rendered
  in chunky ANSI Shadow figlet at the top, brand logo as 30×16 Braille
  pixel art on the left of a framed pane, gradient sky → blue → navy →
  muted colours from the rantai-agents web palette (#5eb8ff / #3b8cff /
  #040b2e / #6b7280). Adapts to terminal width: full splash at ≥80
  cols, smaller `slant` font fallback at ≥60, single-line banner
  below that. (#40)
- **Polished interactive TUI** — empty-chat splash, Hermes-style
  bottom status bar (`$ model │ tokens/window pct% │ N msgs │ session
  age`), Braille spinner during streaming, rounded brand borders, sky
  highlight on the input prefix `▎ $ you`, `Rantaiclaw v… · session
  …` header chip. (#40)
- **Slash-command autocomplete dropdown** — pops up the moment the
  input buffer starts with `/`, filters by prefix on every keystroke.
  Two-column layout: command name in sky-blue, description in muted
  gray, truncated with `…`. Tab completes; Enter completes-then-submits;
  Esc dismisses; ↑/↓ navigates. (#40)
- **`/help` modal overlay** — Claude-Code-style centered panel with
  `general` + `commands` tabs (Tab to switch, Esc to close), sky-blue
  active-tab chip, brand-coloured shortcut grid, repo URL footer. (#40)
- **WhatsApp Web QR is now actually scannable** — new
  `src/channels/qr_terminal.rs` renders `Event::PairingQrCode`
  payloads as Unicode block-character QR via the `qrcode` crate
  (added as a hard dep), framed and printed to stderr with header +
  footer. Works on any modern terminal; user can point a phone at it
  during pairing. Same module formats the human-readable pair-code
  flow. (#41)
- **Doctor `channels.auth` runs real probes** — Telegram `getMe`,
  Discord `users/@me`, Slack `auth.test`, WhatsApp Cloud
  `/v18.0/<phone_id>`, WA Web session-DB existence. 5s timeout per
  channel. `--offline` falls back to the original config-only sanity
  scan. (#42)
- **MCP zero-auth servers validate at setup time** — same
  `validate_mcp_startup` spawn-and-wait the authed branch already had,
  so a missing `npx`/`uvx` surfaces during `setup mcp` instead of at
  first agent run. (#42)
- **Approval-preset round-trip self-check** — after writing
  `autonomy.toml` / `command_allowlist.toml` / `forbidden_paths.toml`,
  the writer re-reads each freshly-written file and verifies the
  schema. Catches preset-bundle drift, schema mismatches, and
  encoding bugs at setup time. Files the call did NOT freshly write
  (idempotent no-op on user-edited content) are skipped. (#42)
- **Setup-time warning when WhatsApp Web is selected without
  `--features whatsapp-web`** — yellow warn block + rebuild
  instructions + explicit confirmation prompt (default no), so users
  cannot silently configure something that won't run. (#42)

### Fixed

- **`.secret_key` migration left encrypted api_keys un-decryptable** —
  v0.5.0's flat-to-profile migration moved `config.toml` but left
  `~/.rantaiclaw/.secret_key` behind; the SecretStore derived its key
  path from `config_path.parent()` and spawned a fresh key in the
  profile dir, leaving the encrypted blob un-decryptable on next
  launch. Migration's movables list now includes `.secret_key`,
  `secrets/`, and defensively `.onboard_progress`. (#39)
- **ClawHub install was always writing a stub SKILL.md** — old
  `install_one` looked for a `latestVersion.readme` field that the
  live API does not expose, so every "install from ClawHub" produced
  a one-line placeholder. New three-step fetch walks
  `GET /skills/:slug → version` → `GET /skills/:slug/versions/:v →
  files[*]` → per-file fetch with SHA-256 verify against the
  manifest. Path-traversal guard, capped exponential 429 backoff,
  partial-install cleanup on failure. (#41)
- **`ClawHubSkill.tags` shape mismatch** — upstream returns
  `{ "latest": "x.y.z" }`, Rust expected `Vec<String>`,
  `serde(default)` silently emptied it. Retyped to
  `serde_json::Value`. (#41)
- **Plain Enter wasn't submitting prose in the TUI** — the input
  handler only submitted on slash-command buffers; for prose it
  inserted a newline silently, leaving users unable to send a message
  on terminals that don't pass `Ctrl+Enter` as a Ctrl-modified
  KeyCode::Enter. Now plain Enter always submits; multi-line via
  Ctrl+J or Shift+Enter. (#43)
- **`tracing::warn!` from agent path corrupted the TUI alt-screen** —
  no subscriber was installed for the bare `rantaiclaw` launch path,
  so tracing fell through to default-stderr and warnings interleaved
  with the chat. Routed to `~/.rantaiclaw/logs/tui-YYYY-MM-DD.log`
  via a per-launch file writer. `RUST_LOG` still honoured. (#43)
- **`hardware`/`peripheral-rpi`/`probe` features failed to compile**
  because `firmware/rantaiclaw-arduino/zeroclaw-arduino.ino` was the
  legacy filename. Renamed to match the rust `include_str!` path. (#43)

### Changed

- **Friendlier chat-side errors when an agent turn fails** — the
  TUI's `finalize_error` now recognises common shapes (API key
  missing, rate limit, model unavailable) and rewrites them into a
  short actionable block. Unknown errors fall through verbatim with
  the multi-attempt tail compacted to "+N more attempts". (#43)
- `RenderTheme::default()` now uses the rantai-agents brand palette
  (sky / blue / mint / coral / muted) instead of generic 8-colour
  ANSI, so the TUI matches the splash. (#40)
- `CommandResult::Message` outputs now land in chat history (as a
  `system`-role message) instead of the one-line status bar slot.
  Previous behaviour silently truncated long output and disappeared
  on the next keystroke. (#40)

### Compatibility

- All v0.5.0 / v0.5.1 configs continue to load; the migration fix in
  #39 only affects users who hadn't yet hit the bug.
- `--all-features` builds **except** `channel-matrix` (matrix-sdk 0.16
  hits Rust's recursion limit; needs an upstream `#![recursion_limit]`
  bump). The exclusion is documented inline in `Cargo.toml`.

## [0.5.1] — 2026-04-28

Linux portability hotfix.

### Fixed

- **Release Linux binaries built against GLIBC 2.35 baseline** — v0.4.x and
  v0.5.0 release artifacts were built on `ubuntu-latest` (Ubuntu 24.04, GLIBC
  2.39) and refused to load on Ubuntu 22.04 LTS, Debian 12, RHEL 9, and most
  other LTS distros with `libc.so.6: version 'GLIBC_2.39' not found`. All
  three Linux runners (x86_64, aarch64, armv7) are now pinned to
  `ubuntu-22.04` so artifacts run on every modern distro from Ubuntu 22.04
  onward. (#38)

## [0.5.0] — 2026-04-28

The "onboarding depth v2" release. The setup story is now modular,
re-runnable, and policy-aware end to end. Existing flat-layout
configurations migrate automatically on first run.

### Added

- **Profile system** (Wave 1) — multi-profile storage layout under
  `~/.rantaiclaw/profiles/<name>/`. New `rantaiclaw profile {list, create,
  use, clone, delete, current}` subcommands plus a global `--profile <name>`
  flag (precedence: CLI flag > `RANTAICLAW_PROFILE` env > `active_profile`
  file > `default`). Legacy single-profile installs auto-migrate on first
  load via `ProfileManager::ensure_default`.
- **Approval gate + audit log** (Wave 2A) — every tool call now flows
  through a single approval policy gate (`src/approval/`) before
  execution. Policy combines an autonomy mode, a command allowlist, and a
  forbidden-paths list; decisions are written to a tamper-evident audit
  log under `<profile>/audit/`. Security tests cover bypass, path
  escapes, and approval-gate edge cases.
- **`rantaiclaw doctor`** (Wave 2B) — diagnostics across config,
  policy, system deps, and daemon registration. Three output formats
  (`text`, `json`, `brief`); each finding ships with an actionable hint.
- **Persona presets + interview** (Wave 2C) — five curated presets
  (default, executive-assistant, friendly-companion, research-analyst,
  concise-pro) plus an interactive interview that renders `persona.toml`
  and a `SYSTEM.md` prompt. Snapshot tests lock the rendering.
- **Skills starter pack + ClawHub** (Wave 2D) — 5-skill bundled starter
  pack (web-search, scheduler-reminders, summarizer, research-assistant,
  meeting-notes) installed in headless mode; ClawHub multi-select picker
  for additional skills, sorted by stars.
- **MCP curated picker** (Wave 2E) — 9 vetted servers (3 zero-auth,
  6 authenticated) with inline auth flow during setup.
- **Setup orchestrator** (Wave 3) — `rantaiclaw setup [<topic>] [--force]
  [--non-interactive]` walks the canonical six-section list (provider →
  approvals → channels → persona → skills → mcp) or dispatches to a
  single section. `--non-interactive` makes every section emit a hint
  and continue, suitable for CI / scripted bootstraps.
- **L1-L4 policy presets** (Wave 4A) — `rantaiclaw setup approvals`
  picks between L1 Strict, L2 Smart, L3 Trusted, and L4 Auto presets;
  per-agent overrides supported via `[agents.<name>.autonomy]`.
- **Daemon handoff on profile switch** (Wave 4B) — `profile use` now
  signals a running daemon to drain and re-launch under the new
  profile via a sentinel file; daemon lifecycle hooks write/clear it
  on start/stop.
- **OpenClaw / ZeroClaw migration** (Wave 4C) — `rantaiclaw migrate
  --from {openclaw, zeroclaw, auto}` imports config + workspace from a
  legacy install into a fresh profile. `--include-secrets` is opt-in;
  the source is never deleted.
- **End-to-end smoke tests** (Wave 5) — `tests/setup_e2e.rs` drives the
  compiled binary through `setup --non-interactive` and `doctor --brief`
  against a temp `$HOME`, asserting every section runs and the doctor
  surfaces the expected gaps.

### Changed

- `rantaiclaw onboard` is now a legacy alias for `rantaiclaw setup`. It
  prints a one-line `note:` and continues to work through v0.5.0; new
  recipes should use `setup`.
- `scripts/bootstrap.sh` post-install banner now points at `rantaiclaw
  setup` (and `rantaiclaw doctor`) instead of `rantaiclaw onboard
  --interactive`.

### Breaking

- **Storage layout migration.** Configs and workspace files move from
  the flat `~/.rantaiclaw/{config.toml, workspace/, ...}` layout to the
  per-profile `~/.rantaiclaw/profiles/<name>/{config.toml, workspace/,
  ...}` layout. The migration is automatic on first run; the old paths
  are left in place as compatibility symlinks for at least one release.
- The canonical setup section list grew from five to six (added
  `approvals` between `provider` and `channels`). Tests pinning the
  list size or order need to be updated alongside.

### Compatibility

- v0.4.x configs auto-migrate on first run (`tests/compat_v041_to_v050.rs`,
  `tests/migrate_legacy.rs`).
- All Wave 2-4 security tests pass; the approval gate is the only path
  between LLM tool emission and execution.
