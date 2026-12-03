# RantaiClaw Troubleshooting

This guide focuses on common setup/runtime failures and fast resolution paths.

Last verified: **November 6, 2026**.

## Installation / Bootstrap

### `cargo` not found

Symptom:

- bootstrap exits with `cargo is not installed`

Fix:

```bash
./bootstrap.sh --install-rust
```

Or install from <https://rustup.rs/>.

### Missing system build dependencies

Symptom:

- build fails due to compiler or `pkg-config` issues

Fix:

```bash
./bootstrap.sh --install-system-deps
```

### Build fails on low-RAM / low-disk hosts

Symptoms:

- `cargo build --release` is killed (`signal: 9`, OOM killer, or `cannot allocate memory`)
- Build crashes after adding swap because disk space runs out

Why this happens:

- Runtime memory (<5MB for common operations) is not the same as compile-time memory.
- Full source build can require **2 GB RAM + swap** and **6+ GB free disk**.
- Enabling swap on a tiny disk can avoid RAM OOM but still fail due to disk exhaustion.

Preferred path for constrained machines — the installer already prefers a
prebuilt binary and only falls back to source:

```bash
./bootstrap.sh
```

Binary-only mode (fail instead of falling back to a source build):

```bash
./bootstrap.sh --prebuilt-only
```

(`--prefer-prebuilt` still parses but is a deprecated no-op — the binary is the
default already.)

If you must compile from source on constrained hosts:

1. Add swap only if you also have enough free disk for both swap + build output.
1. Limit cargo parallelism:

```bash
CARGO_BUILD_JOBS=1 cargo build --release --locked
```

1. Drop optional default features you don't need. The default set is
   `tui whatsapp-web remote-install kb channel-lark`; build with
   `--no-default-features` plus only what you need to cut compile cost:

```bash
cargo build --release --locked --no-default-features --features tui
```

   Nothing to add to shrink a build — the `hardware` feature was removed
   with the peripherals stack, and the build flags worth considering all
   add weight.

1. Cross-compile on a stronger machine and copy the binary to the target host.

### Build is very slow or appears stuck

Symptoms:

- `cargo check` / `cargo build` appears stuck at `Checking rantaiclaw` for a long time
- repeated `Blocking waiting for file lock on package cache` or `build directory`

Why this happens in RantaiClaw:

- Matrix E2EE stack (`matrix-sdk`, `ruma`, `vodozemac`) is large and expensive to type-check.
- TLS + crypto native build scripts (`aws-lc-sys`, `ring`) add noticeable compile time.
- `rusqlite` with bundled SQLite compiles C code locally.
- Running multiple cargo jobs/worktrees in parallel causes lock contention.

Fast checks:

```bash
cargo check --timings
cargo tree -d
```

The timing report is written to `target/cargo-timings/cargo-timing.html`.

Faster local iteration (when Matrix channel is not needed):

```bash
cargo check
```

This uses the lean default feature set and can significantly reduce compile time.

To build with Matrix support explicitly enabled:

```bash
cargo check --features channel-matrix
```

To build with Matrix + Lark support:

```bash
cargo check --features channel-matrix,channel-lark
```

Lock-contention mitigation:

```bash
pgrep -af "cargo (check|build|test)|cargo check|cargo build|cargo test"
```

Stop unrelated cargo jobs before running your own build.

### `rantaiclaw` command not found after install

Symptom:

- install succeeds but shell cannot find `rantaiclaw`

Fix:

```bash
export PATH="$HOME/.cargo/bin:$PATH"
which rantaiclaw
```

Persist in your shell profile if needed.

## Runtime / Gateway

### I ran onboard and the agent still has no provider

Cause: older builds wrote `onboard`'s answers to `$HOME/.rantaiclaw/config.toml` even when
`RANTAICLAW_CONFIG_DIR` was set, while the agent read the config from the resolved directory. The
answers were saved, but to a file the agent never loaded.

Check whether `RANTAICLAW_CONFIG_DIR` is set in the shell that runs the agent (`echo $RANTAICLAW_CONFIG_DIR`).
If it is, the config the agent reads is `$RANTAICLAW_CONFIG_DIR/config.toml`. Re-run `rantaiclaw onboard` on
this build: it writes that file. Otherwise the agent reads the active profile's
`~/.rantaiclaw/profiles/<name>/config.toml`, and `onboard` writes it there too.

### Startup fails with `openai: OPENAI_API_KEY required` (or anthropic / gemini)

Cause: the config names a provider that cannot start without an API key, and
no key is stored or exported. The usual producer was setup on **v0.20.0-alpha
or earlier**: choosing such a provider and leaving the key prompt empty saved
the pair anyway.

On binaries **after v0.20.0-alpha** this state no longer aborts: the TUI opens,
reports the failure, and drops you into setup — enter a key or switch provider
and the session heals in place. A profile that stores no provider credential
opens the first-run wizard, whose first step is the provider; a profile that
stores one opens provider setup, the surface that repairs it. Setup also refuses
to save the broken combination in the first place.

No provider fails to build for a missing key any more: a standalone gateway
(and the daemon's gateway supervisor) start with an unkeyed rig default
provider (`openai`, `anthropic`, `anthropic-custom:<url>`), the console
stays reachable, and a chat turn answers `400 provider_key_missing` naming
the environment variable to set. Setting the key needs no restart.

On **v0.20.0-alpha and earlier** the same config kills every launch, including
`rantaiclaw setup`. Two manual escapes:

1. Export the provider's key for the session, then repair via setup:

```bash
OPENAI_API_KEY=sk-... rantaiclaw setup provider
```

(PowerShell: `$env:OPENAI_API_KEY="sk-..."; rantaiclaw setup provider`)

2. Or edit `~/.rantaiclaw/profiles/<name>/config.toml` directly: set
   `default_provider` to a provider that runs keyless (for example
   `"openrouter"` or `"ollama"`), save, and relaunch.

### `Gemini API key not found`

Cause: the Gemini provider has no API key. RantaiClaw uses API keys only, so the Gemini CLI
login is not an option any more: `~/.gemini/oauth_creds.json` is never read, and logging in
with the `gemini` CLI does not help.

The request is refused before anything is sent, with the fix in the message:

```
Gemini API key not found. Options:
1. Set GEMINI_API_KEY env var
2. Get an API key from https://aistudio.google.com/app/apikey
3. Run `rantaiclaw onboard` to configure
```

The turn fails at once: the credential is decided locally, before anything is sent, so the refusal
is not retried and no backoff wait sits in front of the message.

Fix it with either one:

```bash
export GEMINI_API_KEY=...   # use a key
```

```bash
rantaiclaw onboard          # or configure a key through the wizard
```

`GOOGLE_API_KEY` works as well, and a key stored in config for `gemini` is used too.

### A provider names a removed subscription login

Cause: the config names a subscription login RantaiClaw no longer has. RantaiClaw uses API
keys only, so the GitHub Copilot, ChatGPT (OpenAI Codex), Gemini CLI, Qwen Code OAuth,
MiniMax OAuth and Anthropic Claude subscription logins were removed.

The daemon starts anyway: the config still loads, the gateway binds and the console serves,
so there is no restart loop. The refusal comes when a request is sent — nothing is sent, the
turn fails at once with the replacement named, and no retry follows:

```
The ChatGPT (OpenAI Codex) login was removed. Use the "openai" provider with an OPENAI_API_KEY instead.
```

`rantaiclaw doctor` names it too:

```
default_provider "openai-codex" names a removed login: The ChatGPT (OpenAI Codex) login was removed. Use the "openai" provider with an OPENAI_API_KEY instead.
```

Fix it by pointing the config at the provider that takes an API key, and setting that key:

| Removed login | Use instead |
|---|---|
| `copilot`, `github-copilot` | another provider — Copilot has no API-key path in RantaiClaw |
| `openai-codex`, `openai_codex`, `codex` | `openai` with `OPENAI_API_KEY` |
| `qwen-code`, `qwen-oauth`, `qwen_oauth` | `qwen` with `DASHSCOPE_API_KEY` |
| `minimax-oauth`, `minimax-oauth-cn`, `minimax-oauth-global` | `minimax` with `MINIMAX_API_KEY` |

A credential placeholder is refused the same way: `api_key = "minimax-oauth"` and
`api_key = "qwen-oauth"` are placeholders, not keys.

The Gemini CLI login is gone as well, and it has no refusal of its own: the Gemini provider
needs an API key — see `Gemini API key not found` above.

### `anthropic: ANTHROPIC_API_KEY required` or `<name>: no credential found`

The Anthropic family found no credential. It checks these sources in order, and
the first one present is used:

1. A key stored in config for the provider name you typed (`[provider_api_keys]`).
2. `ANTHROPIC_API_KEY`.
3. `RANTAICLAW_API_KEY`, then `API_KEY`.

There is no fourth source. RantaiClaw stores no subscription login, so no auth
profile is read, and `ANTHROPIC_OAUTH_TOKEN` is not read either.

The refusal names the provider string you typed. For `anthropic-custom:<url>` it
reads `anthropic-custom:<url>: no credential found — set ANTHROPIC_API_KEY or store
a key in config`, not `anthropic`. Fix it with any one source: export
`ANTHROPIC_API_KEY` or run `rantaiclaw setup provider`.

### `Anthropic setup-tokens are no longer accepted`

Cause: the credential is a Claude subscription setup token, not an API key. The
prefix is the whole rule — an Anthropic API key starts with `sk-ant-api`, a setup
token with `sk-ant-oat` — and the token is never sent.

Fix it with an API key from the Claude Console instead: export
`ANTHROPIC_API_KEY`, or store the key in `config.toml` with
`rantaiclaw setup provider`. The refusal is decided locally, before a request is
built, so it holds on every surface — an `anthropic-custom:<url>` endpoint included.
`rantaiclaw doctor` reports it as a failed credential check rather than as a
missing key.

### `Custom API key not set` from a fallback provider

Cause: a fallback in `reliability.fallback_providers` was reached after the primary
failed, and no key was found for that fallback. The primary's key is never used for a
fallback, so a key stored for the primary does not satisfy it. The message names the
fallback's provider, for example `Custom API key not set`.

Each fallback looks for its key under its own name: the entry in `[provider_api_keys]`
for that name, then its env vars, then `RANTAICLAW_API_KEY` / `API_KEY`. To fix it, store
the key for the fallback itself under `[provider_api_keys]`, keyed by the name written in
`fallback_providers` (lowercased, for example `"custom:http://127.0.0.1:18431/v1"`), or
export that provider's env var. The console's key field stores the key for the active
provider only, so it does not set a fallback's key. Then `agent -m` answers from the fallback and prints a
`note: the reply came from fallback provider ...` line.

### Gateway unreachable

Checks:

```bash
rantaiclaw status
rantaiclaw doctor
```

Verify the active profile's config (`~/.rantaiclaw/profiles/<name>/config.toml`):

- `[gateway].host` (default `127.0.0.1`)
- `[gateway].port` (default `9393`)
- `allow_public_bind` only when intentionally exposing LAN/public interfaces

### Pairing / auth failures on webhook

Checks:

1. Ensure pairing completed (`/pair` flow)
2. Ensure bearer token is current
3. Re-run diagnostics:

```bash
rantaiclaw doctor
```

### `doctor` says the scheduler is unhealthy

Symptom: the `daemon.scheduler` row of `rantaiclaw doctor` reads
`unhealthy — see daemon logs`. The daemon is running, but its scheduler component
reported `error`, so scheduled jobs are not being picked up. The row is a `Fail` verdict,
so `rantaiclaw doctor` exits non-zero — as it does for every check that fails,
`config.schema` among them.

Cause: the scheduler component failed inside the daemon — its poll query could not read
the cron store, or the component exited and the supervisor could not keep it running.

Checks:

```bash
rantaiclaw cron list
journalctl --user -u rantaiclaw.service -f   # Linux
```

Recovery: fix what the log names (a locked or unreadable cron store, a failing job), then
re-run `rantaiclaw doctor`. The row reports the same verdict as the TUI's `/doctor`
panel, so the two cannot disagree.

### `doctor` says the daemon is not running

Symptom: the `daemon.scheduler` row reads "daemon not running". The row reads that way
whenever the daemon's state file is absent — and also when it exists but is older than
about 15 seconds, which is what a crashed daemon leaves behind.

Checks:

```bash
rantaiclaw service status
ls -l ~/.rantaiclaw/profiles/<name>/daemon_state.json
```

The state file sits next to the active profile's `config.toml`.

Recovery: start the daemon (`rantaiclaw service start`, or `rantaiclaw daemon` for a
foreground run). If a stale state file is left behind, the daemon removes it on a
clean exit; a file that survives a crash is stale by definition and never reads as
healthy.

### `doctor` says the service unit runs another binary

Symptom: the `daemon.registration` row says the unit "runs <path> — not this binary
(<path>)". The unit that answered belongs to a different installation — for example a
release build in `/usr/local/bin` while you just ran a build in `~/.cargo/bin`.

Cause: `rantaiclaw service install` writes the unit with the path of the binary that
was running at install time. Running a different build afterwards leaves the unit
pointing at the old one.

Recovery: re-install the unit from the binary you actually want to run:

```bash
rantaiclaw service install
rantaiclaw service start
```

The row names the manager it asked (`systemd (user)`, `launchd`) and the unit it
asked for (`rantaiclaw.service`, `rantaiclaw@<profile>.service`), so it says which
installation it looked at rather than reporting any unit called `rantaiclaw` as
yours.

### `doctor` says the binary the unit runs could not be verified

Symptom: the `daemon.registration` row says the binary the unit runs "could not be
verified — not confirmed as this installation". The unit is registered and the manager
names it, but the manager named no executable the check could compare, so the unit may
well belong to another installation. The check reports what it found instead of claiming
a registration.

Cause: the manager reported the unit without an `ExecStart` path the check could read, or
the binary running `doctor` could not resolve its own path.

Checks:

```bash
systemctl --user show rantaiclaw.service --property=ExecStart
```

The unit is `rantaiclaw.service`, or `rantaiclaw@<profile>.service` on a host that
follows the daemon's templated name.

Recovery: read the `ExecStart` path and see which binary it names. If it names another
installation's binary, run `rantaiclaw service install` to point the unit at this one.

### `doctor` says the registration status is unknown

Symptom: the `daemon.registration` row says "the user service manager did not answer;
registration status unknown". The service manager did not answer at all, so the unit's
presence is unknown — neither registered nor absent.

Cause: the query against the user service manager went unanswered. A host without a
reachable user session bus answers `systemctl --user status` with exit code 1, and the
check reads that answer as "nothing can be proven" rather than as "no unit".

Checks:

```bash
systemctl --user status rantaiclaw.service
```

Recovery: run `doctor` in a session the user manager serves. The check cannot say
whether the unit is installed until `systemctl --user status` answers.

### API chat succeeds but no session appears

Checks:

```bash
rantaiclaw session list
curl -s http://127.0.0.1:9393/api/v1/sessions
```

Expected behavior:

- `POST /api/v1/agent/chat` records a completed turn with `source = "api"`.
- The session contains the user message, assistant response, derived title, and end timestamp.

If chat succeeds but persistence fails, the gateway logs a warning and still returns the completed response. Verify the RantaiClaw data directory is writable and that the active profile's `sessions.db` (`~/.rantaiclaw/profiles/<name>/sessions/sessions.db`) is not locked by another long-running process.

### Markdown notes are missing after the upgrade to sqlite

Symptom:

- the log shows `failed to back up markdown memory before migrating the config to sqlite` or `markdown memory import failed; the config still loads as sqlite`
- the agent does not recall notes that were in `MEMORY.md` or `memory/*.md`

Cause:

- The one-time import of the markdown notes into `brain.db` did not finish. A failed backup leaves `<workspace>/memory/migrations/PENDING`, and a failed import leaves a backup directory without an `IMPORTED` marker. Both retry on every start.

Fix:

```bash
ls <workspace>/memory/migrations/
```

- Fix the cause named in the logged `error` field, then restart. The import retries by itself and removes `PENDING` once it succeeds.
- The runtime does not delete the live `MEMORY.md` and `memory/*.md`, and a complete backup directory (`markdown-<timestamp>-<pid>/`, with a `BACKUP_COMPLETE` marker) holds copies of them and of `brain.db`. Copy notes back from there if you need them sooner.
- To stop a failed backup from retrying, set `[memory] backend = "sqlite"` in the config, remove a `[storage.provider.config] provider = "markdown"` line if either is there, and delete `PENDING`. The on-disk config may still name `markdown`, so check the file. While it does, deleting `PENDING` alone does not stop the retry, because the next start makes the backup again and writes `PENDING` again. The notes are then not imported.
- To stop a failed import from retrying, create an empty `IMPORTED` file in that backup directory (`touch <backup directory>/IMPORTED`), and delete `PENDING` if it exists. Deleting `PENDING` alone does not stop it, because every start imports each complete backup that has no `IMPORTED` marker.

See [One-time markdown memory import](../operations/runbook.md#one-time-markdown-memory-import) for the markers.

### `skills install-deps` download extraction fails

Checks:

```bash
rantaiclaw skills list
rantaiclaw skills install-deps <skill>
which tar
which unzip
```

`download` recipes use system `tar` for `tar.gz`/`tgz` archives and system `unzip` for `zip` archives. Extraction is rejected if archive entries use absolute paths or `..` traversal. For a rejected archive, inspect the skill with:

```bash
rantaiclaw skills inspect <slug>
```

### TUI says "copied N lines" but the clipboard is empty

The TUI copies drag-selected chat text with Ctrl+C using OSC 52, a terminal
escape sequence — the app cannot confirm delivery, so an unsupporting terminal
fails silently.

Terminal support in one line: Windows Terminal, iTerm2, kitty, alacritty,
WezTerm, and tmux ≥ 3.3 (`set -g set-clipboard on`) implement OSC 52;
GNOME Terminal and other VTE-based terminals do not.

On an unsupporting terminal, use native selection instead: hold **Shift**
while dragging (Option on iTerm2) — the terminal bypasses the TUI's mouse
capture and its normal copy shortcut works. Native selection copies the
screen as-is, so the pane border `│` and wrapped line breaks come along.

### `ssh` refuses to connect: the known-hosts file

Symptom:

- the `ssh` tool reports `ssh server key for <host>:<port> changed: ...`
- the `ssh` tool reports `ssh known-hosts file ... cannot be read`, `ssh known-hosts file ... is not valid JSON` or `ssh known-hosts file ... cannot be written`

The `ssh` tool verifies the server key of every host it connects to against
`~/.rantaiclaw/ssh_known_hosts.json` in the RantaiClaw data root. The file holds
one entry per endpoint, written as `host:port`, and the SHA256 fingerprint of the
key that endpoint presented:

```json
{
  "host.example.com:22": "<sha256 fingerprint>"
}
```

A host that is not on record is pinned on first contact, and the store is written
atomically: a temporary file in the same directory is written, flushed and renamed
over the target, so an interrupted write leaves either the old file or the new one
and never a half-written store under the target name. A new store is created with
mode `0600`; an existing store keeps the mode it has. A store that does not exist
yet is the normal first-contact case, not an error.

No flag, config key or environment variable skips the check. A connection that
cannot be verified is refused, and the message names the reason. Five refusals
exist:

**The server key changed.**

```
ssh server key for {endpoint} changed: stored {stored_id}, presented {presented_id}; the known-hosts file {path} was left unchanged - if the change is expected, remove the entry for {endpoint} from {path} deliberately before connecting again
```

The host on record presents a different key than the one stored for it. A rebuilt
host, a rotated key and a host that is not the host you meant all look like this,
so confirm the new key out of band before you accept it. The stored entry is left
unchanged.

If the change is expected, remove that one endpoint's line from the file on
purpose and connect again; the next connection pins the key the host presents now.
The other entries are not affected.

**The file is not valid JSON.**

```
ssh known-hosts file {path} is not valid JSON ({error}); it was left untouched - repair it or remove it before connecting again
```

The store could not be parsed. The file was left byte for byte as it was, so no
pinned host was lost. Repair the JSON, or move the file aside, then connect again.
Moving it aside starts an empty store, so every host is pinned again on its next
connection, to whatever key it presents then.

**The file cannot be read.**

```
ssh known-hosts file {path} cannot be read ({error}); fix the file or the directory that holds it, then connect again
```

The store exists but could not be read. The usual causes are permissions on the
file or on the directory that holds it. Fix the file or the directory, then
connect again.

**The file cannot be written.**

```
ssh known-hosts file {path} cannot be written ({error}); fix the file or the directory that holds it, then connect again
```

The host could not be pinned, so the connection was refused on purpose rather than
run with an unpinned key. The usual causes are a read-only file, a directory that
is not writable, and a full disk. Make the file and the directory that holds it
writable, then connect again.

**The server presents a certificate host key.**

```
ssh server key for {endpoint} is an OpenSSH certificate; this client pins plain public keys only and accepts no certificate host keys - the known-hosts file {path} was left unchanged
```

The endpoint presents an OpenSSH certificate instead of a plain public key. This
client pins plain public keys only, so the connection is refused and nothing is
pinned; certificates were never accepted here.

A host that is on record and presents the same key connects exactly as before: the
store is not rewritten, its permissions are not changed, and nothing is printed.

Inspect the store with:

```bash
cat ~/.rantaiclaw/ssh_known_hosts.json
```

## Channel Issues

### Telegram conflict: `terminated by other getUpdates request`

Cause:

- multiple pollers using same bot token

Fix:

- keep only one active runtime for that token
- stop extra `rantaiclaw daemon` / `rantaiclaw channel start` processes

### Channel unhealthy in `channel doctor`

Checks:

```bash
rantaiclaw channel doctor
```

Then verify channel-specific credentials + allowlist fields in config.

### Channel connects, `channel doctor` passes, but nothing arrives

For the three HMAC-verified webhook channels, a **missing inbound secret
disables the endpoint** — the gateway returns `401` before parsing the body, so
the channel looks healthy from every other angle:

| Channel | Required secret | Log line |
|---|---|---|
| WhatsApp (Cloud API) | `app_secret` / `RANTAICLAW_WHATSAPP_APP_SECRET` | `WhatsApp webhook rejected: no app secret configured.` |
| Linq | `signing_secret` / `RANTAICLAW_LINQ_SIGNING_SECRET` | `Linq webhook rejected: no signing secret configured.` |
| Nextcloud Talk | `webhook_secret` / `RANTAICLAW_NEXTCLOUD_TALK_WEBHOOK_SECRET` | `Nextcloud Talk webhook rejected: no webhook secret configured.` |

See [Channels reference §2](../reference/channels.md#2-delivery-modes-at-a-glance)
for which channels have an inbound endpoint at all.

### The agent replies but refuses every privileged tool

This is the approval model, not the transport. With no `approval_owners`
configured, nobody can approve, so approval-required tools auto-deny. Add an
owner — do not reach for `autonomous_tools = true`, which removes the gate for
everyone on the channel.

See [Per-role channel permissions](../security/per-role-permissions.md) and
[Channels reference §4b](../reference/channels.md#4b-approval-and-roles).

## Service Mode

### Service installed but not running

Checks:

```bash
rantaiclaw service status
```

Recovery:

```bash
rantaiclaw service stop
rantaiclaw service start
```

Linux logs:

```bash
journalctl --user -u rantaiclaw.service -f
```

### Agent can't find a CLI tool (e.g. `kubectl`) as a service, but it worked in the TUI

Symptom: a shell command the agent runs fine when you launch `rantaiclaw` interactively
reports "not found" / "not set up" once you run it via `rantaiclaw service install` + `start`.
Provider keys, Telegram owner, and other config-stored settings still work — only the shell
tool is affected.

Cause: a systemd `--user` service starts with a minimal `PATH` that omits user-local bin
directories (`~/.local/bin`, `~/.cargo/bin`, `~/.nvm/…`) where operator-installed tools like
`kubectl` usually live. Your interactive shell has them; the bare service does not.

Fix: `service install` captures your current working directory and `PATH` into the unit, so
reinstalling from a shell where the tool is on `PATH` resolves it:

```bash
which kubectl                 # confirm the tool is on your interactive PATH
rantaiclaw service install    # re-run from that shell to capture PATH + working directory
rantaiclaw service start
```

Or add a drop-in without reinstalling:

```bash
systemctl --user edit rantaiclaw.service
# [Service]
# Environment=PATH=/home/<you>/.local/bin:/usr/local/bin:/usr/bin:/bin:/snap/bin
# WorkingDirectory=/home/<you>/<your-project>
systemctl --user restart rantaiclaw.service
```

Caveat: the shell tool forwards only an allowlist of environment variables. A default
`~/.kube/config` is found via `HOME` and works; a custom `KUBECONFIG` path is **not** currently
forwarded to shell commands — point kubectl at the default location or symlink your config there.

### `update` says "`cosign` is not on PATH" although winget shows it installed

Symptom:

- `rantaiclaw update` exits with `` `cosign` is not on PATH, so the signature could not be checked ``, but `winget list sigstore.cosign` shows the package installed.

Check:

```powershell
where.exe cosign
```

If `where.exe cosign` finds nothing even though the package is listed, look in the winget package directory for `cosign-windows-amd64.exe` and put a copy named `cosign.exe` on PATH:

```powershell
$pkg = Get-ChildItem "$env:LOCALAPPDATA\Microsoft\WinGet\Packages" -Recurse -Filter "cosign-windows-amd64.exe" -ErrorAction SilentlyContinue | Select-Object -First 1
Copy-Item $pkg.FullName "$env:LOCALAPPDATA\Microsoft\WindowsApps\cosign.exe"
```

The fix is a `cosign.exe` on PATH, not `--allow-unverified` (which only skips verification).

## Web Console (`ui`)

### `ui start` says node is required

Symptom:

- `ui start` exits with `` `node` is required to run the web console (Node >= 18.18) — install Node.js and retry ``

Why this happens:

- `ui install` downloads a signed prebuilt claw-ui release and `ui start` serves it directly with `node server.js` — there is no on-machine `npm`/`bun` build step anymore, so Node.js itself is the only runtime prerequisite left.

Fix:

- Install Node.js **18.18+** (20 LTS recommended) from <https://nodejs.org/> or your package manager, then re-run:

```bash
rantaiclaw ui start
```

### `ui install` refuses to verify the release

Symptom:

- `ui install` exits with a SHA256 mismatch, or `no cosign signature published for <tag> — refusing to install an unsigned console artifact (possible tampering)`

Why this happens:

- `ui install` verifies SHA256 then cosign, in that order, before extracting anything. claw-ui is signed from its first release, and the binary self-updater's signing history is irrelevant: every release this project has ever made carries a cosign bundle, so a missing bundle fails closed on both paths. `enforce_cosign` also refuses `cosign` not being on `PATH`; the only way past is `--allow-unverified`.

Fix:

- Do not bypass this check. Confirm you're pulling the intended `--ref` (release tag) and that no proxy/mirror is altering the download. If `cosign` itself isn't installed locally, install cosign (<https://docs.sigstore.dev/system_config/installation/>) for the full guarantee — `--allow-unverified` skips verification only because the operator explicitly asked for an unsafe SHA-only run.

### Every panel says `Gateway unreachable … — unexpected_host`

Symptom:

- The console loads, but chat and every panel show `Gateway unreachable. Start the agent gateway, then retry — unexpected_host.` Restarting the gateway changes nothing. Typically appears right after a UI upgrade, when the console is opened via a LAN address or a DNS name instead of `localhost`.

Why this happens:

- The 403 comes from the console's own request proxy, not from the gateway. claw-ui v0.3.18 added a `Host`-header allowlist to block DNS-rebinding attacks, and its default only covered `localhost`/loopback — so a console opened at `http://<lan-ip>:3939` was silently locked out.

Fix:

- Upgrade the console to claw-ui **v0.3.19** or later (`rantaiclaw ui update`): IP-literal hosts (LAN addresses included) are always served, no configuration needed. An IP in the `Host` header cannot be a DNS-rebinding vector — the attack requires a DNS name.
- Only if you reach the console by a **DNS name** (a tunnel domain, `console.lan`): list it explicitly, then restart the console:

```bash
RANTAICLAW_UI_ALLOWED_HOSTS=console.lan rantaiclaw ui start
```

## Legacy Installer Compatibility

Both still work:

```bash
curl -fsSL https://raw.githubusercontent.com/RantAI-dev/RantAIClaw/main/scripts/bootstrap.sh | bash
curl -fsSL https://raw.githubusercontent.com/RantAI-dev/RantAIClaw/main/scripts/install.sh | bash
```

`install.sh` is a compatibility entry and forwards/falls back to bootstrap behavior.

## Still Stuck?

Collect and include these outputs when filing an issue:

```bash
rantaiclaw --version
rantaiclaw status
rantaiclaw doctor
rantaiclaw channel doctor
```

Also include OS, install method, and sanitized config snippets (no secrets).

## Related Docs

- [operations-runbook.md](../operations/runbook.md)
- [one-click-bootstrap.md](one-click-bootstrap.md)
- [channels-reference.md](../reference/channels.md)
- [network-deployment.md](../operations/network-deployment.md)
