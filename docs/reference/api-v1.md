# API v1 Reference

> **Status: stability obligation.** This page documents the `/api/v1/*` HTTP
> surface as it exists in the code (`src/gateway/api_v1.rs`) at the time of
> writing. Publishing this contract means callers outside the bundled console
> may start depending on it — treat shape/behavior changes to any route below
> as a compatibility change, not an internal refactor.
>
> **Not yet test-enforced.** This doc is grounded in the handler source but
> has no automated contract test today. Plan 013 (`spawn_test_gateway()` test
> harness) has not landed in this branch; once it does, a follow-up should add
> `tests/api_v1.rs` asserting auth + response-shape for a representative
> subset of routes below, so this contract stops being aspirational. An
> OpenAPI spec generated from the router is a further, separate follow-up
> (deferred) — it would let the contract test and this doc derive from one
> source instead of two hand-maintained descriptions.
>
> English-only: this repository does not ship translated docs.

`/api/v1` is the control-plane HTTP API — the same backend code paths the
CLI/TUI hit via slash commands, exposed over HTTP so a web console or a
third-party integration can drive sessions, memory, skills, providers, and
chat without shelling out to the binary. It is mounted alongside the
webhook/gateway server (`src/gateway/mod.rs`) and shares that server's body
size limit and request timeout.

## Auth model

Every route below requires `Authorization: Bearer <token>` **except**
`GET /api/v1/version` and `GET /api/v1/auth/info`, which are intentionally
public (no login-required check, so a fresh console can render before the
user authenticates).

- Auth is enforced per-handler via a `check_auth` guard, not by a blanket
  middleware layer.
- Gating is controlled by `gateway.require_pairing` in config. When it is
  `false` (the local-dev default), **every** route — including the ones
  marked "bearer-gated" below — accepts requests with no token at all. When
  `true`, a gated route without a valid `Authorization: Bearer <token>`
  header returns `401`.
- Obtain a token via `POST /pair` (outside `/api/v1`, not documented here).
- `GET /api/v1/providers` is gated as of a companion fix
  (branch `advisor/020-providers-api-auth-gate`) that closed a gap where this
  one route shipped without the `check_auth` call every sibling route has.
  If you are reading this against an older checkout, verify that fix has
  landed before relying on this route being auth-gated.

A paired client has operator rights over provider config, so a config
write may point the agent at any endpoint. What a caller cannot do
without writing config is borrow a stored credential for a host the
operator never configured: caller-chosen `custom:<url>` and
`anthropic-custom:<url>` ids are refused until configured.

A `401` response body looks like:

```json
{
  "error": "unauthorized",
  "detail": "Pair via POST /pair, then send `Authorization: Bearer <token>`."
}
```

## Error shape

Non-2xx responses share one shape:

```json
{
  "error": "bad_request",
  "detail": "optional human-readable detail, omitted when not set"
}
```

`error` is one of `unauthorized` (401), `bad_request` (400), `nothing_to_apply` (400),
`not_found` (404), `conflict` (409), `provider_key_missing` (400), `internal_error` (500),
`provider_auth_failed` (502), `upstream_unreachable` (502).
`detail` is present when the handler has more to say (it is always present for
`internal_error`, which carries the sanitized error text).

- `nothing_to_apply` is a config write whose body names no field to change. It saves nothing.
- `provider_key_missing` is a provider that has no key configured, so there is no credential to send. It is the operator's configuration to fill in, not a rejected key and not a server fault. Every JSON answer carries the bare sentence in `detail` — `provider <id>: API key not set; set <ENV> or store a key in config`, with no code prefix, the same as `provider_auth_failed`; the streaming chat route carries the same sentence in its `error` event as `provider_key_missing: provider <id>: API key not set; set <ENV> or store a key in config`. Never a key value. The routes that answer it are the chat routes, `POST /api/v1/cron/{id}/run` for an agent job, and the `POST /webhook` and `POST /triggers/{path}` doors (which sit outside `/api/v1` but share this error shape).
- `provider_auth_failed` is a provider that answered `401` or `403` to the credential it was sent. The chat and cron routes name the provider id and the upstream status in the `detail`; the KB routes name the service only, with a fixed sentence. Never the key and never the upstream body. The operator fixes the key outside the gateway. The routes that answer it are the chat routes, the `POST /webhook` and `POST /triggers/{path}` doors (which sit outside `/api/v1` but share this error shape), `POST /api/v1/kb/search`, the KB ingest route `POST /api/v1/kb/documents` (for a rejected embedding key, because the embedding call runs synchronously on that route, which answers 502; a rejected chat key during the detached extraction is logged and the ingest still answers `200`, because extraction runs in the background), `POST /api/v1/kb/documents/{id}/re-extract` (when every chunk fails and the chat endpoint refused the key; a partial failure still answers `200`), `POST /api/v1/memory` when the embedding provider rejects the key, and `POST /api/v1/cron/{id}/run` for an agent job. A shell job under cron run still answers `200` with `success:false`. The one deliberate exception is `GET /api/v1/memory?q=` (see the memory route below).
- `upstream_unreachable` is a KB embedding or chat endpoint that did not answer (502). The `detail`
  names the service without its URL. See `docs/reference/kb.md` for the KB routes.
- The config write routes (`/config/*`, `/secrets`, `/channels/*` and the MCP server route) refuse
  a request body that names a field the route does not know. The answer is `400 bad_request`, and
  `detail` names the field. A body that is not valid JSON gets the same `400`. These checks run
  before the bearer check, so an unauthenticated client that sends such a body sees the `400`.

## Example base URL

```text
http://127.0.0.1:9393
```

(`9393` is the config schema default for `gateway.port`; your instance may be
configured differently.) Examples below use neutral placeholders — no real
tokens, session ids, or paths.

---

## Meta

### GET /api/v1/version

- **Auth**: public.
- **Request**: none.
- **Response** `200`:
  ```json
  {
    "version": "0.7.x",
    "name": "rantaiclaw",
    "config_fingerprint": "..."
  }
  ```
  `config_fingerprint` changes whenever the on-disk config is hot-reloaded;
  useful for a console to detect it should refetch `/status`.

### GET /api/v1/auth/info

- **Auth**: public.
- **Request**: none.
- **Response** `200`:
  ```json
  { "login_required": false }
  ```
  `login_required` reflects whether a username+password login is configured
  (`gateway.login.password_hash` set). The username itself is deliberately
  never returned here (avoids enumeration) — the console collects it from the
  user on the login form.

### GET /api/v1/status

- **Auth**: bearer-gated.
- **Request**: none.
- **Response** `200`:
  ```json
  {
    "version": "0.7.x",
    "provider": "openrouter",
    "model": "some-model-id",
    "memory_backend": "...",
    "autonomy": "Supervised",
    "autonomy_preset": null,
    "workspace_dir": "/path/to/workspace",
    "paired": true,
    "runtime": {
      "uptime_seconds": 123,
      "components": {
        "<component-name>": {
          "status": "ok",
          "updated_at": "...",
          "last_ok": "...",
          "last_error": null,
          "restart_count": 0
        }
      }
    }
  }
  ```
  `runtime` is `crate::health::snapshot_json()` — a process health snapshot
  keyed by component name; the shape above is confirmed from its own test
  assertions, not enumerated exhaustively in `api_v1.rs`.
  `autonomy_preset` names the approval preset the profile chose, read from
  `<profile>/policy/autonomy.toml` — one of `manual`, `smart`, `strict`, `off` —
  and it is `null` when the profile has no preset. The `autonomy` level alone
  cannot tell Manual from Smart: both are `Supervised` and differ only in
  `always_ask`.
  The `provider` field is the configured default provider id with its userinfo and query removed; send it back to the models, refresh and chat routes and the gateway resolves it to the configured id.
- **Status codes**: `200`, `401`.

### GET /api/v1/doctor

- **Auth**: bearer-gated.
- **Request**: none.
- **Response** `200`:
  ```json
  {
    "results": [
      {
        "name": "...",
        "category": "...",
        "severity": "Ok",
        "message": "...",
        "hint": null,
        "duration_ms": 12
      }
    ],
    "skipped": ["provider.ping", "channels.auth", "mcp.startup"]
  }
  ```
  `severity` is one of `"Ok"`, `"Warn"`, `"Fail"`, `"Info"` (Rust `Debug`
  formatting of `doctor::Severity`, PascalCase — not the lowercase
  `as_str()` form the CLI uses elsewhere). This endpoint runs in
  **offline/brief mode**: it runs the eleven non-live checks (config schema,
  provider-key presence, api-url, paths, allowlist, approval owners, channels
  DM detection, memory embedding, daemon registration, daemon scheduler, system
  deps) and makes no network calls.
  It is **not** fully side-effect-free
  — it spawns `systemctl`/`launchctl` to detect the daemon and writes a
  short-lived probe file in the workspace to verify writability (both moved off
  the async runtime). The three live checks (`provider.ping`, `channels.auth`,
  `mcp.startup`) are not run in brief mode; their names are returned in
  `skipped` so a client can say so rather than imply an all-green gateway.
  Every string in the response has URL userinfo and query removed.
- **Status codes**: `200`, `401`.

---

## Agent chat & approvals

### POST /api/v1/agent/chat

- **Auth**: bearer-gated.
- **Request body**:
  ```json
  {
    "message": "required, non-empty string",
    "model": "optional string override",
    "provider": "optional string override",
    "temperature": 0.7,
    "session_id": "optional — continue this session; absent/empty starts a new one",
    "context": "optional — retrieved reference material for this turn only",
    "render_mode": "optional — `markdown` (default) or `gui`"
  }
  ```
  `temperature` must be finite and in `0.0`–`2.0` (else `400`). `context`, when
  present, is placed in the prompt as clearly-framed reference material for
  **this turn only** — it is not persisted with the user message and never
  enters replayed history, so retrieved documents do not compound across turns.
- **`provider`**: names the provider for this turn. A caller-chosen
  `custom:<url>` or `anthropic-custom:<url>` id must be configured, under the
  same rule as the models-refresh route; an unconfigured id is refused with
  `400` before any agent runs. When the body switches to a provider other
  than the configured `default_provider`, the top-level `api_key` does not
  follow the switch: the named provider resolves only its own
  `provider_api_keys` entry and env key. The id may be the redacted form
  that `/status` shows (no userinfo, no query): the gateway maps it back to
  the one configured provider it came from. When two configured ids redact
  to the same form, the turn is refused with `400` and nothing runs.
- **`message` is the user's words.** Anything a client adds for rendering or
  context travels in its own field, and only `message` is persisted. A client
  that appends its own instructions to `message` gets them stored as part of the
  user's turn and replayed on every later turn — including after the setting
  that produced them was switched off — and shown in exported transcripts as
  text the user never wrote.
- **`render_mode`** says how the client will render this turn's answer.
  `markdown` (the default, and what any unrecognised value means) changes
  nothing. `gui` appends the generative-UI instruction to the prompt **for this
  turn only**; it is never persisted. The instruction — and therefore the
  component set the model is asked for — is defined by the gateway, so a client
  selects the mode by name rather than sending prompt text. A client that still
  appends its own instruction to `message` keeps working exactly as before.
- **Choosing the session id**: `session_id` may name a session that does not
  exist yet. If it is UUID-shaped (`8-4-4-4-12` hex), the turn is persisted
  under exactly that id; anything else is ignored and the server mints one. This
  lets a client settle on an id *before* its first turn — the web console needs
  one at attachment-upload time, which happens before any session exists, so
  that the KB category and the session id are the same value. A supplied id that
  already exists continues that session, as before.
- **Streaming vs sync**: this single route serves both modes from the same
  handler. It streams via Server-Sent Events when either the request has
  `Accept: text/event-stream`, or the query string has
  `?stream=1|true|yes|on`; otherwise it returns one synchronous JSON body.
  The full event table (including `approval_request`, `memory_recalled`,
  `reload_complete`, and both `compaction_*` events) and the SSE framing are
  documented in [api-v1-streaming.md](api-v1-streaming.md) rather than
  duplicated here.
- **Sync response** `200`:
  ```json
  {
    "text": "assistant reply",
    "model": "resolved-model-id",
    "provider": "resolved-provider-id",
    "duration_ms": 1234,
    "session_id": "the session this turn was persisted to"
  }
  ```
  The `provider` field in the sync answer is the id without userinfo or query, the same form `/status` shows; send it back as the request `provider` on a later turn and the gateway resolves it to the configured provider.
  A completed, non-empty turn is persisted to `sessions.db` with
  `source = "api"`; a failed or empty-answer turn is not persisted (no
  session is created/appended).
- **Status codes**: `200`, `400` (empty `message`, no model configured, a provider
  name that does not exist, a redacted provider id that matches more than one
  configured provider, or a refusal the provider decided locally, such as a missing
  Gemini or AWS Bedrock credential, an Ollama `:cloud` model, a removed
  subscription login or an Anthropic setup-token, with the fix named in the body),
  `401`,
  `502` (`provider_auth_failed`: the provider answered `401` or `403` to the credential it was
  sent, and the body names the provider id and that status; the 502 JSON route always carries
  this code),
  `500` (any other provider/agent error — the body is sanitized of secret-looking
  tokens before being returned).
- **One failure, one sentence, both modes.** A turn the provider refuses before it
  sends anything — a missing credential, a provider name whose subscription login
  was removed — fails with the same words on both modes: the sync form answers
  `400` with the sentence in the body, and the streaming form answers `200` and
  carries the same sentence in its `error` event.
- **A rejected credential is a `502`, and its streaming form says so in the text.** The sync form
  answers `502` with the code `provider_auth_failed`. The streaming form has no status line left to
  change. An `error` event raised while the turn runs starts its `message` with
  `provider_auth_failed:` and then names the provider and the status, for example
  `provider_auth_failed: provider openrouter rejected the credential (HTTP 401)`. An error from
  building the agent for the turn carries the sentence without that prefix.

**Tool approvals on the non-streaming form.** A turn requested without the SSE
`Accept` header has no stream for an approval modal to be raised on and no
`approval_request` event for a client to answer, so a tool call that needs
approval is **denied inline** and the turn continues. This is the same answer
whether the gateway runs under systemd or in a terminal. Use the streaming form
when a tool call may need an operator decision.

### POST /api/v1/approvals/{id}

Resolves an in-browser tool-approval modal raised mid-turn by a streaming
`agent/chat` call (see the `approval_request` SSE event in
[api-v1-streaming.md](api-v1-streaming.md)). Only relevant when tool-gating
is on, i.e. `channels_config.autonomous_tools` is not set.

- **Auth**: bearer-gated.
- **Path param**: `id` — the approval id carried by the `approval_request`
  SSE event.
- **Request body**:
  ```json
  { "approve": true }
  ```
  `true` approves the tool call once — that one call only, and nothing is
  recorded, so the next call of the same command asks again; `false` denies it.
  `"always": true` with `"approve": true` is Always. For a command outside the
  allowlist it adds that basename to the runtime allowlist, which every clone of
  the policy shares: the same command runs without a prompt in later
  conversations too, for as long as the process lives, and it holds for the
  conversation as well. That grant does not survive a gateway restart, but it
  does survive the end of the conversation, an autonomy preset change and a
  config reload. For a medium-risk command it holds at medium risk for the rest
  of the conversation: the basenames that command runs stop asking, and a
  high-risk command still asks every time. That grant ends with the
  conversation, and an autonomy preset change or a config reload revokes it.
  The `always_available` field on the `approval_request` event says whether the
  modal should offer it — `false` for a high-risk command and for a tool forced
  to prompt by `always_ask` or Manual.
- **Response** `200`:
  ```json
  { "resolved": true, "id": "...", "approved": true }
  ```
- **Status codes**: `200`, `404` (no pending approval with that id — already
  resolved, timed out, or unknown), `401`.

---

## Sessions

All session-lookup-by-id routes (`GET/DELETE /sessions/{id}`,
`PUT /sessions/{id}/title`) resolve `id` as a **prefix match** against known
session ids, not an exact match: `0` matches means `404`, exactly `1` match
resolves normally, `2+` matches return `400` ("ambiguous").

### GET /api/v1/sessions

- **Auth**: bearer-gated.
- **Query params**:
  - `limit` — optional, default `50`, capped at `500`. This is a **page size**,
    not a ceiling on what exists.
  - `offset` — optional, default `0`. Rows to skip, newest first. Without it the
    API could only ever return the newest 500 sessions and anything older was
    unreachable. Page with `offset += limit` until `offset + count >= total`.
  - `source` — optional. A value matches that source exactly: `channel`
    returns one row per channel session with `conversation_key`, decoded
    `surface`/`place`/`thread`, `last_activity_at`, and `ended_at` (null
    while the session is open); `tui`, `api`, and any other value return
    the rows whose `source` equals that value. Omitting it (the default)
    excludes channel rows from the list. With `source=channel`, the list
    returns one row per channel session — a conversation has the open
    session and one more ended session for every `/new` it ran, and every
    one of those rows shows up here.
- **Response** `200`:
  ```json
  {
    "sessions": [
      {
        "id": "...",
        "title": "may be null",
        "model": "...",
        "started_at": 1700000000,
        "message_count": 4
      }
    ],
    "count": 1,
    "offset": 0,
    "total": 1
  }
  ```
  `count` is the rows in *this* page; `total` is how many sessions exist, so a
  client can tell whether more pages remain. `started_at` is a Unix epoch second
  integer (`i64`); `message_count` counts stored messages, `title` is nullable
  (unset until the store derives one).
- **Status codes**: `200`, `401`.

### POST /api/v1/sessions/search

- **Auth**: bearer-gated.
- **Request body**:
  ```json
  { "query": "required, non-empty", "limit": 20, "source": "optional" }
  ```
  `limit` optional, default `20`, capped at `200`. `source` optional: a
  value matches that source exactly — `source: "channel"` searches for
  matches inside channel sessions, `source: "tui"` searches tui sessions,
  and any other value matches that source. Omitting it (the default)
  narrows it to non-channel rows so the operator's free-text search never
  bleeds into channel recordings. The query is matched literally — each
  whitespace token is treated as a quoted phrase, so FTS5 operator
  characters (`"`, `*`, `(`, `NEAR`, `OR`) are searched as text rather
  than parsed as query syntax (which previously produced a `500`).
- **Response** `200`:
  ```json
  {
    "results": [
      {
        "session_id": "...",
        "session_title": "may be null",
        "role": "user",
        "content": "...",
        "timestamp": 1700000000,
        "rank": 0.83
      }
    ],
    "count": 1
  }
  ```
  Full-text search (SQLite FTS5) over stored messages; `rank` is a floating
  point relevance score (`f64`), lower/higher-is-better is FTS5's own
  convention, not redefined here.
- **Status codes**: `200`, `400` (empty `query`), `401`.

### GET /api/v1/sessions/{id}

- **Auth**: bearer-gated.
- **Path param**: `id` (prefix match, see note above).
- **Response** `200`:
  ```json
  {
    "id": "...",
    "title": "may be null",
    "model": "...",
    "started_at": 1700000000,
    "messages": [
      { "role": "user", "content": "...", "timestamp": 1700000000 }
    ]
  }
  ```
- **Status codes**: `200`, `404` (no match), `400` (ambiguous prefix), `401`.

### DELETE /api/v1/sessions/{id}

- **Auth**: bearer-gated.
- **Path param**: `id` (prefix match, see note above).
- **Response** `200` (non-channel session):
  ```json
  { "deleted": true, "id": "..." }
  ```
- **Response** `200` (channel session, removes the whole conversation):
  ```json
  { "deleted": true, "id": "...", "conversation_key": "telegram:chat-1", "sessions_removed": 3 }
  ```
- **Behaviour**: For `source=channel` sessions the endpoint removes every
  session with the same `conversation_key`, their messages, the persisted
  `channel_history` row in `brain.db`, and the in-RAM `conversation_histories`
  entry the runtime holds. The conversation has the open session and one
  more ended session for every `/new` it ran; `sessions_removed` is the
  count of rows that the delete took out (including the one addressed by
  the path). Notes that belong to the conversation
  (`memories.session_id = <key>`) and scheduled jobs made in the chat are
  not touched; the response does not claim they are removed.
  If a dispatcher is mid-turn for that conversation the request is
  refused; retry once the turn completes. A copy that cannot be deleted
  is reported as an error rather than as `deleted: true`, so the
  operator sees a half-cleared conversation instead of a clean reply.
- **Status codes**: `200`, `404`, `400` (ambiguous), `401`, `409` (in-flight turn), `500` (a copy could not be deleted).

### PUT /api/v1/sessions/{id}/title

- **Auth**: bearer-gated.
- **Path param**: `id` (prefix match, see note above).
- **Request body**:
  ```json
  { "title": "new title" }
  ```
- **Response** `200`:
  ```json
  { "id": "...", "title": "new title" }
  ```
- **Status codes**: `200`, `404`, `400` (ambiguous), `401`.

### POST /api/v1/sessions/{id}/fork

Branch a new session from an existing one. Unlike compaction's internal split,
the **parent is left open and continuable** — the fork is a "branch from here".
The child carries a `parent_session_id` and a single system message naming the
origin.

- **Auth**: bearer-gated.
- **Path param**: `id` (prefix match, see note above).
- **Request body** (optional):
  ```json
  { "note": "recorded as the child's first system message" }
  ```
  When absent, a default note naming the parent is used.
- **Response** `200`:
  ```json
  { "id": "<child id>", "title": null, "parent_session_id": "<parent id>" }
  ```
- **Status codes**: `200`, `404` (no such session), `401`.

---

## Insights

### GET /api/v1/insights

- **Auth**: bearer-gated.
- **Request**: none.
- **Response** `200`:
  ```json
  {
    "total_sessions": 10,
    "total_messages": 42,
    "avg_messages_per_session": 4.2,
    "latest_session_id": "may be null",
    "latest_session_started_at": 1700000000
  }
  ```
  Computed with aggregate SQL queries (`COUNT`/`SUM`), so the totals stay
  correct for any number of sessions. `avg_messages_per_session` is `0.0` when
  there are no sessions.
- **Status codes**: `200`, `401`.

---

## Skills

The mutating endpoints below (`install`, `enabled`, uninstall, and the three
authoring routes) are **owner-scoped mutations equivalent to the local CLI**
(`skills install`/`enable`/`disable`/`remove`, and `/skill new`/`/skill edit`
in the TUI) — they let the same pairing-authenticated principal do the same
thing over the console instead of a terminal. `install` additionally **stages
community code** fetched from ClawHub onto the operator's machine, so a
compromised pairing token also grants remote skill
install/enable/disable/uninstall; see CLAUDE.md §3.6 for the exposure-boundary
tradeoff. None of these routes work when `gateway.require_pairing = false`
opens the whole `/api/v1/*` surface, same as every other handler here.

### Skills are addressed by `slug`, not by `name`

Every `{slug}` path parameter below is the skill's **directory name**. A
skill's manifest `name:` is free text — `author_skill` and the console both
write the display name the user asked for, so a skill called `Kopi Pagi` lives
in `kopi-pagi/`. The routes run the path parameter through the same
`validate_slug` guard as ClawHub references, which rejects spaces, so passing
a display name containing one answers `400`.

Take the address from the `slug` field on `GET /api/v1/skills`; never
construct it from `name`. For every ClawHub and bundled skill the two are
identical, which is why this only started to matter once skills could be
authored locally.

The single-skill read routes also accept a manifest name as a fallback, so
clients written before `slug` existed keep working. The mutating routes do
not — `validate_slug` runs first there.

### GET /api/v1/skills

- **Auth**: bearer-gated.
- **Request**: none.
- **Response** `200`:
  ```json
  {
    "skills": [
      {
        "name": "...",
        "slug": "...",
        "version": "...",
        "description": "...",
        "tags": ["..."],
        "tools": ["tool_name_a", "tool_name_b"],
        "enabled": true,
        "active": true,
        "reasons": [],
        "origin": { "kind": "authored", "source": null },
        "clawhub": {
          "owner": "steipete",
          "slug": "weather",
          "version": "1.0.0",
          "reference": "@steipete/weather"
        }
      }
    ],
    "count": 1
  }
  ```
  `slug` is the skill's directory name and **the address every other skill
  route takes** (see above). It is omitted for entries with no directory of
  their own — open-skills files, which live flat in a shared checkout. Those
  cannot be acted on at all, so a client must not offer edit, enable, or
  uninstall on a row without one.

  `origin` records **who put the skill on disk**, as the gateway resolved it.
  `kind` is one of `authored`, `clawhub`, `bundled`, `git`, `local`. It is
  read from a `.origin.json` marker beside the skill's `SKILL.md`, falling
  back — only when no marker exists — to an inference from the directory's
  shape for skills that predate the marker. **It is omitted when the origin
  could not be established, and a client must read absence as "not editable",
  never as "probably fine".** Only `authored` unlocks the content routes
  below.

  `clawhub` says which publisher's copy is installed, read from the
  `.clawhub.json` marker beside the skill's `SKILL.md`. It is **omitted**, not
  null-filled, when there is no marker — which covers skills that did not come
  from ClawHub (bundled, git remote, local path) *and* ClawHub installs made
  before the marker existed. Absence therefore means *unattributed*, not "not
  from ClawHub"; a client must not read it as proof of either.

  `reference` is the value to send to `POST /api/v1/skills/install`, and stays
  a bare slug when the marker records no owner (installed back when the slug
  resolved without one). Clients comparing an installed skill against a
  ClawHub listing should match on `clawhub.reference`, or on `clawhub.slug`
  when the publisher is unknown — matching on `name` is wrong, since the
  manifest name can differ from the on-disk slug.

  `tools` here is just the tool **names** the skill exposes. `enabled`
  reflects only `[skills.entries.<name>] enabled` in `config.toml` (default
  `true`) — it's what the `PUT .../enabled` route below flips. `active` is
  `true` only when the skill is both enabled **and** its `requires` gates
  (binaries reachable on `$PATH` or in that skill's own tools directory, env
  vars, OS) are met; `reasons` lists why it isn't, with
  `"disabled in config.toml"` first when the config flag is off.
  Disabled/gated skills are still included in this list (previously they were
  silently dropped, which is why the console's toggle always looked "on").
- **Status codes**: `200`, `401`.

### GET /api/v1/skills/{slug}

- **Auth**: bearer-gated.
- **Path param**: `slug` — the directory name, matched case-insensitively.
  Falls back to matching the manifest `name` so pre-`slug` clients keep
  working.
- **Response** `200`: same shape as one entry in the list endpoint, plus a
  richer `tools`:
  ```json
  {
    "name": "...",
    "slug": "...",
    "version": "...",
    "description": "...",
    "tags": ["..."],
    "tools": [{ "name": "...", "description": "..." }],
    "enabled": true,
    "active": true,
    "reasons": [],
    "origin": { "kind": "authored", "source": null }
  }
  ```
  Unlike the list endpoint, `tools` here includes each tool's description.
  `enabled`/`active`/`reasons`/`slug`/`origin` have the same meaning as on the
  list endpoint.
- **Status codes**: `200`, `404` (no skill with that slug or name), `401`.

### POST /api/v1/skills/install

- **Auth**: bearer-gated.
- **Request**:
  ```json
  { "slug": "@steipete/weather" }
  ```
  `slug` accepts either a bare slug (`weather`) or the publisher-qualified
  form (`@steipete/weather`). Each segment is validated against ClawHub's slug
  charset (`[a-z0-9-_]`, no `\` or `..`) before anything is fetched.
- **Response** `200`:
  ```json
  { "slug": "@steipete/weather", "installed": true }
  ```
  `slug` echoes the reference exactly as sent, qualified or not; the skill
  itself is stored under its bare slug. Installing an already-installed skill
  is idempotent and still returns `installed: true` — it *is* installed,
  nothing was re-fetched. Asking for a slug that is installed from a
  *different* publisher is refused rather than reported as installed.
- **Response** `409` — the bare slug is published by more than one owner:
  ```json
  {
    "error": "ambiguous_skill_slug",
    "detail": "`weather` is published by 4 owners on ClawHub. Retry with one of the listed `reference` values.",
    "matches": [
      { "owner": "steipete", "reference": "@steipete/weather", "url": "https://clawhub.ai/steipete/skills/weather", "downloads": 165212, "official": true },
      { "owner": "lfengwa2", "reference": "@lfengwa2/weather", "url": "https://clawhub.ai/lfengwa2/skills/weather", "downloads": 57, "official": false }
    ]
  }
  ```
  Each `reference` can be sent straight back as the next request's `slug`.
  `downloads` and `official` are joined in from ClawHub's search index so the
  choice can be an informed one — among the four `weather` publishers, one is
  a verbatim fork of the top one with an identical name and summary. Both are
  best-effort: `0` / `false` means *unknown* (the lookup failed), not that the
  skill is unused. Candidates keep the order ClawHub returned them in; they
  are deliberately **not** sorted by popularity, since putting the largest
  number first would read as a recommendation.

  The server never picks a publisher for you: an install stages code the agent
  will later read and act on, so choosing by popularity or list order would
  hand a slug squatter a path onto the machine. `matches` is omitted from
  every other error response.
- **Unhashed manifest**: a version whose manifest lists any file without a valid
  64-hex `sha256` is refused before anything is fetched or written. That
  failure arrives as the `500` below, with `detail` naming the file and saying
  it would be unverified — it is not a `4xx`. An already-installed skill is
  never re-verified or removed by this check.
- **Status codes**: `200`, `400` (invalid reference), `401`, `409` (ambiguous
  slug), `500` (ClawHub fetch/hash/install failure).

### PUT /api/v1/skills/{slug}/enabled

- **Auth**: bearer-gated.
- **Path param**: `slug` — the directory name. `validate_slug` runs first, so
  a display name containing a space is rejected before resolution.
- **Request**:
  ```json
  { "enabled": false }
  ```
- **Response** `200`:
  ```json
  { "name": "weather", "enabled": false }
  ```
  Writes `[skills.entries.<name>] enabled` (an existing config key — see
  `docs/reference/config.md`) and persists it, the same as `rantaiclaw skills
  enable`/`disable`. Note the response and the config key both use the
  **manifest name**, not the slug: the route takes a slug in and resolves it,
  but the config contract is unchanged.
- **Status codes**: `200`, `400` (invalid slug), `401`, `404` (no skill with
  that slug), `500`.

### DELETE /api/v1/skills/{slug}

- **Auth**: bearer-gated.
- **Path param**: `slug` — the directory name.
- **Response** `200`:
  ```json
  { "name": "weather", "removed": true }
  ```
  Uninstalls the same way `rantaiclaw skills remove` does, including its
  path-traversal reject and 3-root containment gate (the removed directory
  must resolve under one of the known skill roots).
- **Status codes**: `200`, `400` (invalid slug), `401`, `404` (no skill with
  that slug), `500`.

### Authoring: read, write, and create a skill body

These three carry the console's skill editor. They are the only routes that
touch a `SKILL.md` body, and they exist because `GET /api/v1/skills/{slug}`
returns parsed metadata only — the body is never in it.

**All three refuse any skill whose `origin.kind` is not `authored`, with
`403`.** That is not a courtesy. A skill's whole file becomes part of the
agent's system prompt on the next load, so a route that rewrites one rewrites
the agent's standing instructions — the same reasoning that makes
`author_skill` and `skills_install` owner-only tools. Without the gate a
caller could replace vendor-reviewed content while the console still showed
the trusted badge.

`403` rather than `404` is deliberate: the caller can already list the skill
and read its metadata, so hiding it here would make the API disagree with
itself.

Request bodies are capped at 64 KiB by the shared body-limit layer, and JSON
escaping inflates newline-dense markdown — a `SKILL.md` near 58 KB can cross
the cap once encoded. Reads are unaffected (the cap is on requests). Clients
should check the encoded size and say so plainly rather than surfacing a bare
`413`.

#### GET /api/v1/skills/{slug}/content

- **Auth**: bearer-gated. Authored-only.
- **Response** `200`:
  ```json
  { "slug": "kopi-pagi", "name": "Kopi Pagi", "content": "---\nname: Kopi Pagi\n..." }
  ```
  `content` is the file verbatim, including frontmatter.
- **Status codes**: `200`, `400` (invalid slug), `401`, `403` (not authored),
  `404`, `500`.

#### PUT /api/v1/skills/{slug}/content

- **Auth**: bearer-gated. Authored-only.
- **Request**: `{ "content": "---\nname: Kopi Pagi\n..." }`
- **Response** `200`: `{ "slug": "...", "name": "...", "written": true }`

  The body must parse as frontmatter with a non-empty `name:`, and that name
  must equal the current one **exactly** — byte-for-byte, including case.
  Renaming is not supported here and is refused rather than half-applied: the
  name is the `[skills.entries.<name>]` config key, so changing even its case
  orphans the entry and silently resets whether the skill is enabled, while
  the directory keeps its old slug.

  The write is staged and renamed, never truncating in place — a half-written
  `SKILL.md` still parses as *something*, and that something would become the
  agent's instructions.
- **Status codes**: `200`, `400` (unparseable frontmatter, or a rename),
  `401`, `403`, `404`, `413` (body over 64 KiB), `500`.

#### POST /api/v1/skills

- **Auth**: bearer-gated.
- **Request**: `{ "name": "Kopi Pagi", "content": "---\nname: Kopi Pagi\n..." }`

  `name` is advisory. The `name:` **inside `content`** is what the loader
  reads and what the slug is derived from, so it wins if the two disagree —
  otherwise the directory and the manifest would disagree from the moment of
  creation.
- **Response** `201`: `{ "name": "Kopi Pagi", "slug": "kopi-pagi", "created": true }`

  Creates the directory under the active profile's skills root and writes
  `SKILL.md` plus a `.origin.json` marker with `kind: "authored"` — which is
  what makes the skill editable afterwards.

  Collisions are checked on **both** keys, across every skill root: the
  manifest name, and the derived slug. Two different display names can
  slugify to one directory, and the loader dedupes by name with the first
  root winning — so checking only one key leaves the other collision
  reachable, and a shadowed skill stops working with no error anywhere.
- **Status codes**: `201`, `400` (unparseable frontmatter, or a name with no
  characters usable in a directory name), `401`, `409` (name or slug taken),
  `413`, `500`.

---

## Memory

### GET /api/v1/memory

- **Auth**: bearer-gated.
- **Query params** — all optional, and all of them narrow rather than expand:
  - `limit` — default `50`, capped at `500`.
  - `offset` — rows to skip, newest first. Default `0`.
  - `category` — one category only. Unknown names are treated as custom
    categories, matching what `POST /api/v1/memory` accepts on write.
  - `q` — keyword search. When present and non-empty the read is served by
    the backend's ranked recall instead of a plain list, so entries carry a
    `score`. Saved notes come first, then conversation rows. Composes with
    `category`.
  - `place` — optional filter by location. The word `private` selects notes
    with no `session_id`; any other value is treated as a conversation key
    and selects that conversation's notes; absent keeps the unfiltered read.
    Applies to both list and `q` recall. The `total` count reflects the
    filtered set.
  - A `q` search keeps keyword-only results with `200` when the embedding
    provider rejects its key or cannot be reached. It does not answer
    `502 provider_auth_failed`, because a failed recall would read as "the
    agent has no memory". The response carries no new field for this.
- **Response** `200`:
  ```json
  {
    "entries": [
      {
        "key": "...",
        "category": "core",
        "content": "...",
        "timestamp": "...",
        "session_id": "may be null",
        "surface": "may be null",
        "place": "may be null",
        "thread": "may be null",
        "score": 0.87
      }
    ],
    "count": 1,
    "total": 121,
    "listed": 121,
    "offset": 0
  }
  ```
  `category` is one of `"core"`, `"daily"`, `"conversation"`, or a
  custom category string. **`timestamp` here is a string**, not the Unix
  epoch integer sessions/messages use elsewhere in this API — the memory
  backend and the sessions store encode time differently; this is a real,
  current inconsistency across resource groups worth knowing about if you're
  writing a client that parses both.

  `surface`, `place`, and `thread` are decoded from `session_id` for a
  channel conversation, so they name the platform, the chat identifier, and
  the thread id (if any). All three are `null` for a private note (no
  `session_id`) or when the `session_id` is an older row or a TUI session
  id that does not parse.

  `score` is relevance in `0.0..=1.0`, an **absolute** measure: the share of
  the query's words the entry holds as whole words, blended with vector
  similarity when an embedding provider is set. It does not depend on the other
  hits in the result set. An entry that holds the query's words only inside
  longer words scores at most `0.25`. Only a `q` search ranks, so the field is
  `null` on a plain list.

  Counts are three different things and it is worth keeping them apart:
  `count` is how many entries this response carries, `listed` is how many the
  backend returned before `offset`/`limit` windowed them, and `total` is the
  size of the set you are paging. For an unfiltered read `total` is the whole
  store; when `category`, `q`, or `place` narrows the read, `total` is the
  size of the narrowed set — otherwise a filtered page would advertise a total
  it could never reach. A `q` search ranks up to 500 hits before paging, so
  `total` stays put as you page through it.

  The handler fetches the entry list from the backend and windows it in the
  response — `limit` bounds the response size, not the underlying query.
- **Status codes**: `200`, `401`.

### POST /api/v1/memory

- **Auth**: bearer-gated.
- **Request**:
  ```json
  {
    "content": "The operator works from Jakarta",
    "key": "office",
    "category": "core",
    "session_id": "may be omitted"
  }
  ```
  - `content` — required. Must not be blank. It goes through the same screen as
    every other memory write, which redacts a credential and refuses text that
    forges the prompt's memory block.
  - `key` — optional. A `memory_<uuid>` key is generated when it is absent or blank.
  - `category` — optional, default `core`. `core`, `daily` and `conversation` are
    the built-in categories; any other name is stored as a custom category.
  - `session_id` — optional conversation scope. Absent or blank creates a private
    note (with no `session_id`). When present, the note is scoped to that
    conversation key. Only shared `core` notes (with no `session_id`) reach the
    owner's `MEMORY.md` and system prompt; a `core` note stored with a
    `session_id` stays in the database.
- **Response** `201`: `{ "key": "office", "stored": true, "notes": [] }`. `notes`
  lists what the screen changed in `content`, and is empty when nothing changed.
- When semantic search is configured, the write embeds the note. A provider that rejects the
  embedding key answers `502 provider_auth_failed` and the note is **not** stored; an embedding
  outage that is not a rejected credential still stores the note, without a vector.
- **Response** `409` — the key already belongs to another memory place. A key keeps
  the place it was first stored in, so a request with a different `session_id`
  (including none, against a scoped row) fails and changes nothing:
  ```json
  {
    "error": "conflict",
    "detail": "key 'office' is already in use in another memory place"
  }
  ```
  Choose another key. Writing the same key from the same place replaces the note.
- **Status codes**: `201`, `400` (`invalid_content` for blank content,
  `rejected_content` for content the screen refuses), `401`, `409`, `500`,
  `502` (`provider_auth_failed` when the embedding provider rejects the key).

### GET /api/v1/memory/{key}

- **Auth**: bearer-gated.
- **Path param**: `key` — the exact memory key. No prefix matching.
- **Response** `200`: the stored entry.
- **`404`** with `{"error": "not_found", "detail": "no memory with key '<key>'"}` when the key
  does not exist. This is the one memory route that 404s rather than returning an empty result.
- **Status codes**: `200`, `401`, `404`, `500`.

### DELETE /api/v1/memory/{key}

- **Auth**: bearer-gated.
- **Response** `200`: `{ "key": "...", "removed": true }`. `removed` is `false` when the key
  was not there — deleting a missing key is **not** an error on this verb, unlike `GET`.
- **Status codes**: `200`, `401`, `500`.

### GET /api/v1/memory/stats

- **Auth**: bearer-gated.
- **Request**: none.
- **Response** `200`:
  ```json
  {
    "backend": "...",
    "total_entries": 100,
    "healthy": true,
    "mode": "keyword",
    "private_entries": 45,
    "conversation_entries": 55,
    "memory_md_chars": 1250,
    "memory_md_max_chars": 4000
  }
  ```
  `mode` names the search mode the runtime is using: `keyword` when the
  embedding provider is `none` (or empty), `keyword + semantic (<provider>)`
  otherwise — e.g. `keyword + semantic (openai)`. The same value appears on
  `rantaiclaw memory stats` and the header of `rantaiclaw memory recall`.

  `private_entries` counts notes with no `session_id`; `conversation_entries`
  counts notes that belong to a conversation. The two sum to `total_entries`.

  `memory_md_chars` is the total character count of up to the newest 1000 private
  `core` notes as rendered in the `MEMORY.md` block, without any cap applied.
  It can exceed `memory_md_max_chars` (the 4000-character ceiling). `memory_md_max_chars`
  is the limit used when deciding which notes fit in the system prompt; this field
  serves the same purpose as the memory tool's capacity notice.
- **Status codes**: `200`, `401`.

---

## Personality

### GET /api/v1/personality

- **Auth**: bearer-gated.
- **Request**: none.
- **Response** `200`, persona configured:
  ```json
  {
    "profile": "default",
    "preset": "concise_pro",
    "name": "...",
    "timezone": "...",
    "role": "...",
    "tone": "...",
    "avoid": "may be null",
    "always_on_kbs": ["..."]
  }
  ```
- **Response** `200`, no persona configured yet:
  ```json
  { "profile": "default", "preset": null, "configured": false }
  ```
  Note the two response shapes for the same `200` differ by whether
  `configured` is present — a client must branch on that field rather than
  assuming a fixed shape.
- `always_on_kbs` is answered without ids whose knowledge-base group no longer
  exists, so a client that loads the persona never sends a deleted group as
  `groups`. The filter is read-only: `persona.toml` itself is rewritten only
  by the next persona save (`PUT /api/v1/personality`) or the next group
  delete (`DELETE /api/v1/kb/groups/{id}`). When the knowledge base is turned
  off or its store cannot answer, the stored list is returned as it is.
- **Status codes**: `200`, `401`.

### PUT /api/v1/personality

Partial update — every field is optional; only supplied fields overwrite the
current persona (absent fields are left as-is). If no persona exists yet, one
is created first.

- **Auth**: bearer-gated.
- **Request body** (all fields optional):
  ```json
  {
    "preset": "concise_pro",
    "name": "...",
    "role": "...",
    "tone": "...",
    "avoid": "",
    "timezone": "Asia/Jakarta",
    "always_on_kbs": ["..."]
  }
  ```
  - `preset`, when supplied, must be one of the ids returned by
    `GET /api/v1/personality/presets` — any other value is a `400`.
  - `avoid`: an empty string **clears** the "things to avoid" block; a
    non-empty string sets it; the field being absent leaves it unchanged
    (three distinct behaviors for one field — not "empty means unset").
  - `name`/`timezone`/`tone` are capped at 80/64/80 characters, `role`/`avoid`
    at 400; a value over its cap or containing control characters is a `400`.
  - `timezone` must be an IANA name this build knows (`Asia/Jakarta`, `UTC`).
    Any other value is a `400` that names the bad value, and the persona file
    is left as it was. An empty string clears the timezone — it means "unset",
    which is allowed.
- **Response** `200`: the persisted persona (`preset`, `name`, `role`, `tone`,
  `avoid`, `timezone`, `always_on_kbs`).
- **Scope of effect**: a change takes effect immediately on the **web chat**
  and on the next **channel** message (Telegram/Discord/…). A **TUI** session
  that is already open picks it up on its next new conversation (`/new`) or a
  config reload, not mid-conversation.
- **Status codes**: `200`, `400` (unknown `preset`, invalid field, or a
  timezone this build cannot use), `401`.

### GET /api/v1/personality/presets

- **Auth**: bearer-gated.
- **Request**: none.
- **Response** `200`:
  ```json
  { "presets": [ { "id": "default", "label": "Default", "description": "..." } ] }
  ```
  The list is served from the enum, so a console never hardcodes it.
- **Status codes**: `200`, `401`.

---

## Channels

### GET /api/v1/channels

- **Auth**: bearer-gated.
- **Request**: none.
- **Response** `200`:
  ```json
  {
    "configured": ["telegram", "whatsapp"],
    "count": 2,
    "channels": [
      {
        "key": "telegram", "label": "Telegram",
        "support": "supported", "maturity": "supported",
        "verification": "driven", "configured": true,
        "dm_detection": true
      },
      {
        "key": "discord", "label": "Discord",
        "support": "supported", "maturity": "supported",
        "verification": "not_driven", "configured": false,
        "dm_detection": true
      },
      {
        "key": "irc", "label": "IRC",
        "support": "under_development", "maturity": "under_development",
        "verification": "not_driven", "configured": false,
        "dm_detection": false
      }
    ]
  }
  ```
  `channels` is the complete catalog — every channel type this build knows
  about, in the runtime's own order, whether configured or not. It is derived
  from `CHANNEL_CATALOG` (`src/channels/mod.rs`), which is also what the factory
  builds from, so a channel cannot exist in one and not the other.

  **Two axes, not one.** `support` is `"supported"` or `"under_development"` and
  says what the project undertakes; it is the owner's decision. The `webhook`
  row alone carries a third value, `"gateway_served"`: it has no `Channel`
  implementer, because the gateway serves `POST /webhook` itself, so it sits on
  neither rung. `verification` is
  `"driven"` or `"not_driven"` and says whether anyone has driven a round trip
  against the real platform. They move independently, and the Discord row above
  is the combination that made the split necessary: committed to, never driven.
  Both are defined in [`channels.md` §0](channels.md#0-two-axes-support-and-verification).

  `maturity` is a **deprecated alias for `support`**, kept so a client written
  against the field the previous release published keeps working. Both are read
  from the same catalog column, so they cannot disagree, and a test asserts that.
  New clients should read `support`.

  `configured` and `count` are unchanged and mean exactly what they meant: the
  keys whose config section is present, and how many. They are the same set as
  the entries of `channels` with `"configured": true`, and a test asserts the
  two cannot disagree. This is read-only — none of it reports health or
  connection status.

  `dm_detection` is a boolean (`true` for Telegram, WhatsApp Web, Discord,
  Lark and Slack; `false` for every other catalog row) naming whether the
  platform exposes the one-to-one chat signal the runtime uses to set
  `ChannelMessage.is_direct`. Three readers (`rantaiclaw channel doctor`,
  the `channels.dm_detection` check in `rantaiclaw doctor`, and this row)
  all go through one helper, so the three surfaces cannot disagree. The
  full signal table lives in [`channels.md` §0a](channels.md#0a-dm-detection).

  **Previously documented gap, now closed**: this endpoint used to check a
  hardcoded list of seven channels, so a configured Matrix, Linq, IRC or Lark
  channel never appeared. It has been derived from the catalog since the
  channel-roster unification; the `channels` array closes the remaining half,
  which was that a client could not learn a channel *existed* at all — the
  reason the web console carried its own hand-typed copy of the catalog.
- **Status codes**: `200`, `401`.

---

## Providers

### GET /api/v1/providers

- **Auth**: bearer-gated (as of the companion fix noted under
  [Auth model](#auth-model) above — verify it has landed if you are reading
  this against an older checkout).
- **Request**: none.
- **Response** `200`:
  ```json
  {
    "providers": [
      {
        "id": "openrouter",
        "display_name": "OpenRouter",
        "aliases": [],
        "local": false
      }
    ],
    "count": 1
  }
  ```
  This is a static, compiled-in catalog (`crate::providers::list_providers`)
  — the same for every install regardless of configured API keys; it does
  not reflect which providers are actually usable in this instance.
- **Status codes**: `200`, `401`.

### GET /api/v1/providers/{id}/models

- **Auth**: bearer-gated.
- **Path param**: `id` — a provider name. An unrecognized `id` does **not**
  404 — it falls through to an empty/curated catalog with `source: "curated"`
  and an empty `models` list, still `200`.
- **Response** `200`:
  ```json
  {
    "provider": "...",
    "models": ["model-id-a", "model-id-b"],
    "default": "model-id-a",
    "source": "cache",
    "age_secs": 120,
    "count": 2
  }
  ```
  `source` is `"cache"` (from the on-disk `models_cache.json`, unioned with
  the curated fallback list) or `"curated"` (no cache entry). `age_secs` is
  `null` when `source` is `"curated"`. This never makes a network call — see
  the refresh endpoint below for that.
  The id may be the redacted form from `/status`; the gateway resolves it to the configured provider, and answers `400` when it matches more than one configured provider.
- **Status codes**: `200`, `400` (the provider id matches more than one configured provider), `401`.

### POST /api/v1/providers/{id}/models/refresh

- **Auth**: bearer-gated.
- **Path param**: `id` — a provider name.
- **Request**: no body.
- **Behavior**: fetches the provider's live model list (network I/O, run on
  a blocking thread) and writes it to `models_cache.json`, then returns the
  refreshed catalog. A failed live fetch (e.g. missing API key) is
  **best-effort and non-fatal** — it logs a warning and still returns the
  existing (cache/curated) catalog with `refreshed: false` rather than a
  `500`; only a panicked background task produces a `500`.
- **Caller-chosen ids**: the `{id}` path segment comes from the caller. A
  `custom:<url>` or `anthropic-custom:<url>` id is accepted only when the
  operator configured that exact id (what counts as configured is listed
  under [custom endpoints](providers.md#custom-endpoints)); otherwise the
  route responds `400` with a redacted message and makes no outbound
  request. Every other failure keeps the `200 { "refreshed": false }`
  shape the console already handles.
- **Response** `200`:
  ```json
  {
    "provider": "...",
    "models": ["model-id-a"],
    "default": "model-id-a",
    "source": "cache",
    "age_secs": 3,
    "count": 1,
    "refreshed": true,
    "detail": "present only when refreshed is false — the fetch error"
  }
  ```
- **Status codes**: `200`, `400` (the provider id matches more than one configured provider), `401`, `500` (only if the refresh task itself
  panics — not for an ordinary fetch failure).

---

## Config

These are the routes the web console writes settings through. All are bearer-gated.

### GET /api/v1/config

- **Request**: none.
- **Response** `200`: the whole active config as JSON, **redacted** in two passes.
  `rantaiclaw config show` runs the same two.
  1. A typed pass blanks these fields whatever their names:
     - `api_key`, every value of `provider_api_keys` (the map comes back empty), `composio.api_key`,
       `browser.computer_use.api_key`, `web_search.brave_api_key`, each `agents.<name>.api_key`,
       `knowledge.embedding_api_key`, `knowledge.vision_api_key`, `skills.entries.<name>.api_key.value`,
       and the Telegram `bot_token`.
     - Every value in an MCP server `env`, in a skill `env` and in a skill `config`. The names stay.
       In `config` a string comes back as `""` and any other JSON value as `null`.
     - MCP server `args`: the value after a flag whose name contains `key`, `token`, `secret` or
       `password` (and the value of the `--flag=value` form), and any arg that looks like a provider
       key. MCP `command` is blanked when it looks like a provider key.
     - `api_url`: `null` when it looks like a provider key. Otherwise the `user:pass@` part and any
       `key`, `api_key` or `access_token` query parameter are removed. `GET /secrets` shows the same value.
     - The `user:pass@` part of `proxy.http_proxy`, `proxy.https_proxy` and `proxy.all_proxy`.
  2. A key-name pass then blanks any key, at any depth, that ends in `_token`, `_secret`, `_password`
     or `_key`, is named `token`, `secret`, `password`, `password_hash`, `paired_tokens`, `api_keys`,
     `provider_api_keys` or `db_url`, or contains `credential`. A string becomes `""` and any other
     value `null`.

  A secret stored under a name neither pass knows is returned as stored. That includes
  `tunnel.custom.start_command`, `tunnel.custom.health_url` and the channel URL fields (`url`,
  `homeserver`, `base_url`, `http_url`). Do not put a credential in them.
- **Status codes**: `200`, `401`, `500`.

#### Writing back what you read

A value in the response above is either the real value or a blank that the matching write route
reads as "keep what is stored". Sending a read back never erases or weakens a stored secret.

| Route | A blank or echoed value | How to clear on purpose |
|---|---|---|
| `PUT /secrets` `api_key` | `null` or omitted keeps it | send `""` |
| `PUT /secrets` `api_url` | omitted keeps it. A value equal to the URL `GET` showed keeps the stored URL, credentials included | send `""` |
| `PUT /config/knowledge` keys | omitted keeps it | send `""` |
| `POST /config/mcp_servers/{name}` `env` | a name sent with `""` keeps the stored value of that name | leave the name out of the map |
| `POST /config/mcp_servers/{name}` `args` | an arg equal to the blanked form of a stored arg keeps the stored arg, unless the next read would then show it in the clear (a placeholder sent without its flag, or after a renamed flag), in which case the arg is taken as written | leave the arg out of the list |
| `POST /config/mcp_servers/{name}` `command` | a command that looks like a provider key reads as `""`, and sending `""` back is refused with `400` (`command must not be empty`), so the stored command stays. A command that runs an interpreter with an inline script is refused with `400` as well (`MCP command 'sh' may not be given an inline script (-c)`), so the stored entry stays | send the new command |
| `POST /channels/telegram`, `discord`, `slack` `bot_token` | omitted or empty keeps it | `DELETE` the channel |
| `POST /channels/slack` `app_token` | omitted or empty keeps it | `DELETE` the channel |
| `POST /channels/lark` `app_id` and `app_secret` | both omitted or empty keeps the pair. One without the other is refused with `400` | `DELETE` the channel |
| `POST /channels/lark` `encrypt_key`, `verification_token` | omitted or empty keeps it | `DELETE` the channel |

MCP `args` are matched in order: each sent arg takes the first not-yet-used stored arg whose blanked
form equals it, so a secret stays with its flag when an earlier arg is removed. An arg that matches
no stored arg is taken as written.

### PUT /api/v1/config/model

- **Request**: every field optional; omitted fields are left unchanged.
  ```json
  { "provider": "openrouter", "model": "...", "temperature": 0.7 }
  ```
- **Response** `200`: `{ "default_provider": "...", "default_model": "...", "default_temperature": 0.7 }`,
  plus a `warning` string when the switch leaves the new provider unusable (see below).
- **`warning`** is present only when the request sets `provider` and the new provider has no usable
  credential, or is a removed subscription login. The switch is still saved. Channels and chat
  cannot use that provider until a key is added. The field is absent otherwise.
- The `provider` field may be the redacted form from `/status`; the gateway resolves it to the configured provider, and answers `400` when it matches more than one configured provider.
- The answer's `default_provider` and `warning` are the id without userinfo or query, the same form `/status` shows; a client that sends `default_provider` back as the request `provider` resolves to the configured provider.
- **Status codes**: `200`, `400` (an unknown field, a body with none of `provider`, `model`,
  `temperature`: `nothing_to_apply`, or a `provider` id that matches more than one configured
  provider), `401`, `500`.

### PUT /api/v1/config/autonomy

- **Request**: all fields optional.
  ```json
  {
    "level": "supervised",
    "preset": "smart",
    "auto_approve": ["..."],
    "always_ask": ["..."],
    "allowed_commands": ["..."],
    "forbidden_paths": ["..."],
    "max_actions_per_hour": 20
  }
  ```
- **`preset` names an approval preset**: `manual`, `smart`, `strict`, or `off` (`full` is
  an alias for `off`; the legacy `L1`–`L4` ids are accepted too). The name is read
  case-insensitively. An unknown name is refused with `400` rather than ignored — a
  typo must not silently leave the old policy in force.
- **Order rule**: the preset is applied **first**, then any explicit `level`,
  `always_ask`, `auto_approve` or `allowed_commands` in the same body is written on
  top of it. The operator's own words are the last ones, so a body that carries both
  a preset and an explicit field ends up with the explicit field.
- **`max_cost_per_day_cents` is accepted and ignored**, with a warning in the response. The
  money ceiling it referred to was never enforced; it was replaced by
  `[cost] max_tokens_per_day`. Sending it does not fail the request — it does nothing.
- **Response** `200`: `{ "level": "...", "max_actions_per_hour": 20, ... }` — the autonomy
  config itself. The preset is not echoed back; the response carries no `preset` field.
- **Status codes**: `200`, `400` (unparseable `level`, an unknown `preset`, a rejected
  command entry, an unknown field, or a body with no field that changes the policy:
  `nothing_to_apply`), `401`.

### GET / PUT /api/v1/secrets

- **GET response** `200`: `{ "provider": "...", "api_url": "...", "api_key_present": true, "encrypt_at_rest": true }` — presence, never the key.
- **PUT request**: `{ "api_key": "...", "api_url": "..." }`, both optional. An omitted field keeps the
  stored value and `""` clears it. An `api_url` equal to the value `GET` returned keeps the stored URL
  (see [Writing back what you read](#writing-back-what-you-read)). Sending the same URL without its
  credentials is read as that played-back value and keeps the stored credentials. To drop them, send `""`
  first and then the new URL.
- **PUT response** `200`: `{ "ok": true, "api_key_present": true }`
- **Status codes**: `200`, `400` (an unknown field, such as a misspelled `api_key`, or `{}`:
  `nothing_to_apply`), `401`, `500`. `{ "api_key": "" }` is not empty: it clears the key and answers `200`.

### GET / PUT /api/v1/config/knowledge

- **PUT request**: `{ "enabled": true, "embedding_api_key": "...", "vision_api_key": "..." }`, all optional.
  An omitted key is left alone. **An empty string deletes the key.**
- **Response** `200`: `{ "enabled": true, "embedding_configured": true, "vision_configured": false, "source": "..." }`
- Enabling probes the embedding endpoint before persisting, so a bad key fails the request rather
  than being written and failing later. The probe is the one `rantaiclaw kb enable` uses: it
  embeds one short string and refuses the request when the endpoint answers with an error status
  (the `detail` names the status), when it answers with vectors of a size other than
  `KB_EMBEDDING_DIM` (the `detail` names both sizes), or when it cannot be reached. A key from `KB_EMBEDDING_API_KEY` or
  `OPENROUTER_API_KEY` counts as an embedding key for activation and for `embedding_configured`,
  the same as `GET`.
- **Status codes**: `200`, `400` (an unknown field, or `{}`: `nothing_to_apply`; a refused
  embedding probe), `401`, `500`.

### POST / DELETE /api/v1/config/mcp_servers/{name}

- **POST request**: `{ "command": "...", "args": ["..."], "env": { "KEY": "value" } }` — `command` required.
  `env` is encrypted at rest. An omitted `args` or `env` keeps the stored value. A supplied one
  replaces it, except that an `env` name sent with `""` and an arg equal to the blanked form of a stored
  arg keep the stored value (see [Writing back what you read](#writing-back-what-you-read)).
- **A server is a program to run, not a script.** `command` names the program the agent spawns and
  `args` are that program's arguments. An interpreter handed an inline script is refused with `400`:
  a shell (`sh`, `bash`, `zsh`, `dash`, `ksh`) with `-c` or any short-option cluster that carries
  it (`-lc`), fish with `-c`/`-C` — fish's own command flag is uppercase — or the long forms
  `--command=`/`--execute=`, `python`/`python3` (or a versioned name such as `python3.12`) with
  `-c`, `node` with `-e`/`--eval`/`-p`/`--print`, with `--import`/`--require`/`-r` handed a
  `data:` URL, or with `--inspect`/`--inspect-brk`/`--inspect-wait` (which open a debugger port),
  `perl` with `-e`/`-E` or `ruby` with `-e`, `deno eval`, and `npx`/`npm exec` (or `npm x`) with
  `-c`/`--call`. A short option is read as a cluster, so the flag is caught when it
  shares its argument with other flags (`python -Sc`, `node -pe`, `perl -we`) or carries its value
  attached (`-cprint(1)`). The program is
  resolved first — the basename of `command`, compared case-insensitively so `/bin/SH` is `sh`,
  and for `env` the program `env` itself would run — so
  `env sh -c …` and `/bin/bash -lc …` are refused as well. An `env` is read the way GNU `env` reads
  it: its `-S`/`--split-string` word list is split with the quoting GNU honours, a nested `env` is
  resolved in turn, and the program behind a package runner's `--` is resolved as well. Every
  positional argument of `npx`/`npm exec` (or `npm x`) before the `--` is a candidate for the
  program the runner runs (`node@22` runs `node`), and each candidate is checked with the arguments
  after it, so `npx -y node@22 -e …` is refused. The guard does not try to tell an option's value
  from the package, because npm has shorthands (`-C`, `--reg`) and
  more value options than a list could keep: `npx -p cowsay node -e …`, `npx -C /tmp node -e …`,
  `npx --loglevel silent node -e …` and `npm --prefix /tmp x -c …` are all refused, and a value is
  only a candidate named `tmp` or `silent`, which no rule reads. A candidate named like an
  interpreter and followed by an inline flag is refused even when it is the package's own
  argument (`npx -y pkg node -e …`): that over-refusal is accepted. A candidate whose last path
  segment is `env` is skipped in two cases. In the first, the arguments behind it are read in full
  and name no program, as in `npx -y @modelcontextprotocol/server-filesystem /srv/data/env`. In the
  second, the arguments behind it cannot be read (an option of `env` the guard does not know, a `-S`
  string it cannot split, more nested `-S` than it follows) and no later word is a `-S` word or a
  `NAME=value` word, as in `npx --prefix /srv/app/env -y pkg` and
  `npm exec --prefix /srv/app/env -y pkg`. There GNU `env` would stop at `-y`, so the guard cannot
  read the words behind it. Every plain word is still checked as a candidate of its own, so `pkg`
  is checked as a program. Only `-S` and `NAME=value` need the extra refusal: `-S` assembles a
  program from words that are not candidates, and an assignment changes the environment of the next
  program. npx runs a binary it finds in the global bin directory, so any other `env` candidate is
  read as `env`: its `NAME=value` words are checked (`npx -y env NODE_OPTIONS=… pkg`). When the
  arguments behind it cannot be read and a `-S` or `NAME=value` word follows, the entry is still
  refused as a program that cannot be determined, as in `npx -y env -S '${P} ${A} ${B}'`. `npm x`, `npm exe` and `npm exec` are
  found wherever the word stands among npm's arguments, so a value equal to `x`, `exe` or `exec`
  reads as the subcommand too. The scan is bounded: the guard checks at most 256 programs per entry,
  the runner and its candidates included, and reads at most 256 arguments of any one program. An
  entry over either limit (a runner with 256 or more positional arguments, a list of more than 256
  arguments) is refused with `400` and a message that says the launch chain is too long or too
  complex to verify. `-c` is read inside a cluster (`npx -yc …`, `npx -pc …`: only an exact `-p`
  is `--package`, `-p` inside a cluster is `--parseable`). The abbreviation `--c` of `--call` is
  refused too, because npm resolves it to `--call` (`npx --c '…'`, `npx --c='…'`). `--ca` and `--cal`
  are refused as well. That is conservative: npm does not necessarily resolve them to `--call`, and
  the guard makes no claim that it does. `node` with `--loader` or `--experimental-loader` is
  refused for a `data:`
  URL like `--import`, and the scheme is read in any case, so `DATA:` is refused too. A module that
  is a file is not refused, because running a file is running a program. The reading of a short
  option stops at a letter that takes a value (`python -W`, `-m`, `-X`, `node -r`, `-C`,
  `perl -I`, `-M`, `-m`, `ruby -r`, `-I`, `npx -w`), so `ruby -rbundler/setup server.rb` and
  `python -Wignore -m pkg` are accepted while `python -Wignore -c …` is still refused. Perl builds
  a `use` statement from `-M` and `-m`, so `perl -Mstrict;print(1)` is refused, and an `=` import
  list (`-MPOSIX=floor`) is not. An environment variable the launcher reads as options counts too:
  `NODE_OPTIONS` is refused when it holds `-e`, `--eval`, `-p`, `--print`, or `--import`,
  `--require`, `-r`, `--loader` or `--experimental-loader` with a `data:` URL, or a debugger flag
  (`--inspect`, `--inspect-brk`, `--inspect-wait`, with or without `=host:port`: the port takes
  commands from whoever can reach it), and `PERL5OPT` when
  it holds `-e`, `-E` or a code carrying `-M`/`-m`. `NODE_OPTIONS` is split the way node splits
  it: only a space separates options, a `"` opens or closes a quoted part, and inside quotes a
  backslash takes the next character literally, so `--import="d\ata:…"` is read as
  `--import=data:…`. The check reads the stored `env` that a request inherits or restores from an
  empty value, and the `NAME=value` words of an `env` command. `RUBYOPT` and `PYTHONSTARTUP` are
  not read, since neither can hand the launcher code (`RUBYOPT` takes `-r` but no `-e`, and
  `PYTHONSTARTUP` runs only in an interactive session). The guard reads every argument, so a
  script's own flag that looks like an inline-script flag (`node server.js -p 3000`,
  `python server.py -c cfg.json`) is refused too. The guard is best-effort and does not cover:
  `npm_config_*` environment variables that npm reads as options, `npx --node-options=…`, Python
  environment variables (`PYTHONWARNINGS` with a dotted category imports a module such as
  `antigravity`, which runs the program named by `BROWSER`, so a Python launcher can still be
  made to run code), `perl -d:Module;code`, interpreters it does not know (`uv run`, `bun`, `php`,
  `pwsh`), and modules that run code (`python -m timeit`). When the program cannot be determined at
  all — an `env`/`-S` chain that cannot be resolved, or a `-S` word list GNU `env` itself could not
  split — the route refuses with `400` too, and a `$` in a `-S` word
  list is refused because the route cannot know the expansion. The refusal
  names the program and the flag:
  `MCP command 'sh' may not be given an inline script (-c); the config API runs a program, not a script`.
  A launcher is not affected: `npx -y pkg`, `uvx pkg`, `node path/server.js`, `python -m pkg`,
  `python path/server.py`, `deno run …` and `docker run …` are all accepted. The check matches
  these program names (case-insensitively, since a file system may be case-insensitive), so a
  wrapped interpreter is still not covered — `timeout 5 sh -c …` and `busybox sh -c …` are not
  refused by this check. This is a guard at the console API's write boundary, not a sandbox: it
  reads the arguments it is given and resolves the programs they name, and a paired caller can
  still store any package the registry offers (`npx -y <package>` is accepted). The stored `args`
  count: a request that sends only a `command` inherits them, and an inherited inline script is
  refused too. Nothing is written when a request is refused.
- **POST response** `200`: `{ "name": "...", "added": true, "count": 3 }`
- **DELETE response** `200`: `{ "name": "...", "removed": true, "count": 2 }`. A name that is not
  configured answers `404 not_found` and saves nothing.
- **Status codes**: `200`, `400`, `401`, `404` (`DELETE` of a name that is not configured), `500`.

### POST / DELETE /api/v1/channels/telegram

Marked experimental in the source. Connects or disconnects a Telegram channel and **restarts
the channel runtime**.

- **POST request**: `{ "bot_token": "...", "allowed_users": ["..."] }`
- **POST response** `200`: `{ "connected": true, "channel": "telegram", "bot_username": "...", "allowed_users": [...], "warning": null, "restarts_runtime": true, "note": "..." }`
- **DELETE response** `200`: `{ "disconnected": true, "channel": "telegram", "restarts_runtime": true }`
- **Status codes**: `200`, `400`, `401`, `500`.

### POST / DELETE /api/v1/channels/discord

Connects, edits or disconnects a Discord channel. The bot token is validated against Discord before
anything is written, and a token that is rejected — or that could not be checked at all — is refused
rather than saved.

- **POST request**: `{ "bot_token": "...", "allowed_users": ["..."], "guild_id": "..." }` — `bot_token`
  may be omitted to edit the allowlist on an already connected channel; `guild_id` may be omitted to
  leave the saved value alone.
- **POST response** `200`: `{ "connected": true, "channel": "discord", "bot_username": null,
  "allowed_users": 2, "warning": null, "restarts_runtime": false, "note": "..." }` — `allowed_users` is a
  count, and `bot_username` is always `null` because the Discord check reports a verdict rather than an
  identity.
- **DELETE response** `200`: `{ "disconnected": true, "channel": "discord", "restarts_runtime": true }`
- **Restarts**: only a changed credential or a changed `guild_id` restarts the channel runtime. An
  allowlist-only edit applies live and must not restart, because the daemon hosts this gateway.
- **Status codes**: `200`, `400`, `401`, `500`.

### POST / DELETE /api/v1/channels/slack

As for Discord, plus Socket Mode. The app-level token is shape-checked and refused when malformed; it is
never probed, because the only real check opens a live socket and `doctor` owns that verdict.

- **POST request**: `{ "bot_token": "xoxb-...", "app_token": "xapp-...", "allowed_users": ["..."],
  "channel_id": "..." }` — every field except `allowed_users` may be omitted to leave the saved value
  alone. An empty `bot_token` or `app_token` also leaves the saved value alone, because `GET /config`
  returns both as empty strings. `DELETE` the channel to remove an app token.
- **POST response** `200`: `{ "connected": true, "channel": "slack", "bot_username": null,
  "allowed_users": 2, "warning": "...", "restarts_runtime": false, "note": "..." }`
- **`warning`**: set when Socket Mode is on and `channel_id` is also set; the bot then ignores
  every channel except that one, while direct messages still reach it. Clear `channel_id` to
  accept every channel. (The helper that produces this string is `socket_mode_channel_filter_caveat`
  in `src/gateway/config_api.rs`.)
- **DELETE response** `200`: `{ "disconnected": true, "channel": "slack", "restarts_runtime": true }`
- **Restarts**: a changed bot token, app token or `channel_id` restarts the runtime; an allowlist-only
  edit does not.
- **Status codes**: `200`, `400`, `401`, `500`.

### POST / DELETE /api/v1/channels/lark

Connects, edits or disconnects a Lark/Feishu channel. The app ID and app secret are validated together
against Lark's tenant-access-token endpoint — the same probe `rantaiclaw setup lark` and `channel doctor`
already share — before anything is written; a rejected or unreachable check is refused rather than saved.

- **POST request**: `{ "app_id": "...", "app_secret": "...", "encrypt_key": "...",
  "verification_token": "...", "allowed_users": ["..."], "use_feishu": false }` — `app_id` and
  `app_secret` may both be omitted to edit the allowlist or region on an already connected channel
  without re-entering the credential pair (one without the other is refused as malformed); `use_feishu`
  may be omitted to leave the saved region alone (D-2: unset, and on a fresh connect, defaults to Lark
  International). `encrypt_key` and `verification_token` may be omitted, and an empty value leaves the
  saved one alone, because `GET /config` returns both as empty strings. `DELETE` the channel to remove
  them.
- **POST response** `200`: `{ "connected": true, "channel": "lark", "app_id": "...",
  "allowed_users": 2, "warning": null, "restarts_runtime": false, "note": "..." }` — `app_id` is a public
  application identifier, not the secret; `app_secret`, `encrypt_key` and `verification_token` never
  appear in the response.
- **`warning`**: set for the same empty/`"*"` allowlist cases as the other channels, and also when the
  `encrypt_key` that ends up stored is set, whether the request carried it or only kept it. This build
  does not decrypt event bodies, so a stored key means the channel refuses to start. Send
  `DELETE /api/v1/channels/lark`, then connect again without the key. An allowlist warning takes
  precedence over this one in the same response.
- **DELETE response** `200`: `{ "disconnected": true, "channel": "lark", "restarts_runtime": true }`
- **Restarts**: only a *changed* app ID, app secret or region restarts the channel runtime — resubmitting
  the same credentials or region does not, because the daemon hosts this gateway. An allowlist-only edit
  applies live through `Channel::apply_allowed_senders`, like the other tier channels.
- **Status codes**: `200`, `400`, `401`, `500`.

### POST / DELETE /api/v1/channels/whatsapp_web

Plan 367. Web-mode WhatsApp is linked by scanning a QR; the gateway mints a fresh session file per link
(`whatsapp-<unix-seconds>.db` under the workspace) so two clients never hold one session (D-3). On
`Connected`, the gateway persists `channels_config.whatsapp_web` with the new session path. `DELETE`
clears the section and schedules the daemon reload; the session file itself is set aside on the next
runtime start, before any listener opens it (plan 364 D-4).

- **POST request** (after a successful pair): `{ "allowed_numbers": ["+15551234567", "*"] }`. Each
  entry is saved the way the runtime compares it with a sender: a number gets a leading `+` if it has
  none, and `*` and `lid:<digits>` stay as they are. Any other entry, such as `1555-0100`, is refused
  with `400` and a `detail` that names it, and nothing is saved. Posting before a pair returns `400`.
- **POST response** `200`: `{ "connected": true, "channel": "whatsapp_web", "allowed_numbers": 1,
  "warning": "...", "restarts_runtime": false, "note": "..." }`. An empty `allowed_numbers` produces
  a `warning` saying the bot denies everyone; a list containing `"*"` produces a warning saying the
  bot responds to any sender.
- **DELETE response** `200`: `{ "disconnected": true, "channel": "whatsapp_web",
  "restarts_runtime": true, "note": "..." }`. The `note` is the same one the other channels carry;
  for an unmanaged daemon it tells the operator to restart `rantaiclaw daemon` themselves.
- **Restarts**: never on a `POST` (allowlist-only edit, applied live through
  `Channel::apply_allowed_senders` like Telegram/Discord/Slack); yes on `DELETE` if the section
  existed.
- **Status codes**: `200`, `400`, `401`, `500`.

### POST /api/v1/channels/whatsapp_web/pair

Plan 367. Server-Sent Events stream of `qr`, `connected`, `timeout`, `failed` events while the
phone scans. The QR is rendered server-side as SVG (plan 364 D-2: QR only; no pair code is sent
to the browser) and never logged. Refused while a `channels_config.whatsapp_web` section is already
configured, and while another pairing is in flight.

- **Request**: `{ "allowed_numbers": ["+15551234567"] }`, saved on `Connected`. The entries follow the
  rule of `POST /api/v1/channels/whatsapp_web`, and one that breaks it is refused with `400` before
  the pairing starts. An empty list is allowed, so an operator can pair first and lock down later.
- **Events**: each is a JSON object with a `type` and the relevant fields. Example QR frame:
  `{"type":"qr","svg":"<svg ...>...</svg>"}`. Example terminal frames: `{"type":"connected",
  "session_path":"/var/lib/rantaiclaw/workspace/whatsapp-1700000000.db","restarts_runtime":true}`,
  `{"type":"timeout"}`, `{"type":"failed","reason":"could not open storage"}`.
- **Window**: the phone has at least three minutes to accept a code, and a code on screen keeps the
  stream open until that code expires, so a scan is never cut off. wa-rs shows the first QR code for
  60 s and each later one for 20 s, and WhatsApp decides how many codes there are; when the last one
  expires the stream ends with `timeout`. Once the phone accepts a code the window stops, and the
  session then has 60 s to connect.
- **`failed` reasons** include the text wa-rs reports when the phone refuses the link, a phone that
  cannot link devices, a connection WhatsApp refuses for good (an outdated client, a temporary ban),
  and an accepted code whose session did not connect in time.
- **PairCode events** are dropped — D-2 says QR only. The browser never receives a pair code.
- **Status codes**: `200` (stream opened), `400` (an `allowed_numbers` entry), `401` (no auth),
  `409` (`already_linked` / `pairing_in_progress`), `500`. The stream itself ends with one of
  `connected`, `timeout`, `failed`; closing the browser drops the pairing on the gateway side so the
  runtime stops trying.
- **Restart**: `connected` is sent once the session and the allowlist are saved and the pairing
  client has disconnected, and it carries `"restarts_runtime": true`: the gateway has scheduled the
  daemon reload, and the channel starts on the new session. A save that fails sends `failed` and
  schedules nothing. If RantaiClaw does not run as a managed service, restart `rantaiclaw daemon`.

## Cron

### GET /api/v1/cron

- **Response** `200`: `{ "jobs": [...], "count": 2, "cron_enabled": true, "scheduler_enabled": true }`
  The two booleans are separate on purpose: jobs can exist while nothing runs them.
- Reads stay open when `[cron].enabled = false` — the listing still answers, and
  `cron_enabled` reports the switch as off.
- **Status codes**: `200`, `401`, `500`.

### POST /api/v1/cron

- Creates a job. An `agent` job requires a non-empty `prompt`.
- **`403` when `approval_owners` is configured**: agent cron jobs cannot be created over HTTP
  in that case, and must come from an owner channel or the CLI. This is deliberate — an HTTP
  caller is not an identified owner.
- **`409` when `[cron].enabled = false`**: `{ "error": "cron_disabled", "detail": "cron is
  disabled by config (cron.enabled=false)" }`. Every mutating cron route refuses the same way.
- **Status codes**: `200`, `400`, `401`, `403`, `409`, `500`.

### PUT / DELETE /api/v1/cron/{id}

- **PUT** updates a job and returns the updated job. A `command` job whose command the
  security policy rejects fails `400` with `command blocked by security policy: <cmd>`.
- **DELETE response** `200`: `{ "id": "...", "deleted": true }`
- **`409` when `[cron].enabled = false`**: `{ "error": "cron_disabled", "detail": "cron is
  disabled by config (cron.enabled=false)" }`.
- The `{id}` is the full job id or a prefix of it (at least 8 characters — the length
  `cron list` prints). A prefix that names several jobs fails `400`
  (`Ambiguous cron job id '<id>': matches N jobs — ...`); an id shorter than 8 characters
  that is not a full id fails `400` (`Cron job id '<id>' is too short: a prefix must be at
  least 8 characters`); an id that names no job fails `404` (`Cron job '<id>' not found`).
- **Status codes**: `200`, `400` (ambiguous or too short an id), `401`, `404` (no such job),
  `409`, `500`.

### POST /api/v1/cron/{id}/run

- Runs a job immediately.
- **Response** `200`: `{ "id": "...", "success": true, "output": "..." }`
- **`409` when `[cron].enabled = false`**: `{ "error": "cron_disabled", "detail": "cron is
  disabled by config (cron.enabled=false)" }`.
- The `{id}` is the full job id or a prefix of it (at least 8 characters): an ambiguous
  prefix or a too-short id fails `400`, an id that names no job fails `404`.
- **Status codes**: `200`, `400` (ambiguous or too short an id, or a job the security policy
  refuses), `401`, `404` (no such job), `409`, `500`.

### GET /api/v1/cron/{id}/runs

- **Response** `200`: `{ "runs": [...], "count": 10 }` — run history, credential-scrubbed
  before storage.
- An id that names no job — or one shorter than 8 characters that is not a full id — answers
  `200` with an empty list (`{ "runs": [], "count": 0 }`), not a `404`: the job has no
  history. A prefix that names several jobs fails `400`
  (`Ambiguous cron job id '<id>': matches N jobs — ...`).
- Reads stay open when `[cron].enabled = false`.
- **Status codes**: `200`, `400` (ambiguous prefix), `401`, `500`.

## Tasks

**These are not under `/api/v1`.** They are mounted at the gateway root, and are listed here
because nothing else documents them.

| Route | Methods |
|---|---|
| `/tasks` | `GET` list, `POST` create |
| `/tasks/{id}` | `GET`, `PUT`, `DELETE` |
| `/tasks/{id}/review` | `POST` |
| `/tasks/{id}/comments` | `GET` list, `POST` add |
| `/tasks/{id}/events` | `GET` |

Handlers live in `src/gateway/task_handlers.rs`. Treat the shapes there as the contract until
this section is filled in against them — this entry exists so the surface is discoverable, and
it is explicitly less detailed than the rest of this page.

## Maintenance

- Every new `/api/v1` route must be added to this reference (and, once plan
  013 lands, get a contract test) as part of the same change that adds it —
  do not let this page drift from `src/gateway/api_v1.rs`.
- If you find a route here whose actual behavior no longer matches what's
  written, that is a documentation bug (or, if the *code* changed
  unintentionally, a regression) — fix the mismatch rather than working
  around it silently.
