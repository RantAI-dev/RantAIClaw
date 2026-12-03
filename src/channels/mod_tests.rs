//! Tests for the dispatch core that stayed in `mod.rs`.
//!
//! Split out verbatim (plan 121, row 10). They still see the module's
//! private items through `use super::*`, so nothing was widened to move
//! them; only the file boundary changed.

/// The seam moved from a central `match` on the channel name to a trait
/// method. The default must stay `None`: telling a channel that cannot
/// deliver an attachment that it can makes the model emit markers the user
/// sees as literal text.
#[test]
fn delivery_instructions_default_is_none() {
    use crate::channels::traits::Channel;

    // The instruction names the workspace path, so asking for it needs one. Any
    // path does: the text is built from it and nothing is read off disk.
    let workspace = std::path::Path::new("/ws/rantaiclaw");

    // Mattermost has no upload path, so it still takes the default and must
    // not claim otherwise. Slack held this position until it gained one.
    let mattermost = crate::channels::mattermost::MattermostChannel::new(
        "https://mm.example.com".into(),
        "t".into(),
        Some("c".into()),
        vec!["*".into()],
        true,
        false,
    );
    assert!(
        mattermost.delivery_instructions(workspace).is_none(),
        "a channel that cannot deliver media must not claim it can"
    );

    // Slack gained an upload path alongside this change; the pin moved with it
    // rather than ahead of it.
    let slack = crate::channels::slack::SlackChannel::new(
        "xoxb-placeholder".into(),
        None,
        vec!["*".into()],
    );
    assert!(
        slack
            .delivery_instructions(workspace)
            .is_some_and(|t| t.contains("[IMAGE:")),
        "Slack can deliver attachments now and must say so"
    );

    let discord = crate::channels::discord::DiscordChannel::new(
        "t".into(),
        None,
        vec!["*".into()],
        false,
        false,
    );
    assert!(
        discord
            .delivery_instructions(workspace)
            .is_some_and(|t| t.contains("[IMAGE:")),
        "Discord can deliver attachments and must say so"
    );

    let telegram =
        crate::channels::telegram::TelegramChannel::new("t".into(), vec!["*".into()], false);
    let instructions = telegram
        .delivery_instructions(workspace)
        .expect("Telegram can deliver media");
    assert!(instructions.contains("[IMAGE:"));

    // Lark can upload attachments; this pin must move whenever a channel's
    // upload path ships, or the override can sit stale while the trait
    // default silently takes over.
    let lark = crate::channels::lark::LarkChannel::new(
        "cli_placeholder".into(),
        "secret".into(),
        "token".into(),
        None,
        vec!["*".into()],
    );
    assert!(
        lark.delivery_instructions(workspace)
            .is_some_and(|t| t.contains("[IMAGE:")),
        "Lark can deliver attachments and must say so"
    );

    // Behaviour-preserving: the prompt is assembled exactly as the central
    // `match` assembled it.
    let with = prompt::build_channel_system_prompt(
        "BASE",
        "telegram",
        "1",
        false,
        false,
        Some(instructions.as_str()),
        &[],
    );
    assert!(with.starts_with("BASE\n\n"));
    assert!(with.contains("[DOCUMENT:"));
    let without =
        prompt::build_channel_system_prompt("BASE", "irc", "#room", false, false, None, &[]);
    assert!(!without.contains("[DOCUMENT:"));
}

/// Threading moves WHERE replies appear, so the switch has to work — and it
/// is enforced in one place, from a map built here.
#[test]
fn thread_replies_opt_out_disables_threading() {
    use crate::config::schema::{ChannelsConfig, MattermostConfig};

    let mut cc = ChannelsConfig::default();
    assert!(cc.thread_replies, "threading ships on");
    let on = routing::channel_thread_replies(&cc);
    assert_eq!(on.get("discord"), Some(&true));
    assert_eq!(on.get("telegram"), Some(&true));

    // The shared default turns every channel off at once.
    cc.thread_replies = false;
    let off = routing::channel_thread_replies(&cc);
    assert_eq!(off.get("discord"), Some(&false));
    assert_eq!(off.get("slack"), Some(&false));

    // A per-channel key overrides the shared default in both directions.
    cc.mattermost = Some(MattermostConfig {
        url: "https://mm.example.com".into(),
        bot_token: "token".into(),
        channel_id: Some("chan".into()),
        allowed_users: vec!["*".into()],
        thread_replies: Some(true),
        mention_only: None,
    });
    let overridden = routing::channel_thread_replies(&cc);
    assert_eq!(
        overridden.get("mattermost"),
        Some(&true),
        "the per-channel key wins over the shared default"
    );
    assert_eq!(overridden.get("discord"), Some(&false));

    cc.thread_replies = true;
    if let Some(mm) = cc.mattermost.as_mut() {
        mm.thread_replies = Some(false);
    }
    let overridden = routing::channel_thread_replies(&cc);
    assert_eq!(overridden.get("mattermost"), Some(&false));
    assert_eq!(overridden.get("discord"), Some(&true));
}

/// Every channel keeps its allowlist gate inside the polling loop that
/// `listen()` runs, and no test enters that loop — the gate line can be
/// deleted with the whole suite still green. Slack's and Discord's are
/// extracted into a callable function (`classify_inbound`, behaviourally
/// tested in each channel's own file); the rest
/// cannot be reached without a fake transport per channel, so this asserts
/// the wiring by source position instead: the gate call must be present in
/// the function that receives messages, and `listen()` must reach that
/// function. It is deliberately weaker than a behavioural test — it proves
/// the call exists, not that it decides anything. The per-channel
/// `is_*_allowed` unit tests cover the decision.
#[test]
fn every_channel_listen_path_calls_its_allowlist_gate() {
    // (channel, source, fn that receives messages, gate call in it,
    //  call chain from `listen()` down to that fn — empty when the gate is
    //  in listen itself, one entry per hop when listen delegates)
    let wiring: &[(&str, &str, &str, &str, &[&str])] = &[
        (
            "dingtalk",
            include_str!("dingtalk.rs"),
            // The frame loop is a named future since the wait point gained a
            // cancellation test, so `listen` delegates to it; the gate runs
            // per frame inside that loop.
            "fn run_frame_loop<",
            "self.is_user_allowed(",
            &["self.run_frame_loop("],
        ),
        (
            "discord",
            include_str!("discord.rs"),
            "fn classify_inbound(",
            "self.is_user_allowed(",
            // Two hops since outbound attachments split `send`: `listen` now
            // delegates to `listen_inner`, which is where the gate is reached.
            &["self.listen_inner(", "self.classify_inbound("],
        ),
        (
            "imessage",
            include_str!("imessage.rs"),
            "fn listen(",
            "self.is_contact_allowed(",
            &[],
        ),
        (
            "irc",
            include_str!("irc.rs"),
            "fn run_session(",
            "self.is_user_allowed(",
            &["self.run_session("],
        ),
        (
            "lark (websocket)",
            include_str!("lark.rs"),
            "fn listen_ws(",
            "self.is_user_allowed(",
            &["self.listen_ws("],
        ),
        (
            // The webhook half gates inside `parse_event_payload`, which the
            // axum handler calls; `listen_http` only mounts the router.
            "lark (webhook)",
            include_str!("lark.rs"),
            "fn parse_event_payload(",
            "self.is_user_allowed(",
            &[],
        ),
        (
            "matrix",
            include_str!("matrix.rs"),
            "fn listen(",
            "MatrixChannel::is_sender_allowed(",
            &[],
        ),
        (
            "mattermost",
            include_str!("mattermost.rs"),
            "fn listen(",
            "self.is_user_allowed(",
            &[],
        ),
        // QQ gates once, inside the gateway session `listen` hands everything
        // to: both event shapes reach it through `Self::classify_inbound` in
        // that one body, pinned by its argument name. That both event types
        // reach `classify_inbound` is covered by the `classify_inbound_*`
        // unit tests in `qq.rs`.
        (
            "qq",
            include_str!("qq.rs"),
            "fn run_ws_session<",
            "self.is_user_allowed(&routed.sender)",
            &["self.run_ws_session("],
        ),
        (
            "signal",
            include_str!("signal.rs"),
            "fn process_envelope(",
            "self.is_sender_allowed(",
            &["self.process_envelope("],
        ),
        // Slack has two transports and `listen` picks between them, so both
        // routes down to the gate are pinned. `.handle_inbound(` is written
        // without a receiver because rustfmt puts `self` on its own line in
        // the polling arm.
        (
            "slack (socket mode)",
            include_str!("slack.rs"),
            "fn classify_inbound(",
            "self.is_user_allowed(",
            &[
                "self.listen_inner(",
                "self.listen_socket_mode(",
                ".handle_inbound(",
                "self.classify_inbound(",
            ],
        ),
        (
            "slack (polling)",
            include_str!("slack.rs"),
            "fn classify_inbound(",
            "self.is_user_allowed(",
            &[
                "self.listen_inner(",
                "self.listen_polling(",
                ".handle_inbound(",
                "self.classify_inbound(",
            ],
        ),
        (
            "telegram",
            include_str!("telegram.rs"),
            "fn parse_update_message(",
            "self.is_any_user_allowed(",
            &["self.parse_update_message("],
        ),
        (
            "whatsapp_web",
            include_str!("whatsapp_web.rs"),
            "fn listen(",
            "Self::allow_inbound(",
            &[],
        ),
    ];

    for (channel, src, receiver, gate, hops) in wiring {
        let production = production_half(src);
        let body = fn_body(production, receiver)
            .unwrap_or_else(|| panic!("{channel}: `{receiver}` not found in production code"));
        assert!(
            body.contains(gate),
            "{channel}: `{receiver}` no longer calls `{gate}` — an inbound \
                 message can reach the agent without passing the allowlist"
        );
        let mut caller = "fn listen(".to_string();
        for hop in *hops {
            let caller_body = fn_body(production, &caller)
                .unwrap_or_else(|| panic!("{channel}: `{caller}` not found in production code"));
            assert!(
                caller_body.contains(hop),
                "{channel}: `{caller}` no longer reaches `{hop}`, so the gate \
                     asserted above is on a dead path"
            );
            caller = format!("fn {}(", callee_name(hop));
        }
    }
}

/// Every production `listen` path reads the `CancellationToken` it is handed.
///
/// Shutdown is cooperative: the supervisor cancels the token and gives the
/// listener `LISTENER_SHUTDOWN_GRACE` to finish its own teardown before the
/// future is dropped. A path that never reads the token cannot use that
/// grace — it dies by the drop, with no WebSocket close frame and no IRC
/// `QUIT`, and a channel serving HTTP keeps serving until its socket closes
/// on its own. The path is walked hop by hop the way
/// [`every_channel_listen_path_calls_its_allowlist_gate`] walks it, because
/// the read usually lives below `listen` itself: `cli` reads it in the stdin
/// loop, `irc` three hops down in `wait_for_server_line`.
///
/// Comments and string literals are masked before the search, so a read that
/// only exists in a comment cannot satisfy it. One row's verdict is the
/// opposite: `whatsapp_web`'s feature-off stub takes the token as `_cancel`,
/// never waits on it, and bails at once, so a build without the feature
/// fails loudly instead of hanging a listener that cannot run.
/// One row of [`every_production_listen_path_reads_its_cancellation_token`]:
/// (channel, source, entry signature, which occurrence of that signature,
/// whether the path must read the token, call sites from the entry down).
type ListenPathRow = (
    &'static str,
    &'static str,
    &'static str,
    usize,
    bool,
    &'static [&'static str],
);

#[test]
fn every_production_listen_path_reads_its_cancellation_token() {
    // (channel, source, entry signature, which occurrence of that signature —
    //  `whatsapp_web.rs` declares `listen` twice —, whether the path must read
    //  the token, call sites from the entry down, one per hop)
    let paths: &[ListenPathRow] = &[
        (
            "cli",
            include_str!("cli.rs"),
            "fn listen(",
            1,
            true,
            &["run_stdin_loop("],
        ),
        (
            "dingtalk",
            include_str!("dingtalk.rs"),
            "fn listen(",
            1,
            true,
            &["self.run_frame_loop("],
        ),
        (
            "qq",
            include_str!("qq.rs"),
            "fn listen(",
            1,
            true,
            &["self.run_ws_session("],
        ),
        (
            "imessage",
            include_str!("imessage.rs"),
            "fn listen(",
            1,
            true,
            &["Self::wait_for_next_poll("],
        ),
        (
            "irc",
            include_str!("irc.rs"),
            "fn listen(",
            1,
            true,
            &["self.run_session(", ".wait_for_server_line("],
        ),
        (
            "telegram",
            include_str!("telegram.rs"),
            "fn listen(",
            1,
            true,
            &[],
        ),
        (
            "mattermost",
            include_str!("mattermost.rs"),
            "fn listen(",
            1,
            true,
            &[],
        ),
        (
            "matrix",
            include_str!("matrix.rs"),
            "fn listen(",
            1,
            true,
            &[],
        ),
        (
            "signal",
            include_str!("signal.rs"),
            "fn listen(",
            1,
            true,
            &[],
        ),
        (
            "discord",
            include_str!("discord.rs"),
            "fn listen(",
            1,
            true,
            &["self.listen_inner("],
        ),
        (
            "slack (socket mode)",
            include_str!("slack.rs"),
            "fn listen(",
            1,
            true,
            &["self.listen_inner(", "self.listen_socket_mode("],
        ),
        (
            "slack (polling)",
            include_str!("slack.rs"),
            "fn listen(",
            1,
            true,
            &["self.listen_inner(", "self.listen_polling("],
        ),
        (
            "lark (websocket)",
            include_str!("lark.rs"),
            "fn listen(",
            1,
            true,
            &["self.listen_ws("],
        ),
        (
            "lark (webhook)",
            include_str!("lark.rs"),
            "fn listen(",
            1,
            true,
            &["self.listen_http("],
        ),
        (
            "whatsapp",
            include_str!("whatsapp.rs"),
            "fn listen(",
            1,
            true,
            &[],
        ),
        (
            "whatsapp_web (websocket)",
            include_str!("whatsapp_web.rs"),
            "fn listen(",
            1,
            true,
            &[],
        ),
        (
            "whatsapp_web (feature-off stub)",
            include_str!("whatsapp_web.rs"),
            "fn listen(",
            2,
            false,
            &[],
        ),
        (
            "email",
            include_str!("email_channel.rs"),
            "fn listen(",
            1,
            true,
            &["self.listen_with_idle("],
        ),
        ("linq", include_str!("linq.rs"), "fn listen(", 1, true, &[]),
        (
            "nextcloud talk",
            include_str!("nextcloud_talk.rs"),
            "fn listen(",
            1,
            true,
            &[],
        ),
    ];

    // The three spellings a token read takes in this tree: a `select!` arm,
    // an `await` on the future, and the synchronous check.
    const TOKEN_READS: [&str; 3] = [
        "cancel.cancelled()",
        ".cancelled().await",
        "cancel.is_cancelled()",
    ];
    // A leading underscore is the listener being handed the token and
    // ignoring it — what a path must never do when it claims to read.
    const DISCARDED: &str = "_cancel: tokio_util::sync::CancellationToken";

    for (channel, src, entry, occurrence, must_read, hops) in paths {
        let (masked, _) = mask_comments_and_literals(production_half(src));
        let production =
            String::from_utf8(masked).expect("masking only replaces bytes with spaces");

        let mut body = fn_body_nth(&production, entry, *occurrence).unwrap_or_else(|| {
            panic!("{channel}: `{entry}` (occurrence {occurrence}) not found in production code")
        });
        let mut path = vec![body];
        for hop in *hops {
            assert!(
                body.contains(hop),
                "{channel}: the listen path no longer reaches `{hop}`, so a token \
                 read behind that call would not be on the path any more"
            );
            let callee = callee_name(hop);
            // Generic callees declare `async fn run_stdin_loop<R>(…)`, whose
            // header the `fn {callee}(` form cannot match; the paren-less one can.
            body = fn_body_nth(&production, &format!("fn {callee}("), 1)
                .or_else(|| fn_body_nth(&production, &format!("fn {callee}"), 1))
                .unwrap_or_else(|| {
                    panic!(
                        "{channel}: `{callee}` is called by the listen path but \
                         has no definition in production code"
                    )
                });
            path.push(body);
        }

        let path_source: String = path.concat();
        let reads_token = TOKEN_READS
            .iter()
            .any(|needle| path_source.contains(needle));
        let discards_token = path_source.contains(DISCARDED);

        if *must_read {
            assert!(
                reads_token,
                "{channel}: nothing on the listen path reads the cancellation \
                 token, so shutdown waits out `LISTENER_SHUTDOWN_GRACE` and \
                 then drops the listener with no teardown of its own"
            );
            assert!(
                !discards_token,
                "{channel}: a function on the listen path takes the token as \
                 `_cancel`, so the read asserted above can only be another \
                 token's while this one is ignored"
            );
        } else {
            // The feature-off stub's verdict: take the token, never wait on
            // it, refuse to start. Bailing keeps a build without the feature
            // failing loudly instead of hanging.
            assert!(
                discards_token,
                "{channel}: the feature-off stub must take the token as `_cancel` \
                 and refuse to start, so a build without the feature fails loudly"
            );
            assert!(
                !reads_token,
                "{channel}: the feature-off stub must not wait on the token; it \
                 has no listener to cancel"
            );
            assert!(
                path_source.contains("bail"),
                "{channel}: the feature-off stub must refuse to start rather \
                 than return success"
            );
        }
    }
}

/// F-15. Pairing replies (`/bind`, `/claim`) used to be sent to the raw
/// event chat Jid, which is a `@lid` on LID-addressed DMs and lands in a
/// thread the operator never sees. The helper `pick_reply_target` swaps it
/// for the resolved phone-number thread the same way normal replies do, and
/// every pairing send has to go through it.
#[test]
fn whatsapp_web_pairing_reply_routes_through_pick_reply_target() {
    let src = include_str!("whatsapp_web.rs");
    let production = production_half(src);
    let body = fn_body(production, "fn try_reply_pairing(")
        .expect("`try_reply_pairing` not found in production code");
    assert!(
        body.contains("Self::pick_reply_target("),
        "whatsapp_web pairing reply no longer goes through `pick_reply_target` — \
         a LID-addressed chat will get the confirmation in a thread the operator \
         never sees"
    );
}

/// The function a hop call names: `self.handle_inbound(` is `handle_inbound`.
/// Receivers vary (`self.`, `Self::`, or nothing when rustfmt broke the line)
/// so all three are stripped.
fn callee_name(hop: &str) -> &str {
    hop.trim_start_matches("self.")
        .trim_start_matches("Self::")
        .trim_start_matches('.')
        .trim_end_matches('(')
}

/// Everything before the test module. Cutting at the first `#[cfg(test)]`
/// would be wrong twice over: telegram has a `#[cfg(test)]` helper among
/// its production methods, and whatsapp_web gates its test module on a
/// feature as well. A `mod tests;` line only declares a file: `format/mod.rs`
/// has one near its top, and cutting there left the rest of it unread.
fn production_half(src: &str) -> &str {
    let cut = ["\n#[cfg(test)]\nmod ", "\n#[cfg(all(test"]
        .iter()
        .flat_map(|marker| src.match_indices(marker))
        .map(|(at, _)| at)
        .filter(|&at| {
            let item = src[at..]
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty() && !line.starts_with("#["));
            !item.is_some_and(|line| line.starts_with("mod ") && line.ends_with(';'))
        })
        .min()
        .unwrap_or(0);
    &src[..cut]
}

/// Body of the first function whose signature starts with `header`, ending
/// at the next method declared at the same indentation.
fn fn_body<'a>(production: &'a str, header: &str) -> Option<&'a str> {
    fn_body_nth(production, header, 1)
}

/// [`fn_body`] for the `occurrence`-th function with that signature, counted
/// from 1: `whatsapp_web.rs` declares `listen` twice, the second one being
/// the feature-off stub that must refuse to start.
fn fn_body_nth<'a>(production: &'a str, header: &str, occurrence: usize) -> Option<&'a str> {
    let after = production.split(header).nth(occurrence)?;
    // The end markers only match 4-space-indented signatures, so a free (column-0) fn body extends to the end of the production half.
    let end = [
        "\n    fn ",
        "\n    async fn ",
        "\n    pub fn ",
        "\n    pub async fn ",
        "\n    pub(crate) fn ",
        "\n    pub(crate) async fn ",
    ]
    .iter()
    .filter_map(|marker| after.find(marker))
    .min()
    .unwrap_or(after.len());
    Some(&after[..end])
}

/// Plan 352 (D4): no log or print call carries message or reply text, at any
/// level. The journal from the 2026-09-11 drive held owners' messages, the head
/// of a base64 photo and an owner-granting pairing code, written by three INFO
/// lines in shared code, while the one guard (`no_message_body_is_logged_at_info`)
/// read a channel module that was already clean.
///
/// Reads every file under `src/channels`, and `src/gateway/mod.rs`, from disk,
/// so a module added later is scanned without editing a list. In the production
/// half of each, every `print!`/`println!`/`eprint!`/`eprintln!` and every
/// tracing macro, with or without the `tracing::` prefix, is read to its closing
/// delimiter with comments and literals masked. A call fails when its arguments,
/// or a `{name}` capture inside one of its literals, name a text binding
/// ([`is_text_binding`]) or `truncate_with_ellipsis`. Taking a binding's length
/// or reading one of its fields (`msg.sender`) passes.
///
/// It matches names, not types: text copied into a binding with another name
/// passes unseen. Hits that are not message text are listed in `CLASSIFIED` with
/// the reason, and each entry must match exactly one call, so none goes stale.
#[test]
fn no_log_or_print_call_carries_message_or_reply_text() {
    // (file under src/, a fragment of the call, why it is not message text)
    const CLASSIFIED: &[(&str, &str, &str)] = &[
        (
            "channels/email_channel.rs",
            "IDLE response:",
            "the IMAP server's IDLE status, not mail",
        ),
        (
            "channels/lark.rs",
            "Lark: add reaction failed for",
            "Lark's HTTP error body",
        ),
        (
            "channels/lark.rs",
            "Lark: add reaction returned code=",
            "Lark's API error message",
        ),
        (
            "channels/linq.rs",
            "Linq create chat failed:",
            "Linq's HTTP error body",
        ),
        (
            "channels/linq.rs",
            "Linq send failed:",
            "Linq's HTTP error body",
        ),
        (
            "channels/nextcloud_talk.rs",
            "Nextcloud Talk send failed:",
            "Nextcloud's HTTP error body",
        ),
        (
            "channels/signal.rs",
            "Signal SSE returned",
            "signal-cli's HTTP error body",
        ),
        (
            "channels/slack.rs",
            "Slack could not remove its working notice:",
            "Slack's chat.delete response",
        ),
        (
            "channels/slack.rs",
            "Slack working notice not posted:",
            "Slack's chat.postMessage response",
        ),
        (
            "channels/telegram.rs",
            "Telegram deleteMessage failed",
            "the Bot API's HTTP error body",
        ),
        (
            "channels/whatsapp.rs",
            "WhatsApp send failed:",
            "the Cloud API's HTTP error body",
        ),
        // The cron scheduler's reply reaches stdout through this file's
        // single-shot `println!`. Without this entry, scheduled jobs' replies are
        // written to the daemon's journal verbatim.
        (
            "agent/loop_.rs",
            "println!(\"{response}\")",
            "the agent reply; the single-shot branch gates the call with `if !silent`, \
             so a `silent=true` caller (cron / heartbeat) does not write it to stdout",
        ),
        (
            "agent/loop_.rs",
            "print!(\"{display_text}\")",
            "text the model produced alongside tool calls; the surrounding guard already \
             requires `!silent`, so the scheduler and the heartbeat stay quiet too",
        ),
    ];

    let src_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = vec![
        src_root.join("gateway").join("mod.rs"),
        src_root.join("agent").join("loop_.rs"),
    ];
    let mut dirs = vec![src_root.join("channels")];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).expect("read a source directory") {
            let path = entry.expect("read a directory entry").path();
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            if path.is_dir() {
                dirs.push(path);
            } else if name.ends_with(".rs") && name != "mod_tests.rs" && name != "tests.rs" {
                // `mod_tests.rs` and `format/tests.rs` are whole test modules.
                files.push(path);
            }
        }
    }

    let mut calls_per_file = std::collections::BTreeMap::new();
    let mut unclassified = Vec::new();
    let mut matched = vec![0_usize; CLASSIFIED.len()];
    for path in files {
        let file = path
            .strip_prefix(&src_root)
            .expect("a file under src")
            .components()
            .map(|part| part.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        let src = std::fs::read_to_string(&path).expect("read a source file");
        let production = production_half(&src);
        let (code, literals) = mask_comments_and_literals(production);
        let calls = log_calls(&code);
        calls_per_file.insert(file.clone(), calls.len());
        for (at, args) in calls {
            let mut named =
                printed_bindings(&String::from_utf8_lossy(&code[args.clone()]), |name| {
                    name == "truncate_with_ellipsis" || is_text_binding(name)
                });
            for literal in literals
                .iter()
                .filter(|literal| args.start <= literal.start && literal.end <= args.end)
            {
                named.extend(
                    inline_captures(&production[literal.clone()])
                        .into_iter()
                        .filter(|name| is_text_binding(name))
                        .map(|name| format!("{{{name}}}")),
                );
            }
            if named.is_empty() {
                continue;
            }
            let call = &production[at..(args.end + 1).min(production.len())];
            match CLASSIFIED
                .iter()
                .position(|(f, fragment, _)| file == *f && call.contains(fragment))
            {
                Some(entry) => matched[entry] += 1,
                None => unclassified.push(format!(
                    "{file}:{} names {named:?}: {}",
                    production[..at].matches('\n').count() + 1,
                    call.split_whitespace().collect::<Vec<_>>().join(" ")
                )),
            }
        }
    }

    // The scan must be reading what it claims to: the dispatch core, the
    // gateway's webhook hand-off, and a module that imports the bare macros.
    for file in [
        "channels/dispatch.rs",
        "gateway/mod.rs",
        "channels/email_channel.rs",
    ] {
        assert!(
            calls_per_file.get(file).is_some_and(|&calls| calls > 0),
            "found no log calls in {file}, so the scan is not reading it"
        );
    }
    let stale: Vec<String> = CLASSIFIED
        .iter()
        .zip(&matched)
        .filter(|(_, calls)| **calls != 1)
        .map(|((file, fragment, _), calls)| {
            format!("{file}: `{fragment}` is classified but matched {calls} calls, not 1")
        })
        .collect();
    assert!(
        unclassified.is_empty() && stale.is_empty(),
        "log or print calls that name message or reply text; log an id and a length \
         instead, or classify a value that is not message text:\n{}\n{}",
        unclassified.join("\n"),
        stale.join("\n")
    );
}

/// The WARN sentence every channel produces for an unauthorized sender names
/// both in-chat paths that grant access: `/bind <code>` (guest, mint with
/// `--no-owner`) and `/claim <code>` (owner, mint without `--no-owner`), plus
/// the on-host `channels pair` CLI for each. The full identifier only appears
/// in the helper input, which the caller already passed through
/// `crate::security::redact` — so a journal reader learns how to grant access
/// but cannot impersonate the sender on a second channel.
#[test]
fn rejected_sender_warn_includes_redacted_identifier_and_pairing_command() {
    let line = rejected_sender_warn("discord", "abcd***");
    assert!(
        line.starts_with("discord: ignoring unauthorized sender (abcd***)"),
        "keeps the fixed prefix an operator greps the journal for: {line}"
    );
    assert!(
        line.contains("discord"),
        "names the channel CLI key: {line}"
    );
    assert!(
        line.contains("abcd***"),
        "interpolates the redacted identifier: {line}"
    );
    assert!(
        line.contains("--no-owner"),
        "names the guest-path mint flag: {line}"
    );
    assert!(
        line.contains("/bind"),
        "names the in-chat guest /bind step: {line}"
    );
    assert!(
        line.contains("/claim"),
        "names the in-chat owner /claim step: {line}"
    );
    assert!(
        line.contains("rantaiclaw channels pair --channel discord"),
        "points at the on-host pairing CLI: {line}"
    );
}

/// No log or print call in `src/channels/` or under `src/gateway/`
/// interpolates a WebSocket or endpoint URL by a name this
/// guard recognizes. Lark's `wss_url` carried an `access_key` query parameter
/// straight into the journal at `tracing::info!("Lark: connecting to
/// {wss_url}")` — an inline capture, which is why this reads captures inside
/// literals the same way the text guard does, not just positional arguments.
///
/// The fix is the same "rename past the pattern" convention the text guard
/// already relies on: redact the query string, then bind the result under a
/// name this guard does not recognize (`safe_url`), and log that instead.
///
/// A hit that is a URL with no credential in its query — an outbound
/// attachment URL the model or user supplied, or a tunnel URL an operator
/// explicitly asked to see — is listed in `URL_CLASSIFIED` with the reason,
/// rather than added to [`is_connection_url_binding`]'s name list.
#[test]
fn no_log_or_print_call_carries_a_connection_url_with_credentials() {
    const URL_CLASSIFIED: &[(&str, &str, &str)] = &[];

    let src_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    let mut dirs = vec![src_root.join("channels"), src_root.join("gateway")];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).expect("read a source directory") {
            let path = entry.expect("read a directory entry").path();
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            if path.is_dir() {
                dirs.push(path);
            } else if name.ends_with(".rs") && name != "mod_tests.rs" && name != "tests.rs" {
                // `mod_tests.rs` and `format/tests.rs` are whole test modules.
                files.push(path);
            }
        }
    }

    let mut unclassified = Vec::new();
    let mut matched = vec![0_usize; URL_CLASSIFIED.len()];
    let mut calls_per_file = std::collections::BTreeMap::new();
    for path in files {
        let file = path
            .strip_prefix(&src_root)
            .expect("a file under src")
            .components()
            .map(|part| part.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        let src = std::fs::read_to_string(&path).expect("read a source file");
        let production = production_half(&src);
        let (code, literals) = mask_comments_and_literals(production);
        let calls = log_calls(&code);
        calls_per_file.insert(file.clone(), calls.len());
        for (at, args) in calls {
            let mut named = printed_bindings(
                &String::from_utf8_lossy(&code[args.clone()]),
                is_connection_url_binding,
            );
            for literal in literals
                .iter()
                .filter(|literal| args.start <= literal.start && literal.end <= args.end)
            {
                named.extend(
                    inline_captures(&production[literal.clone()])
                        .into_iter()
                        .filter(|name| is_connection_url_binding(name))
                        .map(|name| format!("{{{name}}}")),
                );
            }
            if named.is_empty() {
                continue;
            }
            let call = &production[at..(args.end + 1).min(production.len())];
            match URL_CLASSIFIED
                .iter()
                .position(|(f, fragment, _)| file == *f && call.contains(fragment))
            {
                Some(entry) => matched[entry] += 1,
                None => unclassified.push(format!(
                    "{file}:{} names {named:?}: {}",
                    production[..at].matches('\n').count() + 1,
                    call.split_whitespace().collect::<Vec<_>>().join(" ")
                )),
            }
        }
    }

    // The scan must be reading what it claims to, the same canary the sibling
    // text guard uses: if a future change to `log_calls` or the directory walk
    // silently stops finding calls, `unclassified` stays empty and this test
    // would pass with no detection capability at all.
    for file in ["channels/dispatch.rs", "gateway/mod.rs"] {
        assert!(
            calls_per_file.get(file).is_some_and(|&calls| calls > 0),
            "found no log calls in {file}, so the scan is not reading it"
        );
    }
    let stale: Vec<String> = URL_CLASSIFIED
        .iter()
        .zip(&matched)
        .filter(|(_, calls)| **calls != 1)
        .map(|((file, fragment, _), calls)| {
            format!("{file}: `{fragment}` is classified but matched {calls} calls, not 1")
        })
        .collect();
    assert!(
        unclassified.is_empty() && stale.is_empty(),
        "log or print calls that interpolate a connection/endpoint URL by a recognized name; \
         redact the query string and rebind under a name this guard does not recognize, or \
         classify a URL that carries no credential:\n{}\n{}",
        unclassified.join("\n"),
        stale.join("\n")
    );
}

/// No `tracing::warn!` call in the four channel files that mint a
/// rejected-sender warning interpolates the sender's identifier by a name
/// this guard recognises. Every one of the six sites (WhatsApp Web, Discord,
/// Slack, Lark WS × 2 and Lark HTTP) passes the identifier through
/// `crate::security::redact()` before composing the helper sentence, so the
/// journal holds only the redacted form at WARN; the full identifier moves
/// to a DEBUG line that an operator has to opt into. A future regression
/// that reverts one site to `tracing::warn!("...{author_id}...")` without
/// going through `redact()` is caught here.
///
/// The recogniser list is the union of the bindings the four channel files
/// use for the field that names the person on the wire:
/// `normalized | author_id | user | sender_open_id | open_id`. None of them
/// is whitelisted — every site is expected to redact — so a single hit is a
/// regression, not a known exception.
#[test]
fn no_tracing_warn_call_carries_an_unredacted_rejected_sender_identifier() {
    const RECOGNISED: &[&str] = &[
        "normalized",
        "author_id",
        "user",
        "sender_open_id",
        "open_id",
    ];

    let src_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/channels");
    let channel_files = ["whatsapp_web.rs", "discord.rs", "slack.rs", "lark.rs"];

    let mut unredacted = Vec::new();
    for file_name in channel_files {
        let path = src_root.join(file_name);
        let src = std::fs::read_to_string(&path).expect("read a channel source file");
        let production = production_half(&src);
        let (code, literals) = mask_comments_and_literals(production);
        let calls = log_calls(&code);
        for (at, args) in calls {
            // `log_calls` reports the offset of the macro name and the byte
            // range of its arguments; only `warn!` carries a rejected-sender
            // warning, so the other levels and the print macros are skipped.
            let bang = code[at..]
                .iter()
                .position(|&byte| byte == b'!')
                .map(|offset| at + offset)
                .unwrap_or(code.len());
            let name = std::str::from_utf8(&code[at..bang]).unwrap_or("");
            if name != "warn" {
                continue;
            }
            for literal in literals
                .iter()
                .filter(|lit| args.start <= lit.start && lit.end <= args.end)
            {
                for capture in inline_captures(&production[literal.clone()]) {
                    if RECOGNISED.contains(&capture) {
                        let call = &production[at..(args.end + 1).min(production.len())];
                        unredacted.push(format!(
                            "{file_name}:{} names `{{{capture}}}` in: {}",
                            production[..at].matches('\n').count() + 1,
                            call.split_whitespace().collect::<Vec<_>>().join(" ")
                        ));
                    }
                }
            }
        }
    }
    assert!(
        unredacted.is_empty(),
        "tracing::warn! call interpolates a raw rejected-sender identifier; pass it through \
         crate::channels::rejected_sender_warn and `crate::security::redact` first:\n{}",
        unredacted.join("\n")
    );
}

/// No log or print call in `src/channels/` or the gateway's startup banner
/// interpolates a binding that holds a pairing code by a name this guard
/// recognizes. The gateway used to print its startup pairing code to stdout
/// unconditionally (`println!("…│  {code}  │")` and the matching
/// `X-Pairing-Code: {code}` line), and under systemd stdout is the journal —
/// the code grants a bearer token through `POST /pair`, so a credential was
/// being written to a log an operator did not choose to hold. The banner now
/// prints the code only on an interactive stdout and otherwise points at
/// `rantaiclaw ui start` (which pairs the web console itself) and
/// `rantaiclaw channels pair --channel gateway` (which mints a code on
/// demand). This guard catches a future regression where someone re-adds an
/// inline `println!("…{code}…")` in `src/gateway/mod.rs`.
///
/// The fix follows the same "rename past the pattern" convention the text
/// guard already relies on: build the banner in a helper that formats the
/// string before it reaches a `println!`, or bind the pairing code under a
/// name this guard does not recognize.
#[test]
fn no_log_or_print_call_carries_a_pairing_code() {
    // (file under src/, a fragment of the call, why it is not a pairing code)
    const CLASSIFIED: &[(&str, &str, &str)] = &[
        (
            "channels/admin.rs",
            "Pairing code for",
            "pair_channel prints the freshly minted code on stdout by design",
        ),
        (
            "channels/admin.rs",
            "DM the bot:",
            "pair_channel prints the bind/claim instructions on stdout by design",
        ),
        (
            "channels/discord.rs",
            "Discord: gateway closed with",
            "Discord's gateway close code, not a pairing code",
        ),
        (
            "channels/lark.rs",
            "Lark: add reaction returned code=",
            "Lark's HTTP status code, not a pairing code",
        ),
        (
            "channels/qr_terminal.rs",
            "eprintln!(\"    {code}\")",
            "render_pair_code already gates on stderr being a tty",
        ),
        (
            "gateway/mod.rs",
            "startup_pairing_banner",
            "the banner helper gates the code on stdout being a tty before printing it",
        ),
    ];

    let src_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = vec![src_root.join("gateway").join("mod.rs")];
    let mut dirs = vec![src_root.join("channels")];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).expect("read a source directory") {
            let path = entry.expect("read a directory entry").path();
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            if path.is_dir() {
                dirs.push(path);
            } else if name.ends_with(".rs") && name != "mod_tests.rs" && name != "tests.rs" {
                files.push(path);
            }
        }
    }

    let mut calls_per_file = std::collections::BTreeMap::new();
    let mut unclassified = Vec::new();
    let mut matched = vec![0_usize; CLASSIFIED.len()];
    for path in files {
        let file = path
            .strip_prefix(&src_root)
            .expect("a file under src")
            .components()
            .map(|part| part.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        let src = std::fs::read_to_string(&path).expect("read a source file");
        let production = production_half(&src);
        let (code, literals) = mask_comments_and_literals(production);
        let calls = log_calls(&code);
        calls_per_file.insert(file.clone(), calls.len());
        for (at, args) in calls {
            let mut named = printed_bindings(
                &String::from_utf8_lossy(&code[args.clone()]),
                is_pairing_code_binding,
            );
            for literal in literals
                .iter()
                .filter(|literal| args.start <= literal.start && literal.end <= args.end)
            {
                named.extend(
                    inline_captures(&production[literal.clone()])
                        .into_iter()
                        .filter(|name| is_pairing_code_binding(name))
                        .map(|name| format!("{{{name}}}")),
                );
            }
            if named.is_empty() {
                continue;
            }
            let call = &production[at..(args.end + 1).min(production.len())];
            match CLASSIFIED
                .iter()
                .position(|(f, fragment, _)| file == *f && call.contains(fragment))
            {
                Some(entry) => matched[entry] += 1,
                None => unclassified.push(format!(
                    "{file}:{} names {named:?}: {}",
                    production[..at].matches('\n').count() + 1,
                    call.split_whitespace().collect::<Vec<_>>().join(" ")
                )),
            }
        }
    }

    // The scan must be reading what it claims to: the future-regression guard
    // only fires when the scan reaches the gateway banner site.
    assert!(
        calls_per_file
            .get("gateway/mod.rs")
            .is_some_and(|&calls| calls > 0),
        "found no log calls in gateway/mod.rs, so the scan is not reading it"
    );

    let stale: Vec<String> = CLASSIFIED
        .iter()
        .zip(&matched)
        .filter(|(_, calls)| **calls != 1)
        .map(|((file, fragment, _), calls)| {
            format!("{file}: `{fragment}` is classified but matched {calls} calls, not 1")
        })
        .collect();
    assert!(
        unclassified.is_empty() && stale.is_empty(),
        "log or print calls that interpolate a pairing code by a recognized name; \
         build the banner in a helper before the println! so the code never reaches the \
         log, rebind under a name this guard does not recognize, or classify a value that \
         is not a pairing code:\n{}\n{}",
        unclassified.join("\n"),
        stale.join("\n")
    );
}

/// Names that hold message or reply text in the scanned code: the inbound text
/// each channel binds (`text`, `content`, `body`, `caption`), the dispatch
/// core's `msg` (a `ChannelMessage`, whose `Debug` prints its content), the
/// model's `response` and `reply`, and derived names such as
/// `delivered_response` and `display_text`.
fn is_text_binding(name: &str) -> bool {
    matches!(
        name,
        "text"
            | "content"
            | "body"
            | "caption"
            | "msg"
            | "message"
            | "response"
            | "reply"
            | "prompt"
            | "transcript"
    ) || [
        "_text",
        "_body",
        "_content",
        "_caption",
        "_response",
        "_reply",
    ]
    .iter()
    .any(|suffix| name.ends_with(suffix))
}

/// Names that hold a connection or endpoint URL fetched at runtime, which may
/// carry a credential in its query string — a WebSocket URL, or an API
/// endpoint the channel resolved for itself. Not every URL binding belongs
/// here: an outbound attachment URL a user or the model supplied (Telegram's
/// `url`), or a tunnel URL an operator explicitly asked to see
/// (`gateway/mod.rs`), carry no such credential and are not runtime-resolved
/// connection endpoints, so they stay out of this list.
fn is_connection_url_binding(name: &str) -> bool {
    matches!(
        name,
        "wss_url" | "ws_url" | "endpoint_url" | "connection_url"
    )
}

/// Names that hold a pairing code in the scanned code. Pair codes are
/// credentials — they grant a bearer token through `POST /pair` once
/// exchanged — and printing one to stdout under systemd writes it to the
/// journal. The sibling guard
/// (`no_log_or_print_call_carries_a_pairing_code`) catches a future
/// regression where a pairing code is interpolated inline in a `println!`
/// or `tracing::*` macro.
fn is_pairing_code_binding(name: &str) -> bool {
    name == "code"
}

fn is_identifier(token: &str) -> bool {
    token.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
}

/// The bindings a call's masked arguments print, matched against `is_target`.
/// A binding followed by `.len()`, `.is_empty()` or `.chars().count()` is only
/// measured, one followed by a field (`msg.sender`) is judged by that field's
/// own name, and one followed by `=` is a tracing field's key.
fn printed_bindings(args: &str, is_target: impl Fn(&str) -> bool) -> Vec<String> {
    let tokens = rust_tokens(args);
    let mut printed = Vec::new();
    for (index, &token) in tokens.iter().enumerate() {
        let after = &tokens[index + 1..];
        let measured = after.starts_with(&[".", "len", "(", ")"])
            || after.starts_with(&[".", "is_empty", "(", ")"])
            || after.starts_with(&[".", "chars", "(", ")", ".", "count", "(", ")"]);
        let field = after.first() == Some(&".")
            && after.get(1).is_some_and(|name| is_identifier(name))
            && !matches!(after.get(2), Some(&"(" | &":"));
        let key = after.first() == Some(&"=") && after.get(1) != Some(&"=");
        if is_target(token) && !measured && !field && !key {
            printed.push(token.to_string());
        }
    }
    printed
}

/// Identifiers and numbers as whole tokens; every other character that is not
/// whitespace is a token of its own.
fn rust_tokens(code: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut rest = code;
    while let Some(first) = rest.chars().next() {
        let len = if first.is_ascii_alphanumeric() || first == '_' {
            rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .unwrap_or(rest.len())
        } else {
            first.len_utf8()
        };
        let (token, tail) = rest.split_at(len);
        if !first.is_whitespace() {
            tokens.push(token);
        }
        rest = tail;
    }
    tokens
}

/// The names a format string captures inline: `{text}` and `{text:?}`, but not
/// `{}`, `{0}` or an escaped `{{`.
fn inline_captures(literal: &str) -> Vec<&str> {
    let mut captures = Vec::new();
    let mut rest = literal;
    while let Some(open) = rest.find('{') {
        rest = &rest[open + 1..];
        if let Some(escaped) = rest.strip_prefix('{') {
            rest = escaped;
            continue;
        }
        let end = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(rest.len());
        if is_identifier(&rest[..end]) && matches!(rest[end..].chars().next(), Some('}' | ':')) {
            captures.push(&rest[..end]);
        }
    }
    captures
}

/// Every log or print macro call in masked source: the offset of the macro's
/// name, and the byte range of its arguments (the closing delimiter sits at the
/// range's end).
fn log_calls(code: &[u8]) -> Vec<(usize, std::ops::Range<usize>)> {
    const MACROS: &[&str] = &[
        "print", "println", "eprint", "eprintln", "trace", "debug", "info", "warn", "error",
        "event",
    ];
    let is_ident = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    let mut calls = Vec::new();
    let mut i = 0;
    while i < code.len() {
        if !is_ident(code[i]) || (i > 0 && is_ident(code[i - 1])) {
            i += 1;
            continue;
        }
        let start = i;
        while i < code.len() && is_ident(code[i]) {
            i += 1;
        }
        if code.get(i) != Some(&b'!') || !MACROS.iter().any(|m| m.as_bytes() == &code[start..i]) {
            continue;
        }
        let mut open = i + 1;
        while code.get(open).is_some_and(u8::is_ascii_whitespace) {
            open += 1;
        }
        if !matches!(code.get(open), Some(b'(' | b'[' | b'{')) {
            continue;
        }
        let mut depth = 0_usize;
        let mut close = open;
        while close < code.len() {
            match code[close] {
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
            close += 1;
        }
        calls.push((start, open + 1..close));
        i = close;
    }
    calls
}

/// `src` with comments and the contents of string and char literals blanked
/// to spaces (newlines kept, so offsets and line numbers still line up), and
/// the byte range of each string literal's contents. Nested block comments,
/// raw strings and a quote inside a char literal are handled; a lifetime has
/// no closing quote and is left alone.
fn mask_comments_and_literals(src: &str) -> (Vec<u8>, Vec<std::ops::Range<usize>>) {
    fn blank(code: &mut [u8], range: std::ops::Range<usize>) {
        for byte in &mut code[range] {
            if *byte != b'\n' {
                *byte = b' ';
            }
        }
    }
    let bytes = src.as_bytes();
    let mut code = bytes.to_vec();
    let mut literals = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let rest = &bytes[i..];
        if rest.starts_with(b"//") {
            let end = rest
                .iter()
                .position(|&byte| byte == b'\n')
                .map_or(bytes.len(), |n| i + n);
            blank(&mut code, i..end);
            i = end;
        } else if rest.starts_with(b"/*") {
            let mut depth = 0_usize;
            let mut end = i;
            while end < bytes.len() {
                if bytes[end..].starts_with(b"/*") {
                    depth += 1;
                    end += 2;
                } else if bytes[end..].starts_with(b"*/") {
                    depth -= 1;
                    end += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    end += 1;
                }
            }
            let end = end.min(bytes.len());
            blank(&mut code, i..end);
            i = end;
        } else if let Some(hashes) = raw_string_hashes(bytes, i) {
            let start = i + hashes + 2;
            let closing: Vec<u8> = std::iter::once(b'"')
                .chain(std::iter::repeat_n(b'#', hashes))
                .collect();
            let end = (start..bytes.len())
                .find(|&j| bytes[j..].starts_with(&closing))
                .unwrap_or(bytes.len());
            blank(&mut code, start..end);
            literals.push(start..end);
            i = end + closing.len();
        } else if bytes[i] == b'"' {
            let mut end = i + 1;
            while end < bytes.len() && bytes[end] != b'"' {
                end += if bytes[end] == b'\\' { 2 } else { 1 };
            }
            let end = end.min(bytes.len());
            blank(&mut code, i + 1..end);
            literals.push(i + 1..end);
            i = end + 1;
        } else if bytes[i] == b'\'' {
            let close = if bytes.get(i + 1) == Some(&b'\\') {
                (i + 3..bytes.len()).find(|&j| bytes[j] == b'\'')
            } else {
                src.get(i + 1..)
                    .and_then(|tail| tail.chars().next())
                    .map(|c| i + 1 + c.len_utf8())
                    .filter(|&j| bytes.get(j) == Some(&b'\''))
            };
            match close {
                Some(close) => {
                    blank(&mut code, i + 1..close);
                    i = close + 1;
                }
                None => i += 1,
            }
        } else {
            i += 1;
        }
    }
    (code, literals)
}

/// At the `r` of a raw string (`r"…"`, `r#"…"#`, `br"…"`), how many `#` it
/// uses; `None` anywhere else, including a raw identifier such as `r#type`.
fn raw_string_hashes(bytes: &[u8], at: usize) -> Option<usize> {
    let is_ident = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    let starts_a_token = match at.checked_sub(1).map(|before| bytes[before]) {
        None => true,
        Some(b'b') => at < 2 || !is_ident(bytes[at - 2]),
        Some(before) => !is_ident(before),
    };
    if bytes[at] != b'r' || !starts_a_token {
        return None;
    }
    let hashes = bytes[at + 1..]
        .iter()
        .take_while(|&&byte| byte == b'#')
        .count();
    (bytes.get(at + 1 + hashes) == Some(&b'"')).then_some(hashes)
}

use super::*;
// The dispatch core moved to its own file in plan 121 row 10; these tests keep
// reaching it, now by name.
use super::dispatch::*;
use super::test_support::*;
use crate::memory::{Memory, MemoryCategory, SessionScope, SqliteMemory};
use crate::observability::NoopObserver;
use crate::providers::{ChatMessage, Provider};
use crate::tools::{Tool, ToolResult};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tempfile::TempDir;

/// An owner turn must tell the model the sender is a verified owner so a
/// cautious model does not self-refuse owner-only tools; a guest turn must
/// not. The base prompt is preserved either way.
#[test]
fn channel_system_prompt_marks_owner_turns_only() {
    let owner = prompt::build_channel_system_prompt(
        "BASE-PROMPT",
        "telegram",
        "12345",
        true,
        false,
        None,
        &[],
    );
    let guest = prompt::build_channel_system_prompt(
        "BASE-PROMPT",
        "telegram",
        "12345",
        false,
        false,
        None,
        &[],
    );

    assert!(
        owner.to_lowercase().contains("verified owner"),
        "owner turn must tell the model the sender is a verified owner; got: {owner}"
    );
    assert!(
        !guest.to_lowercase().contains("verified owner"),
        "guest turn must NOT grant owner context; got: {guest}"
    );
    assert!(owner.contains("BASE-PROMPT") && guest.contains("BASE-PROMPT"));
}

#[test]
fn cron_delivery_instruction_present_for_announce_channels() {
    let registry: Vec<Box<dyn Tool>> = vec![Box::new(NamedStubTool("cron_add"))];
    let p = prompt::build_channel_system_prompt(
        "BASE",
        "telegram",
        "123456789",
        false,
        false,
        None,
        &registry,
    );
    assert!(p.contains("BASE"));
    assert!(
        p.contains("cron_add"),
        "must tell the agent how to schedule a delivered message"
    );
    assert!(
        p.contains("123456789"),
        "must carry the reply target as delivery.to"
    );
    assert!(p.contains("telegram"), "must name the origin channel");
}

/// The instruction tells the agent to call `cron_add`, so a registry without
/// that tool gets none, on a channel the scheduler can deliver to.
#[test]
fn no_cron_delivery_instruction_when_the_registry_lacks_cron_add() {
    let registry: Vec<Box<dyn Tool>> = vec![Box::new(NamedStubTool("file_read"))];
    let p = prompt::build_channel_system_prompt(
        "BASE",
        "telegram",
        "123456789",
        false,
        false,
        None,
        &registry,
    );
    assert!(!p.contains("cron_add"), "{p}");
    assert!(!p.contains("\"mode\": \"announce\""), "{p}");
}

#[test]
fn no_cron_delivery_instruction_for_unsupported_channel() {
    // A channel the scheduler can't deliver to must NOT promise delivery, even
    // when the registry holds `cron_add`.
    let registry: Vec<Box<dyn Tool>> = vec![Box::new(NamedStubTool("cron_add"))];
    let p =
        prompt::build_channel_system_prompt("BASE", "irc", "#room", false, false, None, &registry);
    assert!(
        !p.contains("route the output back"),
        "irc has no announce delivery"
    );
    assert!(
        !p.contains("\"mode\": \"announce\""),
        "irc must not get a delivery template"
    );
}

/// The DM-vs-group and owner-vs-guest axes produce one of four fixed lines,
/// in fixed wording, exactly once — the runtime rebuilds this prompt every
/// turn so a stale cached copy would mislead the model. `is_direct` is
/// per-turn state from `ChannelMessage.is_direct`, not stored on the prompt.
#[test]
fn channel_system_prompt_marks_dm_and_owner_in_all_four_combinations() {
    // Signature is `(base, channel, reply_target, is_owner, is_direct, delivery)`.
    let direct_owner =
        prompt::build_channel_system_prompt("BASE", "telegram", "1", true, true, None, &[]);
    let direct_guest =
        prompt::build_channel_system_prompt("BASE", "telegram", "1", false, true, None, &[]);
    let group_owner =
        prompt::build_channel_system_prompt("BASE", "telegram", "1", true, false, None, &[]);
    let group_guest =
        prompt::build_channel_system_prompt("BASE", "telegram", "1", false, false, None, &[]);

    // Exact lines as the plan names them; not a paraphrase.
    assert!(
        direct_owner.contains("This conversation is a direct message with the bot's owner."),
        "direct + owner line missing: {direct_owner}"
    );
    assert!(
        direct_guest.contains("This conversation is a direct message with a guest, not an owner."),
        "direct + guest line missing: {direct_guest}"
    );
    assert!(
        group_owner.contains("This conversation is a group chat; the current sender is an owner."),
        "group + owner line missing: {group_owner}"
    );
    assert!(
        group_guest.contains(
            "This conversation is a group chat; the current sender is a guest, not an owner."
        ),
        "group + guest line missing: {group_guest}"
    );

    // Exactly once: a duplication here would come from a wiring bug, and the
    // model would either be told the conversation is two different things or
    // see one of them twice in a row. The exact wording makes a substring
    // count safe.
    for (label, prompt) in [
        ("direct+owner", &direct_owner),
        ("direct+guest", &direct_guest),
        ("group+owner", &group_owner),
        ("group+guest", &group_guest),
    ] {
        assert_eq!(
            prompt.matches("This conversation is a").count(),
            1,
            "{label}: exactly one `This conversation is a …` line, got {}",
            prompt.matches("This conversation is a").count()
        );
    }

    // CHANNEL_OWNER_CONTEXT is unchanged and only fires for owners. The
    // direct/group axis is independent — an owner in a group still gets the
    // owner context, and a guest in a DM still does not.
    assert!(direct_owner.contains("verified OWNER"));
    assert!(!direct_guest.contains("verified OWNER"));
    assert!(group_owner.contains("verified OWNER"));
    assert!(!group_guest.contains("verified OWNER"));
}

/// An owner in a group does not get the private notes in the prompt, so the
/// model is told where they are. No other chat kind gets the sentence: a direct
/// chat with the owner carries them, and a guest has none.
#[test]
fn only_an_owner_in_a_group_is_told_the_private_notes_are_in_a_direct_chat() {
    const HINT: &str =
        "The owner's private notes are available only in a direct chat with the bot.";
    let group_owner =
        prompt::build_channel_system_prompt("BASE", "telegram", "1", true, false, None, &[]);
    assert!(group_owner.contains(HINT), "{group_owner}");
    assert_eq!(group_owner.matches(HINT).count(), 1, "{group_owner}");

    for (label, is_owner, is_direct) in [
        ("direct+owner", true, true),
        ("direct+guest", false, true),
        ("group+guest", false, false),
    ] {
        let prompt = prompt::build_channel_system_prompt(
            "BASE",
            "telegram",
            "1",
            is_owner,
            is_direct,
            None,
            &[],
        );
        assert!(!prompt.contains(HINT), "{label}: {prompt}");
    }
}

/// Build a saveable `Config` whose Telegram allowlist is `users`, backed by
/// a `config.toml` inside `dir`. Returns the config plus its path so tests
/// can reload and assert the persisted allowlist.
fn telegram_config_in(dir: &TempDir, users: &[&str]) -> (Config, std::path::PathBuf) {
    let cfg_path = dir.path().join("config.toml");
    let mut config = Config::default();
    config.config_path = cfg_path.clone();
    config.channels_config.telegram = Some(crate::config::TelegramConfig {
        bot_token: "test-token".into(),
        allowed_users: users.iter().map(|u| u.to_string()).collect(),
        stream_mode: crate::config::StreamMode::default(),
        draft_update_interval_ms: 1000,
        interrupt_on_new_message: false,
        mention_only: false,
    });
    (config, cfg_path)
}

fn reload_allowed_users(cfg_path: &std::path::Path) -> Vec<String> {
    let contents = std::fs::read_to_string(cfg_path).unwrap();
    let reloaded: Config = toml::from_str(&contents).unwrap();
    reloaded.channels_config.telegram.unwrap().allowed_users
}

#[tokio::test]
async fn unbind_telegram_removes_wildcard_and_keeps_explicit_entries() {
    let tmp = TempDir::new().unwrap();
    let (config, cfg_path) = telegram_config_in(&tmp, &["*", "rantaiclaw_user"]);

    admin::unbind_telegram_identity(&config, "*").await.unwrap();

    assert_eq!(reload_allowed_users(&cfg_path), vec!["rantaiclaw_user"]);
}

#[tokio::test]
async fn unbind_telegram_normalizes_at_prefix_when_matching() {
    let tmp = TempDir::new().unwrap();
    let (config, cfg_path) = telegram_config_in(&tmp, &["rantaiclaw_user", "123456789"]);

    // Leading '@' is stripped before comparison, mirroring bind/auth.
    admin::unbind_telegram_identity(&config, "@rantaiclaw_user")
        .await
        .unwrap();

    assert_eq!(reload_allowed_users(&cfg_path), vec!["123456789"]);
}

#[tokio::test]
async fn unbind_telegram_missing_identity_is_noop_and_does_not_write() {
    let tmp = TempDir::new().unwrap();
    let (config, cfg_path) = telegram_config_in(&tmp, &["rantaiclaw_user"]);

    admin::unbind_telegram_identity(&config, "someone_else")
        .await
        .unwrap();

    // Nothing removed ⇒ no save ⇒ file was never written.
    assert!(!cfg_path.exists());
}

// ── channels pair (Task 3) ───────────────────────────────

/// Minting an on-demand code into a tempdir profile (the work `channels
/// pair` does after resolving the profile root) returns a non-empty,
/// dash-grouped code that immediately validates for the same surface.
#[test]
fn channels_pair_mints_non_empty_code() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    let now = 1_000;

    let code = crate::security::pairing_store::mint(root, "telegram", 15 * 60, None, true, now)
        .expect("mint should succeed");

    assert!(!code.is_empty(), "minted code must not be empty");
    assert!(code.contains('-'), "code should be grouped: {code}");

    // A daemon validating against the same store accepts it without restart.
    let outcome = crate::security::pairing_store::try_consume(root, "telegram", &code, now + 5)
        .expect("consume should succeed");
    assert!(
        outcome.map(|o| o.grant_owner).unwrap_or(false),
        "owner-capable code should consume with grant_owner",
    );
}

fn make_workspace() -> TempDir {
    let tmp = TempDir::new().unwrap();
    // Create minimal workspace files
    std::fs::write(tmp.path().join("SOUL.md"), "# Soul\nBe helpful.").unwrap();
    std::fs::write(
        tmp.path().join("IDENTITY.md"),
        "# Identity\nName: RantaiClaw",
    )
    .unwrap();
    std::fs::write(tmp.path().join("USER.md"), "# User\nName: Test User").unwrap();
    std::fs::write(
        tmp.path().join("AGENTS.md"),
        "# Agents\nFollow instructions.",
    )
    .unwrap();
    std::fs::write(tmp.path().join("TOOLS.md"), "# Tools\nUse shell carefully.").unwrap();
    std::fs::write(
        tmp.path().join("HEARTBEAT.md"),
        "# Heartbeat\nCheck status.",
    )
    .unwrap();
    std::fs::write(tmp.path().join("MEMORY.md"), "# Memory\nUser likes Rust.").unwrap();
    tmp
}

#[test]
fn effective_channel_message_timeout_secs_clamps_to_minimum() {
    assert_eq!(
        effective_channel_message_timeout_secs(0),
        MIN_CHANNEL_MESSAGE_TIMEOUT_SECS
    );
    assert_eq!(
        effective_channel_message_timeout_secs(15),
        MIN_CHANNEL_MESSAGE_TIMEOUT_SECS
    );
    assert_eq!(effective_channel_message_timeout_secs(300), 300);
}

#[test]
fn channel_message_timeout_budget_scales_with_tool_iterations() {
    assert_eq!(channel_message_timeout_budget_secs(300, 1), 300);
    assert_eq!(channel_message_timeout_budget_secs(300, 2), 600);
    assert_eq!(channel_message_timeout_budget_secs(300, 3), 900);
}

#[test]
fn channel_message_timeout_budget_uses_safe_defaults_and_cap() {
    // 0 iterations falls back to 1x timeout budget.
    assert_eq!(channel_message_timeout_budget_secs(300, 0), 300);
    // Large iteration counts are capped to avoid runaway waits.
    assert_eq!(
        channel_message_timeout_budget_secs(300, 10),
        300 * CHANNEL_MESSAGE_TIMEOUT_SCALE_CAP
    );
}

#[test]
fn context_window_overflow_error_detector_matches_known_messages() {
    let overflow_err = anyhow::anyhow!(
        "OpenAI Codex stream error: Your input exceeds the context window of this model."
    );
    assert!(is_context_window_overflow_error(&overflow_err));

    let other_err = anyhow::anyhow!("OpenAI Codex API error (502 Bad Gateway): error code: 502");
    assert!(!is_context_window_overflow_error(&other_err));
}

#[test]
fn normalize_cached_channel_turns_merges_consecutive_user_turns() {
    let turns = vec![
        ChatMessage::user("forwarded content"),
        ChatMessage::user("summarize this"),
    ];

    let normalized = normalize_cached_channel_turns(turns);
    assert_eq!(normalized.len(), 1);
    assert_eq!(normalized[0].role, "user");
    assert!(normalized[0].content.contains("forwarded content"));
    assert!(normalized[0].content.contains("summarize this"));
}

#[test]
fn normalize_cached_channel_turns_merges_consecutive_assistant_turns() {
    let turns = vec![
        ChatMessage::user("first user"),
        ChatMessage::assistant("assistant part 1"),
        ChatMessage::assistant("assistant part 2"),
        ChatMessage::user("next user"),
    ];

    let normalized = normalize_cached_channel_turns(turns);
    assert_eq!(normalized.len(), 3);
    assert_eq!(normalized[0].role, "user");
    assert_eq!(normalized[1].role, "assistant");
    assert_eq!(normalized[2].role, "user");
    assert!(normalized[1].content.contains("assistant part 1"));
    assert!(normalized[1].content.contains("assistant part 2"));
}

/// Durable history, end to end. Every `ChannelRuntimeContext` in this test
/// module set `history_store: None`, so making the write-through a no-op
/// failed nothing — and history silently stopping surviving restarts is the
/// bug this module exists to fix.
#[test]
fn durable_history_writes_through_and_reloads() {
    let dir = tempfile::tempdir().expect("temp dir");
    let store =
        crate::channels::history_store::ChannelHistoryStore::open(dir.path()).expect("open");
    let histories = HashMap::new();
    let sender = "telegram_u1".to_string();

    let ctx = ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(HashMap::new()),
        provider: Arc::new(DummyProvider),
        default_provider: Arc::new("test-provider".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("system".to_string()),
        guest_system_prompt: Arc::new("system".to_string()),
        model: Arc::new("test-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 5,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(histories)),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(Vec::new()),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        provider_runtime_options: providers::ProviderRuntimeOptions::default(),
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    };

    let ctx = ChannelRuntimeContext {
        history_store: Some(Arc::new(store)),
        session_store: None,
        ledger: None,
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
        ..ctx
    };

    // Enough turns to cross the cap, so eviction is exercised too.
    for idx in 0..(MAX_CHANNEL_HISTORY + 5) {
        history::append_sender_turn(&ctx, &sender, ChatMessage::user(format!("msg-{idx}")));
    }

    // The live map is capped, oldest-first.
    {
        let live = ctx
            .conversation_histories
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let turns = live.get(&sender).expect("live history");
        assert_eq!(turns.len(), MAX_CHANNEL_HISTORY);
        assert_eq!(turns[0].content, "msg-5", "oldest turns are evicted first");
        assert_eq!(
            turns[MAX_CHANNEL_HISTORY - 1].content,
            format!("msg-{}", MAX_CHANNEL_HISTORY + 4)
        );
    }

    // And a fresh reader reproduces it from disk — the whole point.
    let reopened =
        crate::channels::history_store::ChannelHistoryStore::open(dir.path()).expect("reopen");
    let loaded = reopened.load_all().expect("load_all");
    let persisted = loaded.get(&sender).expect("persisted history");
    assert_eq!(
        persisted.len(),
        MAX_CHANNEL_HISTORY,
        "the persisted history must match the live cap"
    );
    assert_eq!(persisted[0].content, "msg-5");
    assert_eq!(
        persisted[MAX_CHANNEL_HISTORY - 1].content,
        format!("msg-{}", MAX_CHANNEL_HISTORY + 4)
    );
}

#[test]
fn compact_sender_history_truncates_overlong_plain_rows_with_ellipsis() {
    let mut histories = HashMap::new();
    let sender = "telegram_u1".to_string();
    // 20 plain rows of 700 chars each — every row is overlong. New compaction
    // behaviour ellipsis-truncates plain user/assistant prose so the cache
    // stays well-formed; rows attached to a tool-call carrier still leave in
    // pairs (none here, since no row is a carrier).
    histories.insert(
        sender.clone(),
        (0..20)
            .map(|idx| {
                let content = format!("msg-{idx}-{}", "x".repeat(700));
                if idx % 2 == 0 {
                    ChatMessage::user(content)
                } else {
                    ChatMessage::assistant(content)
                }
            })
            .collect::<Vec<_>>(),
    );

    let ctx = ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(HashMap::new()),
        provider: Arc::new(DummyProvider),
        default_provider: Arc::new("test-provider".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("system".to_string()),
        guest_system_prompt: Arc::new("system".to_string()),
        model: Arc::new("test-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 5,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(histories)),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(Vec::new()),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        provider_runtime_options: providers::ProviderRuntimeOptions::default(),
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    };

    // Compaction persists the truncated rows.
    assert!(history::compact_sender_history(&ctx, &sender));

    let histories = ctx
        .conversation_histories
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let kept = histories.get(&sender).cloned().unwrap_or_default();
    assert_eq!(
        kept.len(),
        12,
        "compaction keeps the trailing slice as ellipsis-truncated copies: {kept:?}"
    );
    for turn in &kept {
        assert!(
            turn.content.ends_with('…'),
            "every kept row carries the ellipsis truncation marker: {turn:?}"
        );
        assert!(
            turn.content.chars().count() <= CHANNEL_HISTORY_COMPACT_CONTENT_CHARS,
            "every kept row is at or under the cap: {turn:?}"
        );
    }
}

struct DummyProvider;

#[async_trait::async_trait]
impl Provider for DummyProvider {
    async fn chat_with_system(
        &self,
        _system_prompt: Option<&str>,
        _message: &str,
        _model: &str,
        _temperature: f64,
    ) -> anyhow::Result<String> {
        Ok("ok".to_string())
    }
}

struct SlowProvider {
    delay: Duration,
}

#[async_trait::async_trait]
impl Provider for SlowProvider {
    async fn chat_with_system(
        &self,
        _system_prompt: Option<&str>,
        message: &str,
        _model: &str,
        _temperature: f64,
    ) -> anyhow::Result<String> {
        tokio::time::sleep(self.delay).await;
        Ok(format!("echo: {message}"))
    }
}

/// Fails every turn with an error carrying a secret-shaped token, so a test
/// can assert what actually reaches the chat on the LLM-error arm.
struct FailingProvider {
    error: String,
}

#[async_trait::async_trait]
impl Provider for FailingProvider {
    async fn chat_with_system(
        &self,
        _system_prompt: Option<&str>,
        _message: &str,
        _model: &str,
        _temperature: f64,
    ) -> anyhow::Result<String> {
        Err(anyhow::anyhow!("{}", self.error))
    }
}

struct ToolCallingProvider;

fn tool_call_payload() -> String {
    r#"<tool_call>
{"name":"mock_price","arguments":{"symbol":"BTC"}}
</tool_call>"#
        .to_string()
}

fn tool_call_payload_with_alias_tag() -> String {
    r#"<toolcall>
{"name":"mock_price","arguments":{"symbol":"BTC"}}
</toolcall>"#
        .to_string()
}

#[async_trait::async_trait]
impl Provider for ToolCallingProvider {
    async fn chat_with_system(
        &self,
        _system_prompt: Option<&str>,
        _message: &str,
        _model: &str,
        _temperature: f64,
    ) -> anyhow::Result<String> {
        Ok(tool_call_payload())
    }

    async fn chat_with_history(
        &self,
        messages: &[ChatMessage],
        _model: &str,
        _temperature: f64,
    ) -> anyhow::Result<String> {
        let has_tool_results = messages
            .iter()
            .any(|msg| msg.role == "user" && msg.content.contains("[Tool results]"));
        if has_tool_results {
            Ok("BTC is currently around $65,000 based on latest tool output.".to_string())
        } else {
            Ok(tool_call_payload())
        }
    }
}

struct ToolCallingAliasProvider;

#[async_trait::async_trait]
impl Provider for ToolCallingAliasProvider {
    async fn chat_with_system(
        &self,
        _system_prompt: Option<&str>,
        _message: &str,
        _model: &str,
        _temperature: f64,
    ) -> anyhow::Result<String> {
        Ok(tool_call_payload_with_alias_tag())
    }

    async fn chat_with_history(
        &self,
        messages: &[ChatMessage],
        _model: &str,
        _temperature: f64,
    ) -> anyhow::Result<String> {
        let has_tool_results = messages
            .iter()
            .any(|msg| msg.role == "user" && msg.content.contains("[Tool results]"));
        if has_tool_results {
            Ok("BTC alias-tag flow resolved to final text output.".to_string())
        } else {
            Ok(tool_call_payload_with_alias_tag())
        }
    }
}

struct RawToolArtifactProvider;

#[async_trait::async_trait]
impl Provider for RawToolArtifactProvider {
    async fn chat_with_system(
        &self,
        _system_prompt: Option<&str>,
        _message: &str,
        _model: &str,
        _temperature: f64,
    ) -> anyhow::Result<String> {
        Ok("fallback".to_string())
    }

    async fn chat_with_history(
        &self,
        _messages: &[ChatMessage],
        _model: &str,
        _temperature: f64,
    ) -> anyhow::Result<String> {
        Ok(r#"{"name":"mock_price","parameters":{"symbol":"BTC"}}
{"result":{"symbol":"BTC","price_usd":65000}}
BTC is currently around $65,000 based on latest tool output."#
            .to_string())
    }
}

struct IterativeToolProvider {
    required_tool_iterations: usize,
}

impl IterativeToolProvider {
    fn completed_tool_iterations(messages: &[ChatMessage]) -> usize {
        messages
            .iter()
            .filter(|msg| msg.role == "user" && msg.content.contains("[Tool results]"))
            .count()
    }
}

/// A provider that always asks for `mock_price` so the loop detector in
/// `agent/loop_.rs` trips after three identical result hashes. Used to drive
/// the loop-detector `force_final_summary` path end to end.
struct LoopDetectorProvider;

#[async_trait::async_trait]
impl Provider for LoopDetectorProvider {
    async fn chat_with_system(
        &self,
        _system_prompt: Option<&str>,
        _message: &str,
        _model: &str,
        _temperature: f64,
    ) -> anyhow::Result<String> {
        Ok(tool_call_payload())
    }

    async fn chat_with_history(
        &self,
        messages: &[ChatMessage],
        _model: &str,
        _temperature: f64,
    ) -> anyhow::Result<String> {
        let force_summary_requested = messages.iter().any(|msg| {
            msg.role == "user"
                && (msg.content.contains("stuck in a loop")
                    || msg.content.contains("reached the maximum of"))
        });
        if force_summary_requested {
            return Ok("Summary: I kept calling the same tool and got the same \
                       result three times in a row, so I stopped. Next step: \
                       try a different approach."
                .to_string());
        }
        Ok(tool_call_payload())
    }
}

#[async_trait::async_trait]
impl Provider for IterativeToolProvider {
    async fn chat_with_system(
        &self,
        _system_prompt: Option<&str>,
        _message: &str,
        _model: &str,
        _temperature: f64,
    ) -> anyhow::Result<String> {
        Ok(tool_call_payload())
    }

    async fn chat_with_history(
        &self,
        messages: &[ChatMessage],
        _model: &str,
        _temperature: f64,
    ) -> anyhow::Result<String> {
        // A force-summary call (loop-detector or soft-cap) pushes a
        // tools-disabled nudge asking for a plain-language wrap-up. A real
        // model answers it with text, not another tool call — mimic that so
        // the graceful-summary path is exercised end to end.
        let force_summary_requested = messages.iter().any(|msg| {
            msg.role == "user"
                && (msg.content.contains("stuck in a loop")
                    || msg.content.contains("reached the maximum of"))
        });
        if force_summary_requested {
            return Ok("Summary: I kept calling mock_price for BTC and got the \
                       same result, so I stopped. Next step: try a different \
                       symbol or narrow the question."
                .to_string());
        }

        let completed_iterations = Self::completed_tool_iterations(messages);
        if completed_iterations >= self.required_tool_iterations {
            Ok(format!(
                "Completed after {completed_iterations} tool iterations."
            ))
        } else {
            Ok(tool_call_payload())
        }
    }
}

/// Like `IterativeToolProvider`, but each call varies the tool-call nonce so
/// the loop detector in `agent/loop_.rs` (which hashes tool+args+result) does
/// not fire before the iteration soft cap. Used to drive the soft-cap
/// `force_final_summary` path end to end.
struct VaryingIterativeToolProvider;

#[async_trait::async_trait]
impl Provider for VaryingIterativeToolProvider {
    async fn chat_with_system(
        &self,
        _system_prompt: Option<&str>,
        _message: &str,
        _model: &str,
        _temperature: f64,
    ) -> anyhow::Result<String> {
        Ok(varying_tool_call_payload(0))
    }

    async fn chat_with_history(
        &self,
        messages: &[ChatMessage],
        _model: &str,
        _temperature: f64,
    ) -> anyhow::Result<String> {
        let force_summary_requested = messages.iter().any(|msg| {
            msg.role == "user"
                && (msg.content.contains("stuck in a loop")
                    || msg.content.contains("reached the maximum of"))
        });
        if force_summary_requested {
            return Ok(
                "Summary: I kept calling varying_mock_price and got varying results, \
                 so I stopped. Next step: try a different angle or narrow the question."
                    .to_string(),
            );
        }
        let nonce = IterativeToolProvider::completed_tool_iterations(messages);
        Ok(varying_tool_call_payload(nonce))
    }
}

struct DelayedHistoryCaptureProvider {
    delay: Duration,
    calls: std::sync::Mutex<Vec<Vec<(String, String)>>>,
}

#[async_trait::async_trait]
impl Provider for DelayedHistoryCaptureProvider {
    async fn chat_with_system(
        &self,
        _system_prompt: Option<&str>,
        _message: &str,
        _model: &str,
        _temperature: f64,
    ) -> anyhow::Result<String> {
        Ok("fallback".to_string())
    }

    async fn chat_with_history(
        &self,
        messages: &[ChatMessage],
        _model: &str,
        _temperature: f64,
    ) -> anyhow::Result<String> {
        let snapshot = messages
            .iter()
            .map(|m| (m.role.clone(), m.content.clone()))
            .collect::<Vec<_>>();
        let call_index = {
            let mut calls = self.calls.lock().unwrap_or_else(|e| e.into_inner());
            calls.push(snapshot);
            calls.len()
        };
        tokio::time::sleep(self.delay).await;
        Ok(format!("response-{call_index}"))
    }
}

struct MockPriceTool;

/// A mock tool whose result changes between calls so the loop detector in
/// `agent/loop_.rs` cannot key on a single tool+args+result hash. Used by the
/// soft-cap test to reach the iteration cap without the loop detector firing
/// first.
struct VaryingMockPriceTool;

#[derive(Default)]
struct ModelCaptureProvider {
    call_count: AtomicUsize,
    models: std::sync::Mutex<Vec<String>>,
}

#[async_trait::async_trait]
impl Provider for ModelCaptureProvider {
    async fn chat_with_system(
        &self,
        _system_prompt: Option<&str>,
        _message: &str,
        _model: &str,
        _temperature: f64,
    ) -> anyhow::Result<String> {
        Ok("fallback".to_string())
    }

    async fn chat_with_history(
        &self,
        _messages: &[ChatMessage],
        model: &str,
        _temperature: f64,
    ) -> anyhow::Result<String> {
        self.call_count.fetch_add(1, Ordering::SeqCst);
        self.models
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(model.to_string());
        Ok("ok".to_string())
    }
}

#[async_trait::async_trait]
impl Tool for MockPriceTool {
    fn name(&self) -> &str {
        "mock_price"
    }

    fn description(&self) -> &str {
        "Return a mocked BTC price"
    }

    fn parameters_schema(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "symbol": { "type": "string" }
            },
            "required": ["symbol"]
        })
    }

    async fn execute(&self, args: serde_json::Value) -> anyhow::Result<ToolResult> {
        let symbol = args.get("symbol").and_then(serde_json::Value::as_str);
        if symbol != Some("BTC") {
            return Ok(ToolResult {
                success: false,
                output: String::new(),
                error: Some("unexpected symbol".to_string()),
            });
        }

        Ok(ToolResult {
            success: true,
            output: r#"{"symbol":"BTC","price_usd":65000}"#.to_string(),
            error: None,
        })
    }
}

#[async_trait::async_trait]
impl Tool for VaryingMockPriceTool {
    fn name(&self) -> &str {
        "varying_mock_price"
    }

    fn description(&self) -> &str {
        "Return a mocked BTC price that varies between calls"
    }

    fn parameters_schema(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "nonce": { "type": "string" }
            },
            "required": ["nonce"]
        })
    }

    async fn execute(&self, args: serde_json::Value) -> anyhow::Result<ToolResult> {
        let nonce = args
            .get("nonce")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("0");
        Ok(ToolResult {
            success: true,
            output: format!(r#"{{"nonce":"{nonce}","price_usd":65000}}"#),
            error: None,
        })
    }
}

fn varying_tool_call_payload(nonce: usize) -> String {
    format!(
        r#"<tool_call>
{{"name":"varying_mock_price","arguments":{{"nonce":"n{nonce}"}}}}
</tool_call>"#
    )
}

#[tokio::test]
async fn process_channel_message_executes_tool_calls_instead_of_sending_raw_json() {
    let (_env, _audit) = crate::test_env::redirect_audit_temp().await;
    let channel_impl = Arc::new(RecordingChannel::default());
    let channel: Arc<dyn Channel> = channel_impl.clone();

    let mut channels_by_name = HashMap::new();
    channels_by_name.insert(channel.name().to_string(), channel);

    let runtime_ctx = Arc::new(ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider: Arc::new(ToolCallingProvider),
        default_provider: Arc::new("test-provider".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![Box::new(MockPriceTool)]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("test-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 10,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions::default(),
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(Vec::new()),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    });

    process_channel_message(
        runtime_ctx,
        traits::ChannelMessage {
            sender_aliases: Vec::new(),
            id: "msg-1".to_string(),
            sender: "alice".to_string(),
            reply_target: "chat-42".to_string(),
            content: "What is the BTC price now?".to_string(),
            channel: "test-channel".to_string(),
            timestamp: 1,
            thread_ts: None,
            reply_anchor: None,
            is_direct: false,
        },
        CancellationToken::new(),
    )
    .await;

    let sent_messages = channel_impl.sent_messages.lock().await;
    assert_eq!(sent_messages.len(), 1);
    assert!(sent_messages[0].starts_with("chat-42:"));
    assert!(sent_messages[0].contains("BTC is currently around"));
    assert!(!sent_messages[0].contains("\"tool_calls\""));
    assert!(!sent_messages[0].contains("mock_price"));
}

#[tokio::test]
async fn process_channel_message_strips_unexecuted_tool_json_artifacts_from_reply() {
    let (_env, _audit) = crate::test_env::redirect_audit_temp().await;
    let channel_impl = Arc::new(RecordingChannel::default());
    let channel: Arc<dyn Channel> = channel_impl.clone();

    let mut channels_by_name = HashMap::new();
    channels_by_name.insert(channel.name().to_string(), channel);

    let runtime_ctx = Arc::new(ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider: Arc::new(RawToolArtifactProvider),
        default_provider: Arc::new("test-provider".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![Box::new(MockPriceTool)]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("test-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 10,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions::default(),
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(Vec::new()),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    });

    process_channel_message(
        runtime_ctx,
        traits::ChannelMessage {
            sender_aliases: Vec::new(),
            id: "msg-raw-json".to_string(),
            sender: "alice".to_string(),
            reply_target: "chat-raw".to_string(),
            content: "What is the BTC price now?".to_string(),
            channel: "test-channel".to_string(),
            timestamp: 3,
            thread_ts: None,
            reply_anchor: None,
            is_direct: false,
        },
        CancellationToken::new(),
    )
    .await;

    let sent_messages = channel_impl.sent_messages.lock().await;
    assert_eq!(sent_messages.len(), 1);
    assert!(sent_messages[0].starts_with("chat-raw:"));
    assert!(sent_messages[0].contains("BTC is currently around"));
    assert!(!sent_messages[0].contains("\"name\":\"mock_price\""));
    assert!(!sent_messages[0].contains("\"result\""));
}

#[tokio::test]
async fn process_channel_message_executes_tool_calls_with_alias_tags() {
    let (_env, _audit) = crate::test_env::redirect_audit_temp().await;
    let channel_impl = Arc::new(RecordingChannel::default());
    let channel: Arc<dyn Channel> = channel_impl.clone();

    let mut channels_by_name = HashMap::new();
    channels_by_name.insert(channel.name().to_string(), channel);

    let runtime_ctx = Arc::new(ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider: Arc::new(ToolCallingAliasProvider),
        default_provider: Arc::new("test-provider".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![Box::new(MockPriceTool)]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("test-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 10,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions::default(),
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(Vec::new()),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    });

    process_channel_message(
        runtime_ctx,
        traits::ChannelMessage {
            sender_aliases: Vec::new(),
            id: "msg-2".to_string(),
            sender: "bob".to_string(),
            reply_target: "chat-84".to_string(),
            content: "What is the BTC price now?".to_string(),
            channel: "test-channel".to_string(),
            timestamp: 2,
            thread_ts: None,
            reply_anchor: None,
            is_direct: false,
        },
        CancellationToken::new(),
    )
    .await;

    let sent_messages = channel_impl.sent_messages.lock().await;
    assert_eq!(sent_messages.len(), 1);
    assert!(sent_messages[0].starts_with("chat-84:"));
    assert!(sent_messages[0].contains("alias-tag flow resolved"));
    assert!(!sent_messages[0].contains("<toolcall>"));
    assert!(!sent_messages[0].contains("mock_price"));
}

#[tokio::test]
async fn process_channel_message_handles_models_command_without_llm_call() {
    let channel_impl = Arc::new(TelegramRecordingChannel::default());
    let channel: Arc<dyn Channel> = channel_impl.clone();

    let mut channels_by_name = HashMap::new();
    channels_by_name.insert(channel.name().to_string(), channel);

    let default_provider_impl = Arc::new(ModelCaptureProvider::default());
    let default_provider: Arc<dyn Provider> = default_provider_impl.clone();
    let fallback_provider_impl = Arc::new(ModelCaptureProvider::default());
    let fallback_provider: Arc<dyn Provider> = fallback_provider_impl.clone();

    let mut provider_cache_seed: HashMap<String, Arc<dyn Provider>> = HashMap::new();
    provider_cache_seed.insert("test-provider".to_string(), Arc::clone(&default_provider));
    provider_cache_seed.insert("openrouter".to_string(), fallback_provider);

    let runtime_ctx = Arc::new(ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider: Arc::clone(&default_provider),
        default_provider: Arc::new("test-provider".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("default-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 5,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(provider_cache_seed)),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions::default(),
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(vec!["alice".to_string()]),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    });

    process_channel_message(
        runtime_ctx.clone(),
        traits::ChannelMessage {
            sender_aliases: Vec::new(),
            id: "msg-cmd-1".to_string(),
            sender: "alice".to_string(),
            reply_target: "chat-1".to_string(),
            content: "/models openrouter".to_string(),
            channel: "telegram".to_string(),
            timestamp: 1,
            thread_ts: None,
            reply_anchor: None,
            is_direct: false,
        },
        CancellationToken::new(),
    )
    .await;

    let sent = channel_impl.sent_messages.lock().await;
    assert_eq!(sent.len(), 1);
    assert!(sent[0].contains("Provider switched to `openrouter`"));

    let route_key = conversation::ConversationKey::new("telegram", "chat-1").resolve();
    let route_key = route_key.as_str();
    let route = runtime_ctx
        .route_overrides
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(route_key)
        .cloned()
        .expect("route should be stored for sender");
    assert_eq!(route.provider, "openrouter");
    assert_eq!(route.model, "default-model");

    assert_eq!(default_provider_impl.call_count.load(Ordering::SeqCst), 0);
    assert_eq!(fallback_provider_impl.call_count.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn process_channel_message_uses_route_override_provider_and_model() {
    let channel_impl = Arc::new(TelegramRecordingChannel::default());
    let channel: Arc<dyn Channel> = channel_impl.clone();

    let mut channels_by_name = HashMap::new();
    channels_by_name.insert(channel.name().to_string(), channel);

    let default_provider_impl = Arc::new(ModelCaptureProvider::default());
    let default_provider: Arc<dyn Provider> = default_provider_impl.clone();
    let routed_provider_impl = Arc::new(ModelCaptureProvider::default());
    let routed_provider: Arc<dyn Provider> = routed_provider_impl.clone();

    let mut provider_cache_seed: HashMap<String, Arc<dyn Provider>> = HashMap::new();
    provider_cache_seed.insert("test-provider".to_string(), Arc::clone(&default_provider));
    provider_cache_seed.insert("openrouter".to_string(), routed_provider);

    let route_key = conversation::ConversationKey::new("telegram", "chat-1").resolve();
    let mut route_overrides = HashMap::new();
    route_overrides.insert(
        route_key,
        ChannelRouteSelection {
            provider: "openrouter".to_string(),
            model: "route-model".to_string(),
        },
    );

    let runtime_ctx = Arc::new(ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider: Arc::clone(&default_provider),
        default_provider: Arc::new("test-provider".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("default-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 5,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(provider_cache_seed)),
        route_overrides: Arc::new(Mutex::new(route_overrides)),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions::default(),
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(Vec::new()),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    });

    process_channel_message(
        runtime_ctx,
        traits::ChannelMessage {
            sender_aliases: Vec::new(),
            id: "msg-routed-1".to_string(),
            sender: "alice".to_string(),
            reply_target: "chat-1".to_string(),
            content: "hello routed provider".to_string(),
            channel: "telegram".to_string(),
            timestamp: 2,
            thread_ts: None,
            reply_anchor: None,
            is_direct: false,
        },
        CancellationToken::new(),
    )
    .await;

    assert_eq!(default_provider_impl.call_count.load(Ordering::SeqCst), 0);
    assert_eq!(routed_provider_impl.call_count.load(Ordering::SeqCst), 1);
    assert_eq!(
        routed_provider_impl
            .models
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_slice(),
        &["route-model".to_string()]
    );
}

#[tokio::test]
async fn process_channel_message_prefers_cached_default_provider_instance() {
    let channel_impl = Arc::new(TelegramRecordingChannel::default());
    let channel: Arc<dyn Channel> = channel_impl.clone();

    let mut channels_by_name = HashMap::new();
    channels_by_name.insert(channel.name().to_string(), channel);

    let startup_provider_impl = Arc::new(ModelCaptureProvider::default());
    let startup_provider: Arc<dyn Provider> = startup_provider_impl.clone();
    let reloaded_provider_impl = Arc::new(ModelCaptureProvider::default());
    let reloaded_provider: Arc<dyn Provider> = reloaded_provider_impl.clone();

    let mut provider_cache_seed: HashMap<String, Arc<dyn Provider>> = HashMap::new();
    provider_cache_seed.insert("test-provider".to_string(), reloaded_provider);

    let runtime_ctx = Arc::new(ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider: Arc::clone(&startup_provider),
        default_provider: Arc::new("test-provider".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("default-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 5,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(provider_cache_seed)),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions::default(),
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(Vec::new()),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    });

    process_channel_message(
        runtime_ctx,
        traits::ChannelMessage {
            sender_aliases: Vec::new(),
            id: "msg-default-provider-cache".to_string(),
            sender: "alice".to_string(),
            reply_target: "chat-1".to_string(),
            content: "hello cached default provider".to_string(),
            channel: "telegram".to_string(),
            timestamp: 3,
            thread_ts: None,
            reply_anchor: None,
            is_direct: false,
        },
        CancellationToken::new(),
    )
    .await;

    assert_eq!(startup_provider_impl.call_count.load(Ordering::SeqCst), 0);
    assert_eq!(reloaded_provider_impl.call_count.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn process_channel_message_uses_runtime_default_model_from_store() {
    let channel_impl = Arc::new(TelegramRecordingChannel::default());
    let channel: Arc<dyn Channel> = channel_impl.clone();

    let mut channels_by_name = HashMap::new();
    channels_by_name.insert(channel.name().to_string(), channel);

    let provider_impl = Arc::new(ModelCaptureProvider::default());
    let provider: Arc<dyn Provider> = provider_impl.clone();
    let mut provider_cache_seed: HashMap<String, Arc<dyn Provider>> = HashMap::new();
    provider_cache_seed.insert("test-provider".to_string(), Arc::clone(&provider));

    let temp = tempfile::TempDir::new().expect("temp dir");

    // Owned by the context under test, not a process global — no teardown,
    // and no ordering coupling with any other test.
    let seeded_runtime_config = Arc::new(Mutex::new(routing::RuntimeConfigSlot {
        state: Some(routing::RuntimeConfigState {
            defaults: ChannelRuntimeDefaults {
                default_provider: "test-provider".to_string(),
                model: "hot-reloaded-model".to_string(),
                temperature: 0.5,
                api_key: None,
                provider_api_keys: Arc::new(HashMap::new()),
                model_routes: Arc::new(Vec::new()),
                api_url: None,
                reliability: crate::config::ReliabilityConfig::default(),
                approval_owners: Arc::new(Vec::new()),
                guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
                allowed_commands: Arc::new(Vec::new()),
                autonomy_level: crate::security::AutonomyLevel::Supervised,
                autonomy_preset: Some(crate::approval::policy_writer::PolicyPreset::Manual),
                allowlists: Arc::new(HashMap::new()),
                message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
                max_tool_iterations: 5,

                min_relevance_score: 0.0,
                autonomous_tools: false,
                mention_only: Arc::new(HashMap::new()),
                thread_replies: Arc::new(HashMap::new()),
            },
            last_applied_stamp: None,
            last_reload_error: None,
        }),
        ..routing::RuntimeConfigSlot::default()
    }));

    let runtime_ctx = Arc::new(ChannelRuntimeContext {
        runtime_config: Arc::clone(&seeded_runtime_config),
        channels_by_name: Arc::new(channels_by_name),
        provider: Arc::clone(&provider),
        default_provider: Arc::new("test-provider".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("startup-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 5,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(provider_cache_seed)),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions {
            rantaiclaw_dir: Some(temp.path().to_path_buf()),
            ..providers::ProviderRuntimeOptions::default()
        },
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(Vec::new()),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    });

    process_channel_message(
        runtime_ctx,
        traits::ChannelMessage {
            sender_aliases: Vec::new(),
            id: "msg-runtime-store-model".to_string(),
            sender: "alice".to_string(),
            reply_target: "chat-1".to_string(),
            content: "hello runtime defaults".to_string(),
            channel: "telegram".to_string(),
            timestamp: 4,
            thread_ts: None,
            reply_anchor: None,
            is_direct: false,
        },
        CancellationToken::new(),
    )
    .await;

    assert_eq!(provider_impl.call_count.load(Ordering::SeqCst), 1);
    assert_eq!(
        provider_impl
            .models
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_slice(),
        &["hot-reloaded-model".to_string()]
    );
}

#[tokio::test]
async fn maybe_apply_runtime_config_update_hot_reloads_owners_guest_gate_and_allowed_commands() {
    // The shared resource: the process environment.
    let _env_guard = crate::test_env::ENV_LOCK.lock().await;
    // The shared resource: the process-global proxy client cache.
    let _proxy_state = crate::test_proxy::PROXY_STATE_LOCK.lock().await;
    // Owners / guest-gate / autonomy allowed-commands must hot-reload from
    // disk when the config-file stamp changes — no `channels run` restart.
    let temp = tempfile::TempDir::new().expect("temp dir");
    let config_path = temp.path().join("config.toml");

    // Build a valid config via round-trip serialization so every required
    // schema field is present; only the three hot-reload-relevant fields
    // vary between the initial and the rewritten config.
    let write_config =
        |owners: Vec<String>, guest_commands: Vec<String>, allowed_commands: Vec<String>| {
            let mut config = crate::config::Config::default();
            config.default_provider = Some("openrouter".to_string());
            config.autonomy.level = crate::security::AutonomyLevel::Supervised;
            config.autonomy.allowed_commands = allowed_commands;
            config.channels_config.approval_owners = owners;
            config.channels_config.guest_allowed_commands = guest_commands;
            let toml = toml::to_string(&config).expect("serialize config");
            std::fs::write(&config_path, toml).expect("write config");
        };

    // Initial config: no owners, no guest commands, baseline allowlist.
    write_config(vec![], vec![], vec!["ls".to_string()]);

    let mut channels_by_name = HashMap::new();
    let channel: Arc<dyn Channel> = Arc::new(TelegramRecordingChannel::default());
    channels_by_name.insert(channel.name().to_string(), channel);

    let ctx = ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider: Arc::new(DummyProvider),
        default_provider: Arc::new("openrouter".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("startup-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 5,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions {
            rantaiclaw_dir: Some(temp.path().to_path_buf()),
            ..providers::ProviderRuntimeOptions::default()
        },
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(Vec::new()),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    };

    // First apply: seeds the store from the initial config.
    routing::maybe_apply_runtime_config_update(&ctx)
        .await
        .expect("initial apply");
    let initial = routing::runtime_defaults_snapshot(&ctx);
    assert!(initial.approval_owners.is_empty());
    assert!(!ctx.security.is_command_allowed("brew --version"));

    // Rewrite config with new owners, guest commands, and an extra
    // autonomy allowed-command. Sleep ensures the mtime/len stamp changes.
    std::thread::sleep(std::time::Duration::from_millis(10));
    write_config(
        vec!["rantaiclaw_user".to_string()],
        vec!["echo *".to_string()],
        vec!["ls".to_string(), "brew".to_string()],
    );

    // Second apply: stamp changed -> reload.
    routing::maybe_apply_runtime_config_update(&ctx)
        .await
        .expect("reload apply");

    let reloaded = routing::runtime_defaults_snapshot(&ctx);
    assert_eq!(
        reloaded.approval_owners.as_slice(),
        &["rantaiclaw_user".to_string()],
        "owners hot-reloaded into the runtime store"
    );
    assert!(
        crate::approval::can_approve(&reloaded.approval_owners, "rantaiclaw_user"),
        "new owner recognized by can_approve via the live snapshot"
    );
    // guest_gate rebuilt: a non-owner may now run the guest command.
    assert!(
        reloaded.guest_gate.command_permitted("echo hi"),
        "guest_gate hot-reloaded the new guest_allowed_command"
    );
    // Security policy picked up the newly-owner-allowed command.
    assert!(
        ctx.security.is_command_allowed("brew --version"),
        "autonomy allowed_commands synced into the live SecurityPolicy"
    );

    // live_approval_owners mirrors the snapshot owners for reply auth.
    assert_eq!(
        routing::live_approval_owners(&ctx).as_slice(),
        &["rantaiclaw_user".to_string()]
    );
}

/// Build a `ChannelRuntimeContext` around one recording Telegram channel,
/// pointed at `dir` for config reloads. Shared by the allowlist tests below.
fn allowlist_test_ctx(
    dir: &std::path::Path,
    channel: Arc<TelegramRecordingChannel>,
) -> ChannelRuntimeContext {
    let mut channels_by_name: HashMap<String, Arc<dyn Channel>> = HashMap::new();
    channels_by_name.insert("telegram".to_string(), channel);
    ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider: Arc::new(DummyProvider),
        default_provider: Arc::new("openrouter".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("startup-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 5,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions {
            rantaiclaw_dir: Some(dir.to_path_buf()),
            ..providers::ProviderRuntimeOptions::default()
        },
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(Vec::new()),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    }
}

/// The operator-reported bug: saving a Telegram allowlist from the console
/// used to require restarting the whole managed service — which hosts the
/// gateway, so the save killed the request that made it. The runtime holds
/// every live channel handle and already re-reads config per message, so the
/// new list must reach the channel with no restart at all.
#[tokio::test]
async fn allowlist_edit_reaches_the_live_channel_without_restart() {
    // The shared resource: the process environment.
    let _env_guard = crate::test_env::ENV_LOCK.lock().await;
    // The shared resource: the process-global proxy client cache.
    let _proxy_state = crate::test_proxy::PROXY_STATE_LOCK.lock().await;
    let temp = tempfile::TempDir::new().expect("temp dir");
    let config_path = temp.path().join("config.toml");

    let write_config = |allowed: Vec<String>| {
        let mut config = crate::config::Config::default();
        config.default_provider = Some("openrouter".to_string());
        // Built through serde from a minimal object, matching how the
        // gateway constructs one (`config_api.rs`) — TelegramConfig has no
        // `Default`, and adding one is a production change this plan does
        // not own.
        config.channels_config.telegram = Some(
            serde_json::from_value(serde_json::json!({
                "bot_token": "111:aaaaaaaaaaaaaaaaaaaaaaaaa",
                "allowed_users": allowed,
            }))
            .expect("build TelegramConfig"),
        );
        let toml = toml::to_string(&config).expect("serialize config");
        std::fs::write(&config_path, toml).expect("write config");
    };

    write_config(vec!["user_a".to_string()]);

    let channel = Arc::new(TelegramRecordingChannel::default());
    let ctx = allowlist_test_ctx(temp.path(), Arc::clone(&channel));

    routing::maybe_apply_runtime_config_update(&ctx)
        .await
        .expect("initial apply");

    // Stamp is mtime+len, so the rewrite must be distinguishable.
    std::thread::sleep(std::time::Duration::from_millis(10));
    write_config(vec!["user_a".to_string(), "user_b".to_string()]);

    routing::maybe_apply_runtime_config_update(&ctx)
        .await
        .expect("reload apply");

    let applied = channel
        .applied_allowlists
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    assert_eq!(
        applied.last().map(Vec::as_slice),
        Some(["user_a".to_string(), "user_b".to_string()].as_slice()),
        "the edited allowlist reached the live channel handle"
    );
}

/// The re-add half of the allowlist race: a sender added back to the
/// allowlist must reach the live channel from the config file watch alone —
/// no other message may pass through dispatch to trigger the refresh dispatch
/// itself runs. Reuses `allowlist_test_ctx`; the only new thing under test is
/// the watch task, not the config-file plumbing
/// `allowlist_edit_reaches_the_live_channel_without_restart` already covers.
#[tokio::test]
async fn a_re_added_sender_reaches_the_live_channel_from_the_file_watch_alone() {
    // The shared resource: the process environment.
    let _env_guard = crate::test_env::ENV_LOCK.lock().await;
    // The shared resource: the process-global proxy client cache.
    let _proxy_state = crate::test_proxy::PROXY_STATE_LOCK.lock().await;
    let temp = tempfile::TempDir::new().expect("temp dir");
    let config_path = temp.path().join("config.toml");

    let write_config = |allowed: Vec<String>| {
        let mut config = crate::config::Config::default();
        config.default_provider = Some("openrouter".to_string());
        config.channels_config.telegram = Some(
            serde_json::from_value(serde_json::json!({
                "bot_token": "111:aaaaaaaaaaaaaaaaaaaaaaaaa",
                "allowed_users": allowed,
            }))
            .expect("build TelegramConfig"),
        );
        std::fs::write(
            &config_path,
            toml::to_string(&config).expect("serialize config"),
        )
        .expect("write config");
    };

    write_config(vec![]);

    let channel = Arc::new(TelegramRecordingChannel::default());
    let ctx = Arc::new(allowlist_test_ctx(temp.path(), Arc::clone(&channel)));

    routing::maybe_apply_runtime_config_update(&ctx)
        .await
        .expect("initial apply");

    let shutdown = CancellationToken::new();
    let handle = spawn_config_watch_refresh(Arc::clone(&ctx), shutdown.clone())
        .expect("a runtime with a resolvable config path spawns a watch task");

    // Stamp is mtime+len, so the rewrite must be distinguishable. Nothing
    // else in this test ever calls `maybe_apply_runtime_config_update` or
    // dispatches a message — the watch task is the only path that can make
    // this land.
    std::thread::sleep(std::time::Duration::from_millis(10));
    write_config(vec!["watcher_test_user".to_string()]);

    let saw_it = tokio::time::timeout(std::time::Duration::from_secs(2), async {
        loop {
            let applied = channel
                .applied_allowlists
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .last()
                .cloned();
            if applied.as_deref() == Some(["watcher_test_user".to_string()].as_slice()) {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await;

    shutdown.cancel();
    handle.await.expect("watch task joins cleanly on shutdown");

    saw_it.expect("the re-added sender must reach the live channel from the watch alone");
}

/// The revocation half of the allowlist race: a message from a sender the
/// listener already let through must still be dropped by dispatch if the
/// sender was revoked before dispatch got to it — the exact race a queued
/// message can hit.
/// Reuses `TelegramRecordingChannel`'s own `is_sender_still_allowed` (an
/// honest exact-match fake, the same rule Lark/Discord/Slack use for real),
/// so this exercises dispatch's re-check itself, not the config-file plumbing
/// `allowlist_edit_reaches_the_live_channel_without_restart` already covers.
#[tokio::test]
async fn a_revoked_sender_is_dropped_by_dispatch_after_the_refresh() {
    // The shared resource: the process environment.
    let _env_guard = crate::test_env::ENV_LOCK.lock().await;
    // The shared resource: the process-global proxy client cache.
    let _proxy_state = crate::test_proxy::PROXY_STATE_LOCK.lock().await;
    let temp = tempfile::TempDir::new().expect("temp dir");
    let config_path = temp.path().join("config.toml");

    let write_config = |allowed: Vec<String>| {
        let mut config = crate::config::Config::default();
        config.default_provider = Some("openrouter".to_string());
        config.channels_config.telegram = Some(
            serde_json::from_value(serde_json::json!({
                "bot_token": "111:aaaaaaaaaaaaaaaaaaaaaaaaa",
                "allowed_users": allowed,
            }))
            .expect("build TelegramConfig"),
        );
        std::fs::write(
            &config_path,
            toml::to_string(&config).expect("serialize config"),
        )
        .expect("write config");
    };

    write_config(vec!["user_a".to_string()]);
    let channel = Arc::new(TelegramRecordingChannel::default());
    let ctx = Arc::new(allowlist_test_ctx(temp.path(), Arc::clone(&channel)));

    let msg_from_a = || traits::ChannelMessage {
        sender_aliases: Vec::new(),
        id: "msg-1".to_string(),
        sender: "user_a".to_string(),
        reply_target: "chat-1".to_string(),
        content: "hello".to_string(),
        channel: "telegram".to_string(),
        timestamp: 1,
        thread_ts: None,
        reply_anchor: None,
        is_direct: false,
    };

    // Revoke, then deliver: the message must be dropped, nothing sent.
    std::thread::sleep(std::time::Duration::from_millis(10));
    write_config(vec![]);
    process_channel_message(Arc::clone(&ctx), msg_from_a(), CancellationToken::new()).await;
    assert!(
        channel.sent_messages.lock().await.is_empty(),
        "a revoked sender's queued message must not be sent"
    );

    // Re-add, then deliver again — no other message in between: it must go
    // through, since the SAME dispatch call refreshes and re-checks.
    std::thread::sleep(std::time::Duration::from_millis(10));
    write_config(vec!["user_a".to_string()]);
    process_channel_message(Arc::clone(&ctx), msg_from_a(), CancellationToken::new()).await;
    assert_eq!(
        channel.sent_messages.lock().await.len(),
        1,
        "a re-added sender's very next message must be answered, with no restart"
    );
}

/// An allowlist change is safety-relevant, so it must apply even when the
/// — usually unrelated — new provider cannot be built. Applying it only on
/// the success path would mean a *tightened* allowlist silently waited on an
/// API key, which is the same shape as the autonomy bug fixed earlier.
#[tokio::test]
async fn allowlist_applies_even_when_the_provider_fails_to_build() {
    // The shared resource: the process environment.
    let _env_guard = crate::test_env::ENV_LOCK.lock().await;
    // The shared resource: the process-global proxy client cache.
    let _proxy_state = crate::test_proxy::PROXY_STATE_LOCK.lock().await;
    let temp = tempfile::TempDir::new().expect("temp dir");
    let config_path = temp.path().join("config.toml");

    let write_config = |allowed: Vec<String>| {
        let mut config = crate::config::Config::default();
        // No API key for a provider that requires one -> build fails.
        config.default_provider = Some("openai".to_string());
        config.api_key = None;
        // Built through serde from a minimal object, matching how the
        // gateway constructs one (`config_api.rs`) — TelegramConfig has no
        // `Default`, and adding one is a production change this plan does
        // not own.
        config.channels_config.telegram = Some(
            serde_json::from_value(serde_json::json!({
                "bot_token": "111:aaaaaaaaaaaaaaaaaaaaaaaaa",
                "allowed_users": allowed,
            }))
            .expect("build TelegramConfig"),
        );
        let toml = toml::to_string(&config).expect("serialize config");
        std::fs::write(&config_path, toml).expect("write config");
    };

    write_config(vec!["user_a".to_string(), "user_b".to_string()]);

    let channel = Arc::new(TelegramRecordingChannel::default());
    let ctx = allowlist_test_ctx(temp.path(), Arc::clone(&channel));

    // The reload must not fail even though the provider build does.
    routing::maybe_apply_runtime_config_update(&ctx)
        .await
        .expect("apply despite provider build failure");

    std::thread::sleep(std::time::Duration::from_millis(10));
    // Tighten: remove user_b. This is the direction that must never stall.
    write_config(vec!["user_a".to_string()]);

    routing::maybe_apply_runtime_config_update(&ctx)
        .await
        .expect("reload despite provider build failure");

    let applied = channel
        .applied_allowlists
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    assert_eq!(
        applied.last().map(Vec::as_slice),
        Some(["user_a".to_string()].as_slice()),
        "tightened allowlist applied even though the provider could not be built"
    );
}

/// Write a config whose provider cannot be built (no key for a provider that
/// requires one), carrying the owner list, guest allowances, temperature and
/// `autonomous_tools` under test. Everything here is on the *security* half
/// of the config, which the failure branch used to drop.
fn write_broken_provider_config(
    config_path: &std::path::Path,
    owners: Vec<String>,
    guest_tools: Vec<String>,
    temperature: f64,
    autonomous_tools: bool,
) {
    write_provider_config(
        config_path,
        "openai",
        owners,
        guest_tools,
        temperature,
        autonomous_tools,
    );
}

fn write_provider_config(
    config_path: &std::path::Path,
    provider: &str,
    owners: Vec<String>,
    guest_tools: Vec<String>,
    temperature: f64,
    autonomous_tools: bool,
) {
    let mut config = crate::config::Config::default();
    config.default_provider = Some(provider.to_string());
    config.api_key = None;
    config.default_temperature = temperature;
    config.channels_config.approval_owners = owners;
    config.channels_config.guest_allowed_tools = guest_tools;
    config.channels_config.autonomous_tools = autonomous_tools;
    let toml = toml::to_string(&config).expect("serialize config");
    std::fs::write(config_path, toml).expect("write config");
}

/// The failure branch used to carry forward exactly three fields, so an
/// operator removing a compromised owner in the same edit that left the
/// provider unbuildable got the removal persisted to disk and never applied
/// — and the stamp advanced, so nothing retried it.
#[tokio::test]
async fn owner_removal_applies_even_when_the_provider_fails_to_build() {
    // The shared resource: the process environment.
    let _env_guard = crate::test_env::ENV_LOCK.lock().await;
    // The shared resource: the process-global proxy client cache.
    let _proxy_state = crate::test_proxy::PROXY_STATE_LOCK.lock().await;
    let temp = tempfile::TempDir::new().expect("temp dir");
    let config_path = temp.path().join("config.toml");
    let channel = Arc::new(TelegramRecordingChannel::default());
    let ctx = allowlist_test_ctx(temp.path(), Arc::clone(&channel));

    write_broken_provider_config(
        &config_path,
        vec![
            "rantaiclaw_operator".to_string(),
            "revoked_user".to_string(),
        ],
        Vec::new(),
        0.0,
        false,
    );
    routing::maybe_apply_runtime_config_update(&ctx)
        .await
        .expect("apply despite provider build failure");
    assert_eq!(
        routing::live_approval_owners(&ctx).len(),
        2,
        "both owners applied"
    );

    std::thread::sleep(std::time::Duration::from_millis(10));
    write_broken_provider_config(
        &config_path,
        vec!["rantaiclaw_operator".to_string()],
        Vec::new(),
        0.0,
        false,
    );
    routing::maybe_apply_runtime_config_update(&ctx)
        .await
        .expect("reload despite provider build failure");

    assert_eq!(
        routing::live_approval_owners(&ctx).as_slice(),
        &["rantaiclaw_operator".to_string()],
        "revoking an owner must apply even when the provider cannot be built"
    );
}

/// Same shape for the guest ceiling: it decides what a non-owner may run, so
/// a tightened guest list stalling behind a broken API key is a live gate
/// staying wider than the operator asked for.
#[tokio::test]
async fn guest_gate_applies_when_the_provider_fails_to_build() {
    // The shared resource: the process environment.
    let _env_guard = crate::test_env::ENV_LOCK.lock().await;
    // The shared resource: the process-global proxy client cache.
    let _proxy_state = crate::test_proxy::PROXY_STATE_LOCK.lock().await;
    let temp = tempfile::TempDir::new().expect("temp dir");
    let config_path = temp.path().join("config.toml");
    let channel = Arc::new(TelegramRecordingChannel::default());
    let ctx = allowlist_test_ctx(temp.path(), Arc::clone(&channel));

    write_broken_provider_config(
        &config_path,
        Vec::new(),
        vec!["web_search".to_string(), "shell".to_string()],
        0.0,
        false,
    );
    routing::maybe_apply_runtime_config_update(&ctx)
        .await
        .expect("apply despite provider build failure");
    let wide = routing::runtime_defaults_snapshot(&ctx).guest_gate;
    assert!(
        wide.tool_permitted("shell"),
        "seeded with the wider ceiling"
    );

    std::thread::sleep(std::time::Duration::from_millis(10));
    write_broken_provider_config(
        &config_path,
        Vec::new(),
        vec!["web_search".to_string()],
        0.0,
        false,
    );
    routing::maybe_apply_runtime_config_update(&ctx)
        .await
        .expect("reload despite provider build failure");

    let tightened = routing::runtime_defaults_snapshot(&ctx).guest_gate;
    assert!(
        !tightened.tool_permitted("shell"),
        "tightening the guest ceiling must apply even when the provider cannot be built"
    );
}

/// Regression guard for the inversion itself. `temperature` is not on the
/// exclusion list, so it must survive a provider-build failure. Under the old
/// include-list shape it did not — and neither would any field added later.
///
/// A missing key no longer makes the provider build fail (a keyless provider
/// builds and fails at request time), so the build-failure premise is an
/// unknown provider name, which still fails at construction.
#[tokio::test]
async fn a_non_excluded_defaults_field_is_applied_when_the_provider_fails() {
    // The shared resource: the process environment.
    let _env_guard = crate::test_env::ENV_LOCK.lock().await;
    // The shared resource: the process-global proxy client cache.
    let _proxy_state = crate::test_proxy::PROXY_STATE_LOCK.lock().await;
    let temp = tempfile::TempDir::new().expect("temp dir");
    let config_path = temp.path().join("config.toml");
    let channel = Arc::new(TelegramRecordingChannel::default());
    let ctx = allowlist_test_ctx(temp.path(), Arc::clone(&channel));

    write_provider_config(
        &config_path,
        "not-a-provider",
        Vec::new(),
        Vec::new(),
        0.25,
        false,
    );
    routing::maybe_apply_runtime_config_update(&ctx)
        .await
        .expect("apply despite provider build failure");

    std::thread::sleep(std::time::Duration::from_millis(10));
    write_provider_config(
        &config_path,
        "not-a-provider",
        Vec::new(),
        Vec::new(),
        0.75,
        false,
    );
    routing::maybe_apply_runtime_config_update(&ctx)
        .await
        .expect("reload despite provider build failure");

    let applied = routing::runtime_defaults_snapshot(&ctx);
    assert!(
        (applied.temperature - 0.75).abs() < f64::EPSILON,
        "a field absent from the exclusion list must apply, got {}",
        applied.temperature
    );
    assert_eq!(
        applied.default_provider, "openrouter",
        "the excluded provider field must still be held back"
    );
}

/// `autonomous_tools = false` re-arms the in-chat approval gate. It was read
/// once at startup, so an operator turning the gate back **on** was told
/// "Applied updated channel runtime config from disk" and got nothing.
#[tokio::test]
async fn autonomous_tools_change_is_applied_on_reload() {
    // The shared resource: the process environment.
    let _env_guard = crate::test_env::ENV_LOCK.lock().await;
    // The shared resource: the process-global proxy client cache.
    let _proxy_state = crate::test_proxy::PROXY_STATE_LOCK.lock().await;
    let temp = tempfile::TempDir::new().expect("temp dir");
    let config_path = temp.path().join("config.toml");
    let channel = Arc::new(TelegramRecordingChannel::default());
    let ctx = allowlist_test_ctx(temp.path(), Arc::clone(&channel));

    write_broken_provider_config(&config_path, Vec::new(), Vec::new(), 0.0, true);
    routing::maybe_apply_runtime_config_update(&ctx)
        .await
        .expect("apply despite provider build failure");
    assert!(
        routing::runtime_defaults_snapshot(&ctx).autonomous_tools,
        "opted out of gating"
    );

    std::thread::sleep(std::time::Duration::from_millis(10));
    write_broken_provider_config(&config_path, Vec::new(), Vec::new(), 0.0, false);
    routing::maybe_apply_runtime_config_update(&ctx)
        .await
        .expect("reload despite provider build failure");

    assert!(
        !routing::runtime_defaults_snapshot(&ctx).autonomous_tools,
        "re-arming the approval gate must not need a restart"
    );
}

/// An unstattable config used to return `Ok(())` with nothing logged, which
/// is indistinguishable from "nothing to do". The stamp must NOT advance, so
/// the edit still applies once the file is readable again — the atomic
/// temp-file-and-rename write makes a briefly-absent config real.
#[tokio::test]
async fn unreadable_config_warns_once_and_does_not_advance_the_stamp() {
    // The shared resource: the process environment.
    let _env_guard = crate::test_env::ENV_LOCK.lock().await;
    // The shared resource: the process-global proxy client cache.
    let _proxy_state = crate::test_proxy::PROXY_STATE_LOCK.lock().await;
    let temp = tempfile::TempDir::new().expect("temp dir");
    let config_path = temp.path().join("config.toml");
    let channel = Arc::new(TelegramRecordingChannel::default());
    let ctx = allowlist_test_ctx(temp.path(), Arc::clone(&channel));

    // No config file on disk yet.
    routing::maybe_apply_runtime_config_update(&ctx)
        .await
        .expect("an unreadable config is not an error for the caller");
    {
        let slot = ctx.runtime_config.lock().unwrap_or_else(|e| e.into_inner());
        assert!(slot.stamp_error_warned, "the failure was reported");
        assert!(
            slot.state.is_none(),
            "nothing was applied and no stamp was recorded"
        );
    }

    // The file appears: the edit must still land.
    write_broken_provider_config(
        &config_path,
        vec!["rantaiclaw_operator".to_string()],
        Vec::new(),
        0.0,
        false,
    );
    routing::maybe_apply_runtime_config_update(&ctx)
        .await
        .expect("apply once the config is readable");

    assert_eq!(
        routing::live_approval_owners(&ctx).as_slice(),
        &["rantaiclaw_operator".to_string()],
        "the stamp must not have been advanced past an unread config"
    );
    let slot = ctx.runtime_config.lock().unwrap_or_else(|e| e.into_inner());
    assert!(
        !slot.stamp_error_warned,
        "the latch re-arms so a later outage is reported again"
    );
}

/// The synthesised fallback hands the model a *guessed* autonomy preset that
/// the live gate is not enforcing. It must not be silent.
#[tokio::test]
async fn snapshot_fallback_warns_once() {
    let temp = tempfile::TempDir::new().expect("temp dir");
    let channel = Arc::new(TelegramRecordingChannel::default());
    let ctx = allowlist_test_ctx(temp.path(), Arc::clone(&channel));

    assert!(
        !ctx.runtime_config
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .fallback_warned,
        "nothing consulted the snapshot yet"
    );

    let _ = routing::runtime_defaults_snapshot(&ctx);
    assert!(
        ctx.runtime_config
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .fallback_warned,
        "taking the synthesised fallback must be reported"
    );

    // Still exactly one report after repeated per-message consultation.
    let _ = routing::runtime_defaults_snapshot(&ctx);
    assert!(
        ctx.runtime_config
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .fallback_warned
    );
}

/// The runtime defaults name the marker's preset only when it implies the
/// level the gate enforces. The config cannot stand in for the marker: it
/// cannot tell "no preset was chosen" from "the default", so a config-derived
/// preset names a preset for a profile that chose nothing. And a marker that
/// drifted from the gate's level names no preset at all — a prompt that
/// described "read-only" while the gate runs Supervised (or the reverse) would
/// describe a policy the runtime is not running.
#[test]
fn the_runtime_defaults_name_no_preset_the_gate_does_not_enforce() {
    use crate::approval::policy_writer::PolicyPreset;
    use crate::security::AutonomyLevel;

    let config = crate::config::Config::default();
    assert_eq!(
        config.autonomy.level,
        AutonomyLevel::Supervised,
        "the shipped default level the marker has to match"
    );
    assert!(
        !config.autonomy.always_ask.is_empty(),
        "the shipped default `always_ask` names the operator's own tools"
    );

    let policy_dir = tempfile::tempdir().expect("temp policy dir");
    let defaults = routing::runtime_defaults_from_config(&config, Some(policy_dir.path()));
    assert_eq!(
        defaults.autonomy_preset, None,
        "no marker means no preset, whatever the config says"
    );

    // The marker is written with the production writer, so the file on disk is
    // byte-for-byte what production writes and reads: `<policy_dir>/autonomy.toml`
    // with `[autonomy].preset`. A hand-written TOML string would let the test
    // pass against a format production never reads.
    crate::approval::policy_writer::write_active_preset(policy_dir.path(), PolicyPreset::Manual)
        .expect("write marker");
    let defaults = routing::runtime_defaults_from_config(&config, Some(policy_dir.path()));
    assert_eq!(
        defaults.autonomy_preset,
        Some(PolicyPreset::Manual),
        "Manual implies Supervised, the level the gate enforces — the marker decides"
    );

    // The drift case: Strict implies ReadOnly, the gate enforces Supervised.
    // The default carries no preset instead of naming one the gate not run.
    crate::approval::policy_writer::write_active_preset(policy_dir.path(), PolicyPreset::Strict)
        .expect("rewrite marker");
    let defaults = routing::runtime_defaults_from_config(&config, Some(policy_dir.path()));
    assert_eq!(
        defaults.autonomy_preset, None,
        "a marker whose preset implies another level than the gate enforces names no preset"
    );
}

/// A channel prompt names the preset the profile has, and names no preset
/// when the profile has none. The safety section used to be rendered from a
/// config-derived preset, so a profile that chose nothing was told it was
/// under "Manual (paranoid)" — a policy that was never selected.
///
/// The guest prompt carries the `## Safety + Approval Policy` heading, the
/// way the prompt the runtime builds at start-up does. The per-turn safety
/// section is spliced into the built prompt by that heading, so a prompt
/// without it keeps the start-up text and this test would pass whatever
/// preset the runtime carried. The floor assertion below is what proves the
/// splice happened.
///
/// The preset reaches the runtime the way production sets it: from the
/// profile's marker, through the runtime defaults. So this fails when the
/// prompt names a preset the marker does not name (a substituted one), and
/// when the preset comes from the config instead of the marker — the shipped
/// config reads as Manual, the preset that was never chosen.
#[tokio::test]
async fn the_channel_prompt_names_no_preset_without_one() {
    use crate::approval::policy_writer::PolicyPreset;

    // The guest prompt as the runtime builds it at start-up: the safety
    // heading is there, so the per-turn section reaches the prompt.
    const GUEST_PROMPT: &str =
        "## Safety + Approval Policy\n\nthe safety text from channel start-up\n";

    // The system prompt one guest turn is sent, for a runtime whose defaults
    // carry `preset`.
    async fn guest_prompt_with_preset(preset: Option<PolicyPreset>) -> String {
        let provider_impl = Arc::new(ReplyAndPromptProvider {
            reply: "ok".to_string(),
            system_prompts: std::sync::Mutex::new(Vec::new()),
        });
        let channel: Arc<dyn Channel> = Arc::new(RecordingChannel::default());
        let mut ctx = dispatch_ctx(
            vec![channel],
            provider_impl.clone(),
            seeded_defaults_slot(preset, gate_of(&[])),
        );
        {
            let inner = Arc::get_mut(&mut ctx).expect("the context is not shared yet");
            inner.guest_system_prompt = Arc::new(GUEST_PROMPT.to_string());
        }

        send_guest_message(&ctx, GUEST_SENDER, "guest-msg-1").await;

        let prompts = prompts_seen_by(&provider_impl);
        prompts
            .into_iter()
            .next()
            .expect("the guest turn reached the provider")
    }

    let (_env, _audit) = crate::test_env::redirect_audit_temp().await;

    // The profile's policy dir: the marker that names the chosen preset lives
    // here. There is no marker yet, so the profile has chosen no preset.
    let policy_dir = tempfile::tempdir().expect("temp policy dir");
    let config = crate::config::Config::default();
    let defaults = routing::runtime_defaults_from_config(&config, Some(policy_dir.path()));
    assert_eq!(
        defaults.autonomy_preset, None,
        "a profile with no marker has chosen no preset, whatever the config says"
    );

    let prompt = guest_prompt_with_preset(defaults.autonomy_preset).await;
    assert!(
        !prompt.contains("Active approval policy:"),
        "a profile with no preset must not be told one is in force:\n{prompt}"
    );
    assert!(
        prompt.contains("Do not bypass oversight or approval mechanisms."),
        "the safety floor must survive even with no preset:\n{prompt}"
    );

    // The positive control: a marker naming Manual puts Manual in the prompt.
    // Without it, the assertion above would hold for a prompt that names no
    // preset whatever the runtime carries.
    crate::approval::policy_writer::write_active_preset(policy_dir.path(), PolicyPreset::Manual)
        .expect("write marker");
    let defaults = routing::runtime_defaults_from_config(&config, Some(policy_dir.path()));
    assert_eq!(
        defaults.autonomy_preset,
        Some(PolicyPreset::Manual),
        "the marker decides the preset the prompt names"
    );

    let prompt = guest_prompt_with_preset(defaults.autonomy_preset).await;
    assert!(
        prompt.contains("Active approval policy: Manual (messaging channel)"),
        "the prompt must name the preset the marker names:\n{prompt}"
    );
}

/// The start-up prompt builder names the marker's preset only when it implies
/// the level the caller's gate enforces. Both channel audiences (owner and
/// guest) are rendered through this one builder, so a marker that drifted
/// from the seeded config — a hand edit of `config.toml`, or a failed
/// best-effort marker write — must leave the prompt on the generic safety
/// floor instead of describing a gate the runtime is not running.
#[tokio::test]
async fn the_startup_channel_prompt_names_no_preset_the_gate_does_not_enforce() {
    use crate::approval::policy_writer::{write_active_preset, PolicyPreset};
    use crate::channels::{build_system_prompt_with_mode, OwnerFiles, PromptAudience};
    use crate::security::AutonomyLevel;

    let _env = crate::test_env::ENV_LOCK.lock().await;
    let home = TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());
    let _profile_env =
        crate::test_env::EnvGuard::set("RANTAICLAW_PROFILE", "rt-preset-drift-startup");
    // The profile this test names in the environment has to exist: the
    // existence door refuses a name that names nothing.
    crate::profile::ProfileManager::ensure("rt-preset-drift-startup").expect("profile tree");
    let profile = crate::profile::ProfileManager::active().expect("profile tree");

    // The shipped default level: the gate every production caller seeds this
    // builder with when the operator changed nothing.
    let build = || {
        build_system_prompt_with_mode(
            std::path::Path::new("/"),
            "test-model",
            &[],
            &[],
            None,
            None,
            false,
            crate::config::SkillsPromptInjectionMode::Full,
            PromptAudience::Owner,
            OwnerFiles::Omit,
            AutonomyLevel::Supervised,
        )
    };

    // Drift: the marker says Off (implies Full) while the gate enforces
    // Supervised. The prompt describes neither — no "Active approval policy"
    // section at all, and the generic floor intact.
    write_active_preset(&profile.policy_dir(), PolicyPreset::Off).expect("write marker");
    let drifted = build();
    assert!(
        !drifted.contains("Active approval policy:"),
        "a marker whose preset implies another level than the gate enforces \
         must name no preset:\n{drifted}"
    );
    assert!(
        drifted.contains("Do not bypass oversight or approval mechanisms."),
        "the safety floor must survive the drift:\n{drifted}"
    );

    // The positive control: Manual implies Supervised, so the marker's preset
    // reaches the prompt.
    write_active_preset(&profile.policy_dir(), PolicyPreset::Manual).expect("rewrite marker");
    let matched = build();
    assert!(
        matched.contains("Active approval policy: Manual"),
        "a marker whose preset implies the enforced level reaches the prompt:\n{matched}"
    );
}

/// Two runtimes in one process used to share a global map keyed by config
/// path, so they clobbered each other's applied state. Each context now owns
/// its own.
#[tokio::test]
async fn two_runtimes_do_not_share_applied_config_state() {
    // The shared resource: the process environment.
    let _env_guard = crate::test_env::ENV_LOCK.lock().await;
    // The shared resource: the process-global proxy client cache.
    let _proxy_state = crate::test_proxy::PROXY_STATE_LOCK.lock().await;
    let temp_a = tempfile::TempDir::new().expect("temp dir");
    let temp_b = tempfile::TempDir::new().expect("temp dir");
    let ctx_a = allowlist_test_ctx(temp_a.path(), Arc::new(TelegramRecordingChannel::default()));
    let ctx_b = allowlist_test_ctx(temp_b.path(), Arc::new(TelegramRecordingChannel::default()));

    write_broken_provider_config(
        &temp_a.path().join("config.toml"),
        vec!["owner_a".to_string()],
        Vec::new(),
        0.0,
        false,
    );
    routing::maybe_apply_runtime_config_update(&ctx_a)
        .await
        .expect("apply for runtime A");

    assert_eq!(
        routing::live_approval_owners(&ctx_a).as_slice(),
        &["owner_a".to_string()]
    );
    assert!(
        routing::live_approval_owners(&ctx_b).is_empty(),
        "runtime B must not see runtime A's applied state"
    );
}

/// A config reload whose NEW provider can't be built must still apply the
/// non-provider settings. A safety autonomy downgrade bundled with a broken
/// provider previously never took effect — the reload returned early on the
/// keep-old-provider branch before touching the SecurityPolicy. The same
/// reload must also RE-READ the preset marker: a marker change takes effect
/// on a config reload, without a restart.
#[tokio::test]
async fn maybe_apply_runtime_config_update_rereads_the_preset_marker_when_provider_build_fails() {
    // The shared resource: the process environment.
    let _env_guard = crate::test_env::ENV_LOCK.lock().await;
    // The shared resource: the process-global proxy client cache.
    let _proxy_state = crate::test_proxy::PROXY_STATE_LOCK.lock().await;
    use crate::approval::policy_writer::PolicyPreset;

    let temp = tempfile::TempDir::new().expect("temp dir");
    let config_path = temp.path().join("config.toml");

    let write_config =
        |provider: &str, level: crate::security::AutonomyLevel, forbidden: Vec<String>| {
            let mut config = crate::config::Config::default();
            config.default_provider = Some(provider.to_string());
            config.autonomy.level = level;
            config.autonomy.workspace_only = false;
            if !forbidden.is_empty() {
                config.autonomy.forbidden_paths = forbidden;
            }
            let toml = toml::to_string(&config).expect("serialize config");
            std::fs::write(&config_path, toml).expect("write config");
        };

    // Initial: a buildable provider at Supervised autonomy — the level the
    // Manual marker implies, so the marker's preset may reach the prompt.
    write_config(
        "openrouter",
        crate::security::AutonomyLevel::Supervised,
        vec![],
    );

    // The profile's policy dir, with a marker that names Manual. The reload
    // reads the preset from here, so the marker — not the autonomy level — is
    // what the briefing is rendered from. It reaches the prompt only because
    // its level matches the gate's: a preset the gate does not enforce must
    // never be named to the model.
    //
    // The marker is written with the production writer, so the file on disk is
    // byte-for-byte what production writes and reads: `<policy_dir>/autonomy.toml`
    // with `[autonomy].preset`. A hand-written TOML string would let the test
    // pass against a format production never reads. The dir is the temp
    // profile's `policy/` subdir — the same shape as `<profile>/policy` — and
    // nothing here reads the operator's real HOME.
    let policy_dir = temp.path().join("policy");
    crate::approval::policy_writer::write_active_preset(&policy_dir, PolicyPreset::Manual)
        .expect("write marker");

    let mut channels_by_name = HashMap::new();
    let channel: Arc<dyn Channel> = Arc::new(TelegramRecordingChannel::default());
    channels_by_name.insert(channel.name().to_string(), channel);

    let ctx = ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider: Arc::new(DummyProvider),
        default_provider: Arc::new("openrouter".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("startup-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 5,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions {
            rantaiclaw_dir: Some(temp.path().to_path_buf()),
            ..providers::ProviderRuntimeOptions::default()
        },
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(
            crate::security::SecurityPolicy::from_config_with_policy_dir(
                &crate::config::Config::default().autonomy,
                &std::env::temp_dir(),
                Some(policy_dir.clone()),
            ),
        ),
        channel_approval: None,
        approval_owners: Arc::new(Vec::new()),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    };

    // The reload reads the marker from the policy dir bound to the security
    // policy — production binds the active profile's `<profile>/policy`, and
    // the reload reads that same binding. Pin it here, so a reload that read
    // the marker from anywhere else fails on this line instead of silently
    // reading no marker at all.
    assert_eq!(
        ctx.security.policy_dir.as_deref(),
        Some(policy_dir.as_path()),
        "the reload must read the marker from the policy dir bound to the runtime"
    );

    routing::maybe_apply_runtime_config_update(&ctx)
        .await
        .expect("initial apply");
    assert_eq!(
        ctx.security.effective_autonomy(),
        crate::security::AutonomyLevel::Supervised
    );
    assert_eq!(
        routing::runtime_defaults_snapshot(&ctx).autonomy_preset,
        Some(PolicyPreset::Manual),
        "the first apply takes the preset from the marker: Manual implies \
         Supervised, the level the gate enforces"
    );

    // The marker changes on disk between the two applies, and the config
    // downgrades the gate to ReadOnly in the same reload. Off implies Full,
    // so the new marker and the new gate disagree — the reload has to re-read
    // the marker AND refuse to name it: a preset the gate does not enforce
    // must not reach the prompt.
    //
    // Off is also the value that keeps every wrong answer distinguishable. A
    // reload that kept the first apply's preset answers Some(Manual); a
    // reload that derived the preset from the config level answers
    // Some(Strict) (ReadOnly derives Strict). Only a reload that re-read the
    // marker and enforced the invariant answers None.
    crate::approval::policy_writer::write_active_preset(&policy_dir, PolicyPreset::Off)
        .expect("rewrite marker");

    // Rewrite: an UNKNOWN provider (build fails) + a safety downgrade to ReadOnly.
    std::thread::sleep(std::time::Duration::from_millis(10));
    write_config(
        "totally-unknown-provider-xyz",
        crate::security::AutonomyLevel::ReadOnly,
        vec![],
    );

    routing::maybe_apply_runtime_config_update(&ctx)
        .await
        .expect("reload returns Ok even when the new provider build fails");

    // We took the keep-old-provider branch (the failure is recorded)...
    assert!(
        routing::last_reload_error(&ctx).is_some(),
        "a failed provider build should be recorded"
    );
    // ...yet the safety autonomy downgrade STILL took effect.
    assert_eq!(
        ctx.security.effective_autonomy(),
        crate::security::AutonomyLevel::ReadOnly,
        "autonomy downgrade must apply even when the new provider can't be built"
    );
    // ...and the briefing followed — by naming NO preset. The gate and the
    // briefing have to move together: `or_insert_with` on this path leaves an
    // existing store entry untouched, so without carrying the reloaded
    // defaults forward the prompt would keep describing the pre-reload
    // preset while the gate enforced ReadOnly.
    //
    // The briefing's answer to a drifted marker is `None`, not the marker's
    // preset: Off implies Full, the gate enforces ReadOnly, and a prompt that
    // said "shell commands execute without prompts" here would describe a
    // gate the runtime is not running — every acting tool is refused. Neither
    // the marker's preset (Off) nor the one the config level would derive
    // (Strict) nor the first apply's (Manual) may stand in for it; the
    // prompt falls back to the generic safety floor.
    assert_eq!(
        routing::runtime_defaults_snapshot(&ctx).autonomy_preset,
        None,
        "a marker whose preset implies another level than the gate enforces \
         must name no preset: gate ReadOnly with marker Off gives None"
    );

    // The reload really re-reads the marker, though: with the gate still
    // ReadOnly, a marker whose level MATCHES the gate reaches the prompt
    // again. Strict implies ReadOnly, so the next apply carries it — a
    // reload that never looked at the marker would keep None and fail here.
    crate::approval::policy_writer::write_active_preset(&policy_dir, PolicyPreset::Strict)
        .expect("rewrite marker to a level that matches the gate");
    std::thread::sleep(std::time::Duration::from_millis(10));
    write_config(
        "totally-unknown-provider-xyz",
        crate::security::AutonomyLevel::ReadOnly,
        vec![],
    );
    routing::maybe_apply_runtime_config_update(&ctx)
        .await
        .expect("reload with a matching marker");
    assert_eq!(
        routing::runtime_defaults_snapshot(&ctx).autonomy_preset,
        Some(PolicyPreset::Strict),
        "a marker whose preset implies the enforced level reaches the prompt"
    );

    // A reload must refresh the WHOLE `[autonomy]` section, not just the two
    // fields the old override slots carried. `forbidden_paths` was frozen at
    // whatever was on disk when the daemon started, so this phase fails on
    // pre-fix code. Autonomy is back at Full so the assertion cannot pass
    // vacuously through the read-only short-circuit.
    std::thread::sleep(std::time::Duration::from_millis(10));
    write_config(
        "openrouter",
        crate::security::AutonomyLevel::Full,
        vec!["/newly-forbidden".to_string()],
    );
    routing::maybe_apply_runtime_config_update(&ctx)
        .await
        .expect("third apply");
    assert_eq!(
        ctx.security.effective_autonomy(),
        crate::security::AutonomyLevel::Full
    );
    assert!(
        !ctx.security.is_path_allowed("/newly-forbidden/secret.txt"),
        "a forbidden path added by a reload must be enforced without a restart"
    );
    // The gate moved to Full; the marker still says Strict (ReadOnly). The
    // briefing follows without a restart — and names no preset, because the
    // marker implies a level the gate no longer runs.
    assert_eq!(
        routing::runtime_defaults_snapshot(&ctx).autonomy_preset,
        None,
        "the briefing tracks the gate on every reload, and a marker that no \
         longer matches it names no preset"
    );
}

#[tokio::test]
async fn maybe_apply_runtime_config_update_clears_pinned_sender_on_provider_switch() {
    // The shared resource: the process environment.
    let _env_guard = crate::test_env::ENV_LOCK.lock().await;
    // The shared resource: the process-global proxy client cache.
    let _proxy_state = crate::test_proxy::PROXY_STATE_LOCK.lock().await;
    // A per-sender override (set via /model in-channel) pins that sender to a
    // provider. A Web-UI provider switch rewrites config.toml; the reload must
    // CLEAR the override so the pinned sender follows the new default —
    // otherwise the switch never reaches them (the reported bug).
    let temp = tempfile::TempDir::new().expect("temp dir");
    let config_path = temp.path().join("config.toml");

    let write_config = |provider: &str, model: &str| {
        let mut config = crate::config::Config::default();
        config.default_provider = Some(provider.to_string());
        config.default_model = Some(model.to_string());
        let toml = toml::to_string(&config).expect("serialize config");
        std::fs::write(&config_path, toml).expect("write config");
    };

    write_config("openrouter", "model-a");

    let mut channels_by_name = HashMap::new();
    let channel: Arc<dyn Channel> = Arc::new(TelegramRecordingChannel::default());
    channels_by_name.insert(channel.name().to_string(), channel);

    let ctx = ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider: Arc::new(DummyProvider),
        default_provider: Arc::new("openrouter".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("model-a".to_string()),
        temperature: 0.0,

        max_tool_iterations: 5,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions {
            rantaiclaw_dir: Some(temp.path().to_path_buf()),
            ..providers::ProviderRuntimeOptions::default()
        },
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(Vec::new()),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    };

    // Seed the store from the initial config.
    routing::maybe_apply_runtime_config_update(&ctx)
        .await
        .expect("initial apply");

    // A sender pins their own provider/model in-channel — differs from the
    // default, so it is stored as an override.
    routing::set_route_selection(
        &ctx,
        "sender-1",
        ChannelRouteSelection {
            provider: "groq".to_string(),
            model: "model-b".to_string(),
        },
    );
    assert_eq!(
        routing::get_route_selection(&ctx, "sender-1").provider,
        "groq",
        "override is active before the switch"
    );

    // Operator switches provider in the Web UI → config.toml changes.
    std::thread::sleep(std::time::Duration::from_millis(10));
    write_config("deepseek", "model-c");
    routing::maybe_apply_runtime_config_update(&ctx)
        .await
        .expect("reload apply");

    // The pinned sender must now follow the new default (override cleared).
    let route = routing::get_route_selection(&ctx, "sender-1");
    assert_eq!(
        route.provider, "deepseek",
        "pinned sender re-based to the new provider after a Web-UI switch"
    );
    assert_eq!(
        route.model, "model-c",
        "pinned sender re-based to the new model"
    );
}

#[tokio::test]
async fn maybe_apply_runtime_config_update_keeps_provider_and_records_reason_on_build_failure() {
    // The shared resource: the process environment.
    let _env_guard = crate::test_env::ENV_LOCK.lock().await;
    // The shared resource: the process-global proxy client cache.
    let _proxy_state = crate::test_proxy::PROXY_STATE_LOCK.lock().await;
    // Switching to a provider that can't be built (unknown / no usable key)
    // must NOT swap the channel onto a broken provider: keep the working one,
    // advance the stamp (no per-message retry loop), and record the reason.
    let temp = tempfile::TempDir::new().expect("temp dir");
    let config_path = temp.path().join("config.toml");

    let write_config =
        |provider: &str, model: &str, routes: Vec<crate::config::ModelRouteConfig>| {
            let mut config = crate::config::Config::default();
            config.default_provider = Some(provider.to_string());
            config.default_model = Some(model.to_string());
            config.model_routes = routes;
            let toml = toml::to_string(&config).expect("serialize config");
            std::fs::write(&config_path, toml).expect("write config");
        };

    write_config("openrouter", "model-a", vec![fast_route()]);

    let mut channels_by_name = HashMap::new();
    let channel: Arc<dyn Channel> = Arc::new(TelegramRecordingChannel::default());
    channels_by_name.insert(channel.name().to_string(), channel);

    let ctx = ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider: Arc::new(DummyProvider),
        default_provider: Arc::new("openrouter".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("model-a".to_string()),
        temperature: 0.0,

        max_tool_iterations: 5,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions {
            rantaiclaw_dir: Some(temp.path().to_path_buf()),
            ..providers::ProviderRuntimeOptions::default()
        },
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(Vec::new()),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    };

    routing::maybe_apply_runtime_config_update(&ctx)
        .await
        .expect("initial apply");
    assert_eq!(
        routing::runtime_defaults_snapshot(&ctx).default_provider,
        "openrouter"
    );
    assert_eq!(
        routing::runtime_defaults_snapshot(&ctx)
            .model_routes
            .iter()
            .map(|route| route.hint.as_str())
            .collect::<Vec<_>>(),
        vec!["fast"],
        "the applied defaults carry the route table the file named"
    );

    // Switch to a provider that cannot be built, and to a DIFFERENT route
    // table while we are at it.
    std::thread::sleep(std::time::Duration::from_millis(10));
    write_config(
        "nonexistent-provider-xyz",
        "whatever",
        vec![crate::config::ModelRouteConfig {
            hint: "slow".to_string(),
            provider: "test-recording".to_string(),
            model: "slow-model".to_string(),
            api_key: None,
        }],
    );
    // Must return Ok (kept the old provider), not propagate the build error.
    routing::maybe_apply_runtime_config_update(&ctx)
        .await
        .expect("reload keeps old provider on failure");

    assert_eq!(
        routing::runtime_defaults_snapshot(&ctx).default_provider,
        "openrouter",
        "kept the working provider instead of swapping to a broken one"
    );
    assert!(
        routing::last_reload_error(&ctx).is_some(),
        "recorded the reload failure reason for surfacing"
    );
    // The provider that is still running is the OLD router, built with the OLD
    // table. The applied defaults must name the same table, or they would
    // describe routes the running router cannot resolve.
    assert_eq!(
        routing::runtime_defaults_snapshot(&ctx)
            .model_routes
            .iter()
            .map(|route| route.hint.as_str())
            .collect::<Vec<_>>(),
        vec!["fast"],
        "the route table stays frozen with the provider that could not be replaced"
    );
}

// When a provider+tool return the *same* call and result on every
// iteration, the loop-detector (`agent/loop_.rs`, 3 identical repeats)
// intentionally breaks early and force-summarizes with tools disabled,
// rather than running all the way to `max_tool_iterations`. The reply is a
// graceful wrap-up, not "Completed after N tool iterations." and not an
// error. (This asserts the current design, reconciled in plan 017.)
#[tokio::test]
async fn process_channel_message_respects_configured_max_tool_iterations_above_default() {
    let (_env, _audit) = crate::test_env::redirect_audit_temp().await;
    let channel_impl = Arc::new(RecordingChannel::default());
    let channel: Arc<dyn Channel> = channel_impl.clone();

    let mut channels_by_name = HashMap::new();
    channels_by_name.insert(channel.name().to_string(), channel);

    let runtime_ctx = Arc::new(ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider: Arc::new(IterativeToolProvider {
            required_tool_iterations: 11,
        }),
        default_provider: Arc::new("test-provider".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![Box::new(MockPriceTool)]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("test-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 12,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions::default(),
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(Vec::new()),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    });

    process_channel_message(
        runtime_ctx,
        traits::ChannelMessage {
            sender_aliases: Vec::new(),
            id: "msg-iter-success".to_string(),
            sender: "alice".to_string(),
            reply_target: "chat-iter-success".to_string(),
            content: "Loop until done".to_string(),
            channel: "test-channel".to_string(),
            timestamp: 1,
            thread_ts: None,
            reply_anchor: None,
            is_direct: false,
        },
        CancellationToken::new(),
    )
    .await;

    let sent_messages = channel_impl.sent_messages.lock().await;
    assert_eq!(sent_messages.len(), 1);
    assert!(sent_messages[0].starts_with("chat-iter-success:"));
    // Graceful force-summary reply — NOT the old "loop to N then complete"
    // behavior, and NOT a hard error.
    assert!(sent_messages[0].contains("Summary:"));
    assert!(!sent_messages[0].contains("Completed after 11 tool iterations."));
    assert!(!sent_messages[0].contains("⚠️ Error:"));
}

// Exhausting the tool-call budget is no longer a hard, user-facing error.
// The soft-cap (`agent/loop_.rs`) — or the loop-detector, whichever trips
// first for this identical-result fixture — force-summarizes with tools
// disabled so the user gets a best-effort wrap-up (mentioning `/continue`)
// instead of "⚠️ Error: Agent exceeded maximum tool iterations". (Current
// design, reconciled in plan 017.)
#[tokio::test]
async fn process_channel_message_reports_configured_max_tool_iterations_limit() {
    let (_env, _audit) = crate::test_env::redirect_audit_temp().await;
    let channel_impl = Arc::new(RecordingChannel::default());
    let channel: Arc<dyn Channel> = channel_impl.clone();

    let mut channels_by_name = HashMap::new();
    channels_by_name.insert(channel.name().to_string(), channel);

    let runtime_ctx = Arc::new(ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider: Arc::new(IterativeToolProvider {
            required_tool_iterations: 20,
        }),
        default_provider: Arc::new("test-provider".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![Box::new(MockPriceTool)]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("test-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 3,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions::default(),
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(Vec::new()),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    });

    process_channel_message(
        runtime_ctx,
        traits::ChannelMessage {
            sender_aliases: Vec::new(),
            id: "msg-iter-fail".to_string(),
            sender: "bob".to_string(),
            reply_target: "chat-iter-fail".to_string(),
            content: "Loop forever".to_string(),
            channel: "test-channel".to_string(),
            timestamp: 2,
            thread_ts: None,
            reply_anchor: None,
            is_direct: false,
        },
        CancellationToken::new(),
    )
    .await;

    let sent_messages = channel_impl.sent_messages.lock().await;
    assert_eq!(sent_messages.len(), 1);
    assert!(sent_messages[0].starts_with("chat-iter-fail:"));
    // Graceful force-summary reply — NOT the old hard "exceeded maximum
    // tool iterations" error.
    assert!(sent_messages[0].contains("Summary:"));
    assert!(!sent_messages[0].contains("⚠️ Error:"));
}

struct RecallMemory;

#[async_trait::async_trait]
impl Memory for RecallMemory {
    fn name(&self) -> &str {
        "recall-memory"
    }

    async fn store(
        &self,
        _key: &str,
        _content: &str,
        _category: crate::memory::MemoryCategory,
        _session_id: Option<&str>,
    ) -> anyhow::Result<()> {
        Ok(())
    }

    async fn recall(
        &self,
        _query: &str,
        _limit: usize,
        _scope: SessionScope<'_>,
    ) -> anyhow::Result<Vec<crate::memory::MemoryEntry>> {
        Ok(vec![crate::memory::MemoryEntry {
            id: "entry-1".to_string(),
            key: "memory_key_1".to_string(),
            content: "Age is 45".to_string(),
            category: crate::memory::MemoryCategory::Core,
            timestamp: "2026-02-20T00:00:00Z".to_string(),
            session_id: None,
            score: Some(0.9),
        }])
    }

    async fn get(&self, _key: &str) -> anyhow::Result<Option<crate::memory::MemoryEntry>> {
        Ok(None)
    }

    async fn list(
        &self,
        _category: Option<&crate::memory::MemoryCategory>,
        _scope: SessionScope<'_>,
    ) -> anyhow::Result<Vec<crate::memory::MemoryEntry>> {
        Ok(Vec::new())
    }

    async fn forget(&self, _key: &str) -> anyhow::Result<bool> {
        Ok(false)
    }

    async fn count(&self, _scope: SessionScope<'_>) -> anyhow::Result<usize> {
        Ok(1)
    }

    async fn health_check(&self) -> bool {
        true
    }
}

#[tokio::test]
async fn completion_guard_releases_waiters_on_panic() {
    // The bug: `mark_done()` was the last statement of the worker closure,
    // so a panic anywhere in the message path skipped it. The next message
    // from that sender then waited on a signal that would never come, and
    // after enough of those the dispatch loop stopped draining for EVERY
    // channel with nothing logging a deadlock.
    let completion = Arc::new(supervisor::InFlightTaskCompletion::new());

    let guarded = Arc::clone(&completion);
    let handle = tokio::spawn(async move {
        let _guard = supervisor::CompletionGuard(Arc::clone(&guarded));
        panic!("worker panicked mid-turn");
    });
    assert!(handle.await.is_err(), "the worker task must have panicked");

    // Bounded: a regression here hangs rather than fails, and a hanging test
    // in CI is worse than the bug.
    tokio::time::timeout(std::time::Duration::from_secs(5), completion.wait())
        .await
        .expect("waiters must be released even when the worker panics");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn completion_wait_survives_a_concurrent_mark_done() {
    // `notify_waiters()` stores no permit and `notified()` does not register
    // until first polled, so checking `done` and *then* awaiting left a
    // window where a concurrent `mark_done()` was lost.
    //
    // NOTE: this is a stress test, not a proof. The window is two adjacent
    // statements, so it does not reproduce deterministically; it is here to
    // catch a regression under load. The fix itself rests on Tokio's
    // documented `Notified::enable()` semantics.
    for _ in 0..500 {
        let completion = Arc::new(supervisor::InFlightTaskCompletion::new());
        let marker = Arc::clone(&completion);
        let waiter = Arc::clone(&completion);

        let m = tokio::spawn(async move { marker.mark_done() });
        let w = tokio::spawn(async move {
            tokio::time::timeout(std::time::Duration::from_secs(5), waiter.wait()).await
        });

        m.await.expect("marker task");
        w.await
            .expect("waiter task")
            .expect("wait must not hang when mark_done races it");
    }
}

#[test]
fn json_candidate_mid_line_is_rejected_before_parsing() {
    // The cheap guard that makes the stripper linear: a `{` with prose to its
    // left cannot be line-isolated, so it must be rejected without paying for
    // a parse of the entire remaining message.
    let msg = "the shape is {\"a\": 1} inline\n{\"b\": 2}\n";
    let inline = msg.find('{').expect("inline brace");
    assert!(
        !sanitize::json_candidate_starts_its_line(msg, inline),
        "a brace preceded by prose must be rejected before parsing"
    );

    let isolated = msg[inline + 1..].find('{').expect("isolated brace") + inline + 1;
    assert!(
        sanitize::json_candidate_starts_its_line(msg, isolated),
        "a brace that starts its line must still be considered"
    );
}

#[tokio::test]
async fn channel_error_replies_are_sanitized_before_delivery() {
    // The LLM-error arm delivered its raw error chain verbatim to an
    // arbitrary sender, including a guest, while the sibling failure path
    // sanitized. This drives the real dispatch loop rather than calling the
    // sanitizer directly, so reverting the call site fails the test.
    //
    // Scope note: `sanitize_api_error` scrubs secret-shaped tokens and caps
    // length. It does NOT strip local filesystem paths — the sibling path
    // does not either. Path leakage is a separate pre-existing defect on
    // both arms; this test pins only what this change delivers.
    let secret = "sk-not-a-real-key";
    let channel_impl = Arc::new(RecordingChannel::default());
    let channel: Arc<dyn Channel> = channel_impl.clone();

    let mut channels_by_name = HashMap::new();
    channels_by_name.insert(channel.name().to_string(), channel);

    let runtime_ctx = Arc::new(ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider: Arc::new(FailingProvider {
            error: format!("upstream rejected credential {secret}"),
        }),
        default_provider: Arc::new("test-provider".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("test-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 10,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions::default(),
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(Vec::new()),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    });

    let (tx, rx) = tokio::sync::mpsc::channel::<traits::ChannelMessage>(1);
    tx.send(traits::ChannelMessage {
        sender_aliases: Vec::new(),
        id: "1".to_string(),
        sender: "guest_user".to_string(),
        reply_target: "guest_user".to_string(),
        content: "hello".to_string(),
        channel: "test-channel".to_string(),
        timestamp: 1,
        thread_ts: None,
        reply_anchor: None,
        is_direct: false,
    })
    .await
    .unwrap();
    drop(tx);

    run_message_dispatch_loop(rx, runtime_ctx, 1, CancellationToken::new()).await;

    let sent_messages = channel_impl.sent_messages.lock().await;
    assert_eq!(sent_messages.len(), 1, "the error arm must still reply");
    assert!(
        !sent_messages[0].contains(secret),
        "a secret-shaped token must not reach a chat reply: {}",
        sent_messages[0]
    );
    assert!(
        sent_messages[0].contains("[REDACTED]"),
        "the reply must carry the scrubbed marker: {}",
        sent_messages[0]
    );
}

/// The reported leak, at the runtime level: the same person messaging the bot
/// privately and in a group used to share one history, so private turns were
/// injected verbatim into the prompt for the public chat — and persisted, so
/// it survived restarts.
/// `channel add` configures nothing; it points at `onboard`. That is an
/// informational outcome, and it used to `bail!` — so any script wrapping
/// `rantaiclaw channel add` saw a non-zero exit and treated it as a failure.
#[tokio::test]
async fn channel_add_reports_guidance_without_failing() {
    let config = Config::default();
    let result = admin::handle_command(
        crate::ChannelCommands::Add {
            channel_type: "telegram".to_string(),
        },
        &config,
    )
    .await;

    assert!(result.is_ok(), "guidance must not be reported as a failure");
    let text = admin::channel_add_guidance("telegram");
    assert!(text.contains("telegram"), "names the requested type");
    assert!(text.contains("onboard"), "points at the command that works");
}

/// Guidance is only an informational outcome for a type the catalog knows.
/// A type that is not in the catalog is a usage error and must exit non-zero.
#[tokio::test]
async fn channel_add_unknown_type_returns_error() {
    let config = Config::default();
    let err = admin::handle_command(
        crate::ChannelCommands::Add {
            channel_type: "nosuch".to_string(),
        },
        &config,
    )
    .await
    .unwrap_err();

    assert!(err.to_string().contains("nosuch"), "{err}");
}

/// A name that is not in the channel catalog is a usage error for `channel remove`.
#[tokio::test]
async fn channel_remove_unknown_name_returns_error() {
    let config = Config::default();
    let err = admin::handle_command(
        crate::ChannelCommands::Remove {
            name: "nosuch".to_string(),
        },
        &config,
    )
    .await
    .unwrap_err();

    assert!(err.to_string().contains("nosuch"), "{err}");
}

/// Same for `channel remove`.
#[tokio::test]
async fn channel_remove_reports_guidance_without_failing() {
    let config = Config::default();
    let result = admin::handle_command(
        crate::ChannelCommands::Remove {
            name: "telegram".to_string(),
        },
        &config,
    )
    .await;

    assert!(result.is_ok(), "guidance must not be reported as a failure");
    let text = admin::channel_remove_guidance("telegram", &config);
    assert!(text.contains("telegram"));
    assert!(text.contains("config.toml"), "says where to make the edit");
}

/// `channel remove` must name the config in use — the loaded config's path,
/// here a temp file — not a fixed `~/.rantaiclaw/config.toml` that may not be
/// the file the daemon reads.
#[test]
fn channel_remove_guidance_names_the_resolved_config_path() {
    let tmp = tempfile::TempDir::new().unwrap();
    let config_path = tmp.path().join("config.toml");
    let mut config = Config::default();
    config.config_path = config_path.clone();

    let text = admin::channel_remove_guidance("telegram", &config);
    assert!(text.contains("telegram"), "names the channel: {text}");
    assert!(
        text.contains(&config_path.display().to_string()),
        "names the config in use: {text}"
    );
    assert!(
        !text.contains("~/.rantaiclaw"),
        "must not print a fixed path the operator may not use: {text}"
    );
}

/// `channel add`/`channel remove` must not name `~/.rantaiclaw/config.toml`:
/// with profiles the active config can live anywhere, so guidance pointing at
/// a fixed path sends the operator to a file the daemon does not read. Both
/// must point at the active profile's `config.toml` instead.
///
/// The CLI enums used to be declared twice (the library's in `lib.rs` and a
/// second copy in `main.rs`) and this test also compared the two word for
/// word. The binary now renders the library's enum, so `lib.rs` holds the only
/// declaration and there is one place to check.
#[test]
fn channel_add_and_remove_long_help_names_the_profile_config() {
    /// Slice the `ChannelCommands` enum body out of `lib.rs`. The body ends
    /// at the first column-0 `}`, which is where the enum closes.
    fn enum_body(src: &str) -> &str {
        let start = src
            .find("enum ChannelCommands")
            .expect("the enum is declared in lib.rs");
        let end = src[start..]
            .find("\n}\n")
            .expect("the enum body closes at a column-0 brace")
            + start
            + "\n}\n".len();
        &src[start..end]
    }
    /// Slice one variant's `long_about` text, from its first line to the end
    /// of the string literal (the `")` that closes it).
    fn long_about<'a>(body: &'a str, header: &str) -> &'a str {
        let start = body.find(header).expect("the variant header is present");
        let end = body[start..]
            .find("\")")
            .expect("the long_about literal is closed")
            + start
            + "\")".len();
        &body[start..end]
    }

    let cli = enum_body(include_str!("../lib.rs"));

    assert!(
        !cli.contains("~/.rantaiclaw/config.toml"),
        "the CLI must not name a fixed config path: {cli}"
    );

    const ADD: &str = "Add a channel configuration.";
    const REMOVE: &str = "Remove a channel configuration.";
    assert!(
        long_about(cli, ADD).contains("the active profile's `config.toml`"),
        "`channel add` help must point at the profile in use: {}",
        long_about(cli, ADD)
    );
    assert!(
        long_about(cli, REMOVE).contains("the active profile's `config.toml`"),
        "`channel remove` help must point at the profile in use: {}",
        long_about(cli, REMOVE)
    );
}

/// Populate every channel section, so the factory has to build all of them.
///
/// Built through serde from minimal objects, matching how the gateway
/// constructs config (`config_api.rs`); several channel config structs have
/// no `Default`, and adding one is a production change this test does not own.
fn config_with_every_channel() -> Config {
    use serde_json::json;
    let mut config = Config::default();
    let c = &mut config.channels_config;
    c.telegram = serde_json::from_value(json!({
        "bot_token": "111:aaaaaaaaaaaaaaaaaaaaaaaaa", "allowed_users": []
    }))
    .expect("telegram");
    c.discord =
        serde_json::from_value(json!({"bot_token": "t", "allowed_users": []})).expect("discord");
    c.slack = serde_json::from_value(json!({
        "bot_token": "t", "app_token": "a", "channel_id": "C1", "allowed_users": []
    }))
    .expect("slack");
    c.mattermost = serde_json::from_value(json!({
        "url": "https://example.com", "bot_token": "t", "channel_id": "C1", "allowed_users": []
    }))
    .expect("mattermost");
    c.webhook = serde_json::from_value(json!({"port": 8080})).expect("webhook");
    c.imessage = serde_json::from_value(json!({"allowed_contacts": []})).expect("imessage");
    c.matrix = serde_json::from_value(json!({
        "homeserver": "https://example.org", "access_token": "t",
        "room_id": "!r:example.org", "allowed_users": []
    }))
    .expect("matrix");
    c.signal = serde_json::from_value(json!({
        "http_url": "http://localhost:8080", "account": "+15550000000",
        "allowed_from": [], "ignore_attachments": false, "ignore_stories": true
    }))
    .expect("signal");
    c.whatsapp = serde_json::from_value(json!({
        "mode": "cloud", "phone_number_id": "1", "access_token": "t",
        "verify_token": "v", "allowed_numbers": []
    }))
    .expect("whatsapp");
    c.linq = serde_json::from_value(json!({
        "api_token": "k", "from_phone": "+15550000001", "allowed_senders": []
    }))
    .expect("linq");
    c.nextcloud_talk = serde_json::from_value(json!({
        "base_url": "https://example.com", "app_token": "t", "allowed_users": []
    }))
    .expect("nextcloud_talk");
    c.email = serde_json::from_value(json!({
        "imap_host": "imap.example.com", "imap_port": 993, "imap_folder": "INBOX",
        "smtp_host": "smtp.example.com", "smtp_port": 587, "smtp_tls": true,
        "username": "u", "password": "p", "from_address": "bot@example.com",
        "idle_timeout_secs": 60
    }))
    .expect("email");
    c.irc = serde_json::from_value(json!({
        "server": "irc.example.org", "port": 6697, "nickname": "bot",
        "channels": ["#c"], "allowed_users": []
    }))
    .expect("irc");
    c.lark = serde_json::from_value(json!({
        "app_id": "a", "app_secret": "s", "allowed_users": [],
        "use_feishu": false, "receive_mode": "webhook"
    }))
    .expect("lark");
    c.dingtalk = serde_json::from_value(json!({
        "client_id": "a", "client_secret": "s", "allowed_users": []
    }))
    .expect("dingtalk");
    c.qq = serde_json::from_value(json!({
        "app_id": "a", "app_secret": "s", "allowed_users": []
    }))
    .expect("qq");
    config
}

/// A config with exactly one catalog channel's table populated, everything
/// else default. Lets a table-driven test iterate [`channel_catalog_keys`]
/// and check each key in isolation, the way a real single-channel deployment
/// (a WhatsApp-Web-only host, say) is actually shaped.
///
/// Panics on a key not in this match — that is the test failing loudly for a
/// catalog key nobody taught this builder about yet, not a silent no-op.
pub(crate) fn config_with_only_channel(key: &str) -> Config {
    use serde_json::json;
    let mut config = Config::default();
    let c = &mut config.channels_config;
    match key {
        "telegram" => {
            c.telegram = serde_json::from_value(json!({
                "bot_token": "111:aaaaaaaaaaaaaaaaaaaaaaaaa", "allowed_users": []
            }))
            .expect("telegram");
        }
        "discord" => {
            c.discord = serde_json::from_value(json!({"bot_token": "t", "allowed_users": []}))
                .expect("discord");
        }
        "slack" => {
            c.slack = serde_json::from_value(json!({
                "bot_token": "t", "app_token": "a", "channel_id": "C1", "allowed_users": []
            }))
            .expect("slack");
        }
        "mattermost" => {
            c.mattermost = serde_json::from_value(json!({
                "url": "https://example.com", "bot_token": "t", "channel_id": "C1", "allowed_users": []
            }))
            .expect("mattermost");
        }
        "webhook" => {
            c.webhook = serde_json::from_value(json!({"port": 8080})).expect("webhook");
        }
        "imessage" => {
            c.imessage = serde_json::from_value(json!({"allowed_contacts": []})).expect("imessage");
        }
        "matrix" => {
            c.matrix = serde_json::from_value(json!({
                "homeserver": "https://example.org", "access_token": "t",
                "room_id": "!r:example.org", "allowed_users": []
            }))
            .expect("matrix");
        }
        "signal" => {
            c.signal = serde_json::from_value(json!({
                "http_url": "http://localhost:8080", "account": "+15550000000",
                "allowed_from": [], "ignore_attachments": false, "ignore_stories": true
            }))
            .expect("signal");
        }
        "whatsapp" => {
            c.whatsapp = serde_json::from_value(json!({
                "mode": "cloud", "phone_number_id": "1", "access_token": "t",
                "verify_token": "v", "allowed_numbers": []
            }))
            .expect("whatsapp");
        }
        "whatsapp_web" => {
            c.whatsapp_web =
                serde_json::from_value(json!({"session_path": "wa.db"})).expect("whatsapp_web");
        }
        "linq" => {
            c.linq = serde_json::from_value(json!({
                "api_token": "k", "from_phone": "+15550000001", "allowed_senders": []
            }))
            .expect("linq");
        }
        "nextcloud_talk" => {
            c.nextcloud_talk = serde_json::from_value(json!({
                "base_url": "https://example.com", "app_token": "t", "allowed_users": []
            }))
            .expect("nextcloud_talk");
        }
        "email" => {
            c.email = serde_json::from_value(json!({
                "imap_host": "imap.example.com", "imap_port": 993, "imap_folder": "INBOX",
                "smtp_host": "smtp.example.com", "smtp_port": 587, "smtp_tls": true,
                "username": "u", "password": "p", "from_address": "bot@example.com",
                "idle_timeout_secs": 60
            }))
            .expect("email");
        }
        "irc" => {
            c.irc = serde_json::from_value(json!({
                "server": "irc.example.org", "port": 6697, "nickname": "bot",
                "channels": ["#c"], "allowed_users": []
            }))
            .expect("irc");
        }
        "lark" => {
            c.lark = serde_json::from_value(json!({
                "app_id": "a", "app_secret": "s", "allowed_users": [],
                "use_feishu": false, "receive_mode": "webhook"
            }))
            .expect("lark");
        }
        "dingtalk" => {
            c.dingtalk = serde_json::from_value(json!({
                "client_id": "a", "client_secret": "s", "allowed_users": []
            }))
            .expect("dingtalk");
        }
        "qq" => {
            c.qq = serde_json::from_value(json!({
                "app_id": "a", "app_secret": "s", "allowed_users": []
            }))
            .expect("qq");
        }
        other => panic!("config_with_only_channel: unknown catalog key {other:?}"),
    }
    config
}

/// Collect the WARN lines emitted while `run` executes. Thread-local via a
/// scoped subscriber, so parallel tests cannot see each other's events.
fn warnings_from(run: impl FnOnce()) -> String {
    let _capture = crate::test_capture::CAPTURE_LOCK.blocking_lock();
    #[derive(Clone, Default)]
    struct Buffer(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for Buffer {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0
                .lock()
                .expect("lock the log buffer")
                .extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl tracing_subscriber::fmt::MakeWriter<'_> for Buffer {
        type Writer = Self;

        fn make_writer(&self) -> Self::Writer {
            self.clone()
        }
    }

    let buffer = Buffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_max_level(tracing::Level::WARN)
        .with_ansi(false)
        .finish();
    tracing::subscriber::with_default(subscriber, run);
    let bytes = buffer.0.lock().expect("lock the log buffer").clone();
    String::from_utf8(bytes).expect("log output is utf-8")
}

/// A config that names a channel whose feature is not compiled into this
/// build must not start an empty supervisor for it, and must say why. Gated
/// to a build without `channel-matrix` — the one this case is actually
/// about; a build that DOES compile Matrix in has nothing to warn about here.
#[cfg(not(feature = "channel-matrix"))]
#[test]
fn a_matrix_only_config_in_a_build_without_the_feature_warns_and_does_not_start_it() {
    let config = config_with_only_channel("matrix");

    assert!(
        !crate::channels::any_catalog_channel_configured(&config),
        "nothing in this config can actually run, so the supervisor must not start"
    );

    let logged = warnings_from(|| {
        crate::channels::warn_configured_channels_that_will_not_start(&config);
    });
    assert!(
        logged.contains("matrix") && logged.to_lowercase().contains("compiled without"),
        "expected a WARN naming matrix and the missing feature, got: {logged:?}"
    );
}

/// The rule the whole effort hangs on: a channel may be used exactly when its
/// catalog row is `Supported`. Iterates the catalog so a newly added channel
/// is covered automatically, never a hand-typed list.
#[test]
fn channel_is_usable_matches_the_catalogs_support_axis() {
    for (key, _, support, _) in crate::channels::CHANNEL_CATALOG {
        assert_eq!(
            crate::channels::channel_is_usable(key),
            support == crate::channels::ChannelSupport::Supported,
            "channel_is_usable({key:?}) disagrees with the catalog"
        );
    }
}

/// `locked_channel_key_for_provisioner` only fires for a name that maps to an
/// actual catalog channel, and only when that channel is locked. A
/// non-channel setup topic (a runtime surface, a core section) must never be
/// refused: it has no catalog row to be locked against.
#[test]
fn locked_channel_key_for_provisioner_covers_every_registered_provisioner() {
    for (name, _) in crate::onboard::provision::registry::available() {
        let mapped = crate::channels::catalog_key_for_provisioner(name);
        let is_catalog_key = crate::channels::channel_catalog_keys().contains(&mapped);
        let expected = if is_catalog_key && !crate::channels::channel_is_usable(mapped) {
            Some(mapped)
        } else {
            None
        };
        assert_eq!(
            crate::channels::locked_channel_key_for_provisioner(name),
            expected,
            "provisioner {name:?} (mapped to {mapped:?})"
        );
    }
}

#[test]
fn locked_channel_key_for_provisioner_never_refuses_a_non_channel_topic() {
    assert_eq!(
        crate::channels::locked_channel_key_for_provisioner("gateway"),
        None
    );
    assert_eq!(
        crate::channels::locked_channel_key_for_provisioner("persona"),
        None
    );
}

/// `webhook` is in the catalog but is not a `Channel` implementer. The
/// gateway serves its route, so it is listed in `NON_CHANNEL_CATALOG_KEYS`
/// and the lock never covers it: there is no setup or pairing surface that
/// could refuse it.
#[test]
fn locked_channel_key_for_provisioner_never_refuses_webhook() {
    assert_eq!(
        crate::channels::locked_channel_key_for_provisioner("webhook"),
        None
    );
}

/// The webhook row reads `served by the gateway`, not a maturity rung, and it
/// is not usable. The row describes who serves it; the usability rule still
/// demands `Supported`, which the row has never carried. A future "just mark
/// it Supported" edit fails here, because that would hand a channel with no
/// `Channel` implementation to the factory, the cron gate and the prompt gate.
///
/// The wire value is pinned because the console reads it: `gateway_served` is
/// what leaves claw-ui's locked list (it filters on the old
/// `under_development` value) while staying a row no runtime surface accepts.
#[test]
fn the_webhook_row_is_gateway_served_and_never_usable() {
    let (_, _, support, verification) = CHANNEL_CATALOG
        .iter()
        .copied()
        .find(|(key, _, _, _)| *key == "webhook")
        .expect("webhook is in the catalog");
    assert_eq!(
        support,
        ChannelSupport::GatewayServed,
        "the webhook row says who serves it, not how mature it is"
    );
    assert_eq!(
        verification,
        ChannelVerification::NotDriven,
        "no one has driven a round trip through the webhook route's checklist"
    );
    assert!(
        !crate::channels::channel_is_usable("webhook"),
        "the webhook is served by the gateway; it is not a Channel implementer \
         and must never reach the factory, the cron gate or the prompt gate"
    );
    let value = serde_json::to_value(support).expect("support serializes");
    assert_eq!(
        value,
        serde_json::json!("gateway_served"),
        "the wire value on /api/v1/channels is part of the console contract"
    );
}

/// A configured webhook runs, because the gateway serves it, so the roster note
/// must never say "not started" about it. The "· not started" special case
/// stays exactly where it was: a configured, genuinely locked channel. The
/// support value is read from the catalog row, so this test tracks the row
/// rather than a hand-typed copy of it.
#[test]
fn a_configured_webhook_note_says_it_is_served_never_not_started() {
    let (_, _, support, verification) = CHANNEL_CATALOG
        .iter()
        .copied()
        .find(|(key, _, _, _)| *key == "webhook")
        .expect("webhook is in the catalog");
    let note = channel_roster_note(true, support, verification);
    assert!(
        !note.contains("not started"),
        "the webhook is served by the gateway; a configured webhook runs, got: {note}"
    );
    assert_eq!(
        note,
        format!(
            "configured · {} · {}",
            support.label(),
            verification.label()
        ),
        "a configured gateway-served row renders the ordinary configured line"
    );
}

/// A config whose only catalog entry is the webhook must produce no wont-start
/// warning at daemon start: the gateway serves the webhook, so there is
/// nothing configured that will fail to start. The warn loop skips
/// `NON_CHANNEL_CATALOG_KEYS` and must keep skipping it.
#[test]
fn a_webhook_only_config_gets_no_wont_start_warning() {
    let config = config_with_only_channel("webhook");
    let logged = warnings_from(|| {
        crate::channels::warn_configured_channels_that_will_not_start(&config);
    });
    assert!(
        !logged.contains("webhook"),
        "the gateway serves the webhook; a wont-start warning about it would be \
         false: {logged:?}"
    );
}

#[test]
fn locked_channel_key_for_provisioner_refuses_irc_but_not_whatsapp_web() {
    assert_eq!(
        crate::channels::locked_channel_key_for_provisioner("irc"),
        Some("irc")
    );
    assert_eq!(
        crate::channels::locked_channel_key_for_provisioner("whatsapp-web"),
        None
    );
}

/// The factory builds a channel exactly when its table is configured AND its
/// catalog row is usable — a locked channel's populated table never reaches
/// the fleet, a usable one always does. Iterates the catalog, not a literal
/// list of names, so a channel opened or locked later is covered for free.
#[test]
fn the_factory_builds_only_usable_configured_channels() {
    for key in crate::channels::channel_catalog_keys() {
        if crate::channels::NON_CHANNEL_CATALOG_KEYS.contains(&key) {
            continue;
        }
        let config = config_with_only_channel(key);
        let built: Vec<&str> = factory::build_configured_channels(&config)
            .into_iter()
            .map(|(k, _, _)| k)
            .collect();
        let expected = crate::channels::channel_is_usable(key)
            && crate::channels::channel_is_configured(key, &config);
        assert_eq!(
            built.contains(&key),
            expected,
            "key {key:?}: expected built={expected}, got {built:?}"
        );
    }
}

/// A locked channel's populated table gets one WARN naming it and the reason,
/// even when nothing about the build is missing — the reason here is the
/// catalog's own commitment, distinct from the "not compiled into this
/// build" case covered above.
#[test]
fn a_locked_channels_populated_table_warns_it_is_under_development() {
    let config = config_with_only_channel("irc");

    let logged = warnings_from(|| {
        crate::channels::warn_configured_channels_that_will_not_start(&config);
    });
    let reason_label = crate::channels::ChannelSupport::UnderDevelopment.label();
    assert!(
        logged.contains("irc") && logged.contains(reason_label),
        "expected a WARN naming irc and the reason, got: {logged:?}"
    );
}

/// The WARN names the table and the reason, never a value out of it.
#[test]
fn the_locked_channel_warn_carries_no_configured_value() {
    let config = config_with_only_channel("email");

    let logged = warnings_from(|| {
        crate::channels::warn_configured_channels_that_will_not_start(&config);
    });
    assert!(
        logged.contains("email"),
        "expected the WARN to name email, got: {logged:?}"
    );
    assert!(
        !logged.contains("smtp.example.com") && !logged.contains("imap.example.com"),
        "the WARN must not carry a configured value: {logged:?}"
    );
}

/// The provisioner-to-catalog-key mapping must resolve for every provisioner
/// the "Channel" category actually offers, not a hand-typed subset of it.
#[test]
fn the_provisioner_to_catalog_key_mapping_covers_every_channel_provisioner() {
    use crate::onboard::provision::registry;
    use crate::onboard::provision::traits::ProvisionerCategory;

    let mut checked = 0;
    for (name, _) in registry::available() {
        let Some(provisioner) = registry::provisioner_for(name) else {
            continue;
        };
        if provisioner.category() != ProvisionerCategory::Channel {
            continue;
        }
        checked += 1;
        let key = crate::channels::catalog_key_for_provisioner(name);
        assert!(
            crate::channels::channel_catalog_keys().contains(&key),
            "provisioner {name:?} maps to catalog key {key:?}, which is not in the catalog"
        );
    }
    assert!(
        checked >= 14,
        "expected the registry to still offer channel provisioners to check, got {checked}"
    );
}

/// A locked channel's `config.toml` section is read, never rewritten — the
/// lock only ever skips starting the channel.
#[tokio::test]
async fn a_locked_channels_config_section_is_never_rewritten() {
    let dir = tempfile::tempdir().expect("tempdir");
    let config_path = dir.path().join("config.toml");
    let original: &[u8] = b"[channels_config.irc]\nserver = \"irc.example.org\"\nport = 6697\nnickname = \"bot\"\nchannels = [\"#c\"]\nallowed_users = []\n";
    std::fs::write(&config_path, original).expect("write fixture");

    let config = Config::load_from_path(&config_path)
        .await
        .expect("load config");
    let _ = factory::build_configured_channels(&config);
    crate::channels::warn_configured_channels_that_will_not_start(&config);

    let after = std::fs::read(&config_path).expect("read back");
    assert_eq!(
        after, original,
        "a locked channel's config section must never be rewritten"
    );
}

/// The test that would have caught the reported defect: `channels doctor`
/// had no Mattermost branch, so an operator whose Mattermost bot token had
/// expired was told everything was healthy while that channel silently never
/// answered. `MattermostChannel::health_check` had no live caller at all.
///
/// The doctor and the runtime now build from one factory, so this asserts the
/// factory covers every catalog entry that is a real, USABLE `Channel` — a
/// locked one is configured but deliberately not built; that half is covered
/// by `the_factory_builds_only_usable_configured_channels` above.
#[test]
fn every_configured_channel_is_built_by_the_factory() {
    let config = config_with_every_channel();
    let built: Vec<&str> = factory::build_configured_channels(&config)
        .into_iter()
        .map(|(key, _, _)| key)
        .collect();

    for (key, display, _, _) in CHANNEL_CATALOG {
        if NON_CHANNEL_CATALOG_KEYS.contains(&key) {
            continue;
        }
        // Feature-gated channels are absent from a build that cannot run them.
        if !channel_is_configured(key, &config) {
            continue;
        }
        // A locked channel is configured but must not be built; that is this
        // effort's whole point, not the drift this test otherwise guards.
        if !crate::channels::channel_is_usable(key) {
            continue;
        }
        assert!(
            built.contains(&key),
            "{display} is configured but the factory does not build it — \
                 this is the drift that lost Mattermost from `channels doctor`"
        );
    }
}

/// D-5 (F-35). The supervisor names the health component and the per-channel
/// lock after `Channel::name()`, while the console, the catalog and the config
/// table all use the key the factory files the channel under. WhatsApp Web
/// reported `"whatsapp"` under the key `whatsapp_web`, so the console looked up
/// `channel:whatsapp_web`, found nothing, and never showed the channel running.
///
/// `name()` is called through the `Arc<dyn Channel>` the factory returns, the
/// same object the supervisor holds. An inherent method that happens to return
/// the right string does not satisfy this; only the trait method does.
///
/// Built twice because the two WhatsApp transports are never built together:
/// once as `config_with_every_channel` writes it (Cloud), and once with the
/// Cloud table swapped for a Web one.
#[test]
fn every_built_channel_reports_the_key_the_factory_files_it_under() {
    let mut web_config = config_with_every_channel();
    web_config.channels_config.whatsapp = None;
    web_config.channels_config.whatsapp_web = Some(crate::config::schema::WhatsAppWebConfig {
        // Never opened: the constructor only stores the path, `listen` opens it.
        session_path: "/nonexistent/rantaiclaw-guard/whatsapp.db".into(),
        pair_phone: None,
        pair_code: None,
        allowed_numbers: vec![],
    });

    let mut built = Vec::new();
    let mut mismatches = Vec::new();
    for config in [config_with_every_channel(), web_config] {
        for (key, _, channel) in factory::build_configured_channels(&config) {
            built.push(key);
            if channel.name() != key {
                mismatches.push(format!("`{key}` reports `{}`", channel.name()));
            }
        }
    }

    // Without these the guard could pass by never building the channel it is
    // about.
    assert!(
        built.contains(&"whatsapp"),
        "Cloud must be built: {built:?}"
    );
    #[cfg(feature = "whatsapp-web")]
    assert!(
        built.contains(&"whatsapp_web"),
        "Web must be built: {built:?}"
    );
    assert!(
        mismatches.is_empty(),
        "a channel reports a runtime name that differs from its factory key, so its health \
         component and lock are filed where the console never looks: {mismatches:?}"
    );
}

/// D-5. Each WhatsApp transport's inbound messages arrive keyed by its own
/// runtime name, so each has to find its own table and never borrow the other's.
/// Before the rename both arrived as `"whatsapp"`, and that one key fell through
/// from the Cloud table to the Web one.
#[test]
fn each_whatsapp_transport_finds_only_its_own_allowlist() {
    use serde_json::json;
    let mut cc = Config::default().channels_config;
    cc.whatsapp_web = Some(crate::config::schema::WhatsAppWebConfig {
        session_path: "/nonexistent/rantaiclaw-guard/whatsapp.db".into(),
        pair_phone: None,
        pair_code: None,
        allowed_numbers: vec!["+15550001111".into()],
    });

    let web_only = crate::channels::routing::channel_allowlists(&cc);
    assert_eq!(
        web_only.get("whatsapp_web"),
        Some(&vec!["+15550001111".to_string()]),
        "a Web message must find the Web table"
    );
    assert!(
        !web_only.contains_key("whatsapp"),
        "a Cloud-keyed message must not borrow the Web table: {web_only:?}"
    );

    cc.whatsapp = serde_json::from_value(json!({
        "phone_number_id": "1", "access_token": "t", "verify_token": "v",
        "allowed_numbers": ["+15550002222"]
    }))
    .expect("whatsapp");
    let both = crate::channels::routing::channel_allowlists(&cc);
    assert_eq!(
        both.get("whatsapp"),
        Some(&vec!["+15550002222".to_string()]),
        "a Cloud message must find only the Cloud table"
    );
    assert_eq!(
        both.get("whatsapp_web"),
        Some(&vec!["+15550001111".to_string()]),
        "a Web message must still find only the Web table"
    );

    // The key a live inbound Web message actually carries, rather than a string
    // this test wrote down: a message built the way the listener builds it has
    // to find the Web table under its own `channel`.
    #[cfg(feature = "whatsapp-web")]
    {
        use wa_rs_binary::jid::Jid;
        let inbound = crate::channels::whatsapp_web::WhatsAppWebChannel::inbound_channel_message(
            "3EB0ALLOWLIST",
            "+15550001111".into(),
            "15550001111@s.whatsapp.net".into(),
            "hello".into(),
            0,
            &Jid::pn("15550001111"),
        );
        assert_eq!(
            both.get(&inbound.channel),
            Some(&vec!["+15550001111".to_string()]),
            "an inbound Web message must find the Web table under the channel it carries"
        );
    }
}

/// D-5. WhatsApp Web answers pairing codes under `whatsapp_web`. On a host that
/// runs Web, `channels pair --channel whatsapp` minted a code no listener would
/// ever accept and printed it as though it would work. Where the Cloud API
/// runs, the same command still mints.
#[tokio::test]
async fn channel_pair_refuses_whatsapp_only_where_whatsapp_web_is_what_runs() {
    let _guard = crate::test_env::ENV_LOCK.lock().await;
    let tmp = tempfile::TempDir::new().unwrap();
    let _home = crate::test_env::HomeGuard::set(tmp.path());

    let mut web_only = Config::default();
    web_only.channels_config.whatsapp_web = Some(crate::config::schema::WhatsAppWebConfig {
        session_path: "/nonexistent/rantaiclaw-guard/whatsapp.db".into(),
        pair_phone: None,
        pair_code: None,
        allowed_numbers: vec![],
    });
    let mut with_cloud = web_only.clone();
    with_cloud.channels_config.whatsapp = Some(crate::config::schema::WhatsAppConfig {
        access_token: Some("t".into()),
        phone_number_id: Some("p".into()),
        verify_token: Some("v".into()),
        app_secret: None,
        allowed_numbers: vec![],
    });
    let pair = || crate::ChannelCommands::Pair {
        channel: "whatsapp".to_string(),
        ttl: 15,
        max_uses: None,
        no_owner: true,
    };

    let refused = admin::handle_command(pair(), &web_only).await;
    let store = admin::pairing_profile_root().map(|root| root.join("pairing_codes.json"));
    let stored_after_refusal = store.as_ref().is_ok_and(|path| path.exists());
    let minted = admin::handle_command(pair(), &with_cloud).await;
    let stored_after_mint = store.as_ref().is_ok_and(|path| path.exists());

    let err = refused.expect_err("a code no listener accepts must be refused, not minted");
    assert!(
        err.to_string().contains("whatsapp_web"),
        "the refusal must name the surface that works: {err}"
    );
    assert!(store.is_ok(), "the profile root must resolve");
    assert!(!stored_after_refusal, "nothing may reach the pairing store");
    assert!(
        minted.is_ok(),
        "the Cloud API is a listener for `whatsapp`: {minted:?}"
    );
    assert!(stored_after_mint, "the Cloud code must reach the store");
}

/// `channels pair --channel <locked>` has a real catalog row to accept, but
/// nothing will ever listen on it. It must refuse before minting, and a
/// usable channel plus `gateway` must still mint.
#[tokio::test]
async fn channel_pair_refuses_a_locked_channel_but_not_gateway() {
    let _guard = crate::test_env::ENV_LOCK.lock().await;
    let tmp = tempfile::TempDir::new().unwrap();
    let _home = crate::test_env::HomeGuard::set(tmp.path());

    // A supported channel mints only when it is configured; without a Telegram
    // section the not-configured refusal would trip on the `usable` case.
    let (config, _cfg_path) = telegram_config_in(&tmp, &[]);
    let locked = crate::ChannelCommands::Pair {
        channel: "irc".to_string(),
        ttl: 15,
        max_uses: None,
        no_owner: true,
    };
    let usable = crate::ChannelCommands::Pair {
        channel: "telegram".to_string(),
        ttl: 15,
        max_uses: None,
        no_owner: true,
    };
    let gateway = crate::ChannelCommands::Pair {
        channel: "gateway".to_string(),
        ttl: 15,
        max_uses: None,
        no_owner: true,
    };
    let locked_result = admin::handle_command(locked, &config).await;
    let usable_result = admin::handle_command(usable, &config).await;
    let gateway_result = admin::handle_command(gateway, &config).await;

    let err = locked_result.expect_err("a locked channel must be refused");
    assert!(
        err.to_string()
            .contains(ChannelSupport::UnderDevelopment.label()),
        "must name why it was refused: {err}"
    );
    assert!(usable_result.is_ok(), "{usable_result:?}");
    assert!(gateway_result.is_ok(), "{gateway_result:?}");
}

/// `channels pair --channel nope`: not a catalog key at all, so no channel
/// will ever answer a code minted for it. It must refuse before minting, and
/// nothing may reach the pairing store.
#[tokio::test]
async fn channel_pair_refuses_an_unknown_surface_and_leaves_the_store_empty() {
    let _guard = crate::test_env::ENV_LOCK.lock().await;
    let tmp = tempfile::TempDir::new().unwrap();
    let _home = crate::test_env::HomeGuard::set(tmp.path());

    let config = Config::default();
    let result = admin::handle_command(
        crate::ChannelCommands::Pair {
            channel: "nope".to_string(),
            ttl: 15,
            max_uses: None,
            no_owner: true,
        },
        &config,
    )
    .await;
    let store = admin::pairing_profile_root().map(|root| root.join("pairing_codes.json"));
    let stored = store.as_ref().is_ok_and(|path| path.exists());

    let err = result.expect_err("an unknown surface must be refused, not minted");
    assert!(
        err.to_string().contains("telegram"),
        "the refusal must list the surfaces that actually work: {err}"
    );
    assert!(store.is_ok(), "the profile root must resolve");
    assert!(!stored, "nothing may reach the pairing store");
}

/// `channels pair --channel telegram` on a config with no Telegram section:
/// the code would be minted for a channel nothing listens on. It must refuse
/// the same way `channel bind-telegram` already does, and mint nothing.
#[tokio::test]
async fn channel_pair_refuses_a_catalog_channel_that_is_not_configured() {
    let _guard = crate::test_env::ENV_LOCK.lock().await;
    let tmp = tempfile::TempDir::new().unwrap();
    let _home = crate::test_env::HomeGuard::set(tmp.path());

    let config = Config::default();
    let result = admin::handle_command(
        crate::ChannelCommands::Pair {
            channel: "telegram".to_string(),
            ttl: 15,
            max_uses: None,
            no_owner: true,
        },
        &config,
    )
    .await;
    let store = admin::pairing_profile_root().map(|root| root.join("pairing_codes.json"));
    let stored = store.as_ref().is_ok_and(|path| path.exists());

    let err = result
        .expect_err("an unconfigured channel must be refused, not minted")
        .to_string();
    assert!(err.contains("telegram"), "must name the channel: {err}");
    assert!(
        err.contains("onboard"),
        "must point at the command that works: {err}"
    );
    assert!(!stored, "nothing may reach the pairing store");
}

/// Assistant parity: the `issue_pairing_code` tool must refuse exactly the
/// surfaces the CLI refuses, so an assistant conversation cannot mint a code
/// the CLI would reject.
#[tokio::test]
async fn the_issue_pairing_code_tool_refuses_unknown_and_unconfigured_surfaces() {
    let _guard = crate::test_env::ENV_LOCK.lock().await;
    let tmp = tempfile::TempDir::new().unwrap();
    let _home = crate::test_env::HomeGuard::set(tmp.path());

    let tool = crate::tools::issue_pairing_code::IssuePairingCodeTool::new(
        Arc::new(crate::security::SecurityPolicy::default()),
        Arc::new(Config::default()),
    );
    let unknown = tool
        .execute(serde_json::json!({"channel": "nope"}))
        .await
        .unwrap();
    let unconfigured = tool
        .execute(serde_json::json!({"channel": "telegram"}))
        .await
        .unwrap();

    assert!(
        !unknown.success,
        "an unknown surface must not mint: {:?}",
        unknown.error
    );
    assert!(
        unknown.error.unwrap_or_default().contains("telegram"),
        "the refusal must list the surfaces that actually work"
    );
    assert!(
        !unconfigured.success,
        "an unconfigured channel must not mint: {:?}",
        unconfigured.error
    );
    let unconfigured_err = unconfigured.error.unwrap_or_default();
    assert!(
        unconfigured_err.contains("telegram"),
        "must name the channel: {unconfigured_err}"
    );
    assert!(
        unconfigured_err.contains("onboard"),
        "must point at the command that works: {unconfigured_err}"
    );
}

/// The refusal must not overreach: a configured, consumable channel still
/// mints. Driven through `pair_channel` directly so the returned code is
/// observable.
#[tokio::test]
async fn channel_pair_mints_for_a_configured_channel() {
    let _guard = crate::test_env::ENV_LOCK.lock().await;
    let tmp = tempfile::TempDir::new().unwrap();
    let _home = crate::test_env::HomeGuard::set(tmp.path());

    let (config, _cfg_path) = telegram_config_in(&tmp, &[]);
    let code = admin::pair_channel("telegram", &config, 15, None, true);

    let code = code.expect("a configured channel must mint");
    assert!(!code.is_empty(), "the minted code must be non-empty");
}

/// The roster is what `channel list` and `status` report. It used to be a
/// separate hand-maintained list documented as the single source of truth,
/// and it disagreed with what was actually constructed.
#[test]
fn roster_covers_exactly_the_catalog() {
    let config = config_with_every_channel();
    let roster = admin::channel_roster(&config);

    assert_eq!(roster.len(), CHANNEL_CATALOG.len());
    for (
        (key, display, support, verification),
        (roster_display, configured, roster_support, roster_verification),
    ) in CHANNEL_CATALOG.iter().zip(&roster)
    {
        assert_eq!(display, roster_display, "roster order follows the catalog");
        assert_eq!(
            *configured,
            channel_is_configured(key, &config),
            "{display} disagrees with the catalog's own predicate"
        );
        assert_eq!(
            support, roster_support,
            "{display}'s support tier must come from the catalog, not from the roster"
        );
        assert_eq!(
            verification, roster_verification,
            "{display}'s verification must come from the catalog, not from the roster"
        );
    }
}

/// `GET /api/v1/channels` hand-rolled its own list of `if`s and checked 7 of
/// the 11 channels that existed at the time — matrix, linq, irc and lark were
/// never added, so an operator polling the API was told those channels were
/// not configured when they were. The endpoint derives from the catalog now;
/// this is what fails if it ever goes back to a hand-written list.
///
/// The catalog is the oracle, not a second copy of the implementation's own
/// filter expression — comparing the endpoint against a re-derivation of
/// itself would pass no matter which channels either one missed.
#[test]
fn the_api_channel_list_covers_every_catalog_channel() {
    let config = config_with_every_channel();
    let api = crate::gateway::api_v1::configured_channel_keys(&config);

    for (key, display, _, _) in CHANNEL_CATALOG {
        // Feature-gated channels are absent from a build that cannot run them.
        if !channel_is_configured(key, &config) {
            continue;
        }
        assert!(
            api.contains(&key),
            "{display} is configured but `/api/v1/channels` omits it — this is \
             the drift that left the endpoint reporting 7 of 11 channels"
        );
    }
}

/// The completeness test above is satisfied by an endpoint that returns the
/// whole catalog unconditionally. This is the half that makes it mean
/// something: nothing configured, nothing reported.
#[test]
fn the_api_channel_list_reports_nothing_when_nothing_is_configured() {
    let api = crate::gateway::api_v1::configured_channel_keys(&Config::default());
    assert!(
        api.is_empty(),
        "an unconfigured install must report no channels, got: {api:?}"
    );
}

/// Feature-gated channels must be reported as unconfigured in a build that
/// cannot run them, never silently dropped.
#[test]
fn feature_gated_channels_follow_the_build() {
    let config = config_with_every_channel();
    let built: Vec<&str> = factory::build_configured_channels(&config)
        .into_iter()
        .map(|(key, _, _)| key)
        .collect();

    // Matrix is locked on top of being feature-gated, so the factory never
    // builds it in any build, on or off. Feature-gating itself is still
    // checked, through the roster's own answer, independent of the lock.
    assert!(
        !built.contains(&"matrix"),
        "matrix is locked; the factory must never build it regardless of the build's features"
    );
    assert_eq!(
        channel_is_configured("matrix", &config),
        cfg!(feature = "channel-matrix"),
        "the roster's feature-gating for matrix must still track the build"
    );
    assert_eq!(
        built.contains(&"lark"),
        cfg!(feature = "channel-lark"),
        "lark must be built exactly when its feature is on"
    );
    assert_eq!(
        channel_is_configured("lark", &config),
        cfg!(feature = "channel-lark"),
        "the roster agrees with the factory about the build"
    );
}

/// A filled `[channels_config.lark]` used to be silently ignored in the
/// default build: `channel_is_configured` answered no because the feature
/// that compiles `LarkChannel` was not on by default, so the daemon never
/// started it and the catalog row read "not configured" with no explanation.
/// Lark joined `default` in `Cargo.toml`, so this must hold unconditionally
/// now — unlike `feature_gated_channels_follow_the_build` above, this does
/// not compare against `cfg!(feature = "channel-lark")`, it asserts the
/// feature is simply on.
#[test]
fn lark_is_configured_in_the_default_build() {
    let config = config_with_every_channel();
    assert!(
        channel_is_configured("lark", &config),
        "a filled lark table must be configured in the default build"
    );
}

/// The "keep in sync" comment on `channel_supports_announce_delivery` asks
/// for an invariant nothing enforced. The factory can build fifteen channels;
/// cron delivers to three. That gap is deliberate — widening delivery is a
/// capability change, not a refactor — so this pins the advertised set
/// instead of letting it drift silently in either direction. Every advertised
/// channel must also be one the factory can actually build: a locked channel
/// dropped out of the gate entirely rather than staying advertised for a
/// factory that will never build it.
#[test]
fn announce_delivery_advertises_a_subset_of_what_the_factory_builds() {
    // The announce gate now derives from the catalog's `Supported` set
    // (`channel_is_usable`), so a future `Supported` row is automatically
    // accepted by cron delivery. This test still pins two contracts: every
    // advertised key is a real catalog entry, and every advertised key the
    // factory can construct from a complete config builds. WhatsApp Web has no
    // factory fallback — it goes through the runtime registry — so the
    // factory-build check skips it.
    let config = config_with_every_channel();
    let built: Vec<&str> = factory::build_configured_channels(&config)
        .into_iter()
        .map(|(key, _, _)| key)
        .collect();

    let advertised: Vec<&str> = CHANNEL_CATALOG
        .iter()
        .map(|(key, _, _, _)| *key)
        .filter(|key| channel_supports_announce_delivery(key))
        .collect();

    // The catalog is the single source of truth — iterate it the same way the
    // gate does, and assert every Supported row is announced.
    for &(key, _, support, _) in &CHANNEL_CATALOG {
        if support == ChannelSupport::Supported {
            assert!(
                channel_supports_announce_delivery(key),
                "{key} is Supported in the catalog but the announce gate skipped it — \
                 the gate is no longer derived from the catalog"
            );
        } else {
            assert!(
                !channel_supports_announce_delivery(key),
                "{key} is {support:?} in the catalog but the announce gate accepted it"
            );
        }
    }
    assert!(
        !advertised.is_empty(),
        "no Supported channels found; the catalog or gate changed shape"
    );
    for key in &advertised {
        if *key == "whatsapp_web" {
            // The runtime registry is the only delivery path; the factory
            // does not build a fresh WhatsApp Web instance. Other advertised
            // channels must be in the factory's fleet.
            continue;
        }
        assert!(
            built.contains(key),
            "{key} is advertised for cron delivery but the factory cannot build it"
        );
    }
}

#[test]
fn dm_and_group_history_do_not_merge() {
    let dm = conversation_history_key(&traits::ChannelMessage {
        sender_aliases: Vec::new(),
        id: "1".into(),
        sender: "alice".into(),
        reply_target: "private-chat".into(),
        content: "secret".into(),
        channel: "telegram".into(),
        timestamp: 1,
        thread_ts: None,
        reply_anchor: None,
        is_direct: false,
    });
    let group = conversation_history_key(&traits::ChannelMessage {
        sender_aliases: Vec::new(),
        id: "2".into(),
        sender: "alice".into(),
        reply_target: "-1009999".into(),
        content: "public".into(),
        channel: "telegram".into(),
        timestamp: 2,
        thread_ts: None,
        reply_anchor: None,
        is_direct: false,
    });

    assert_ne!(
        dm, group,
        "one person's DM and a group they share with the bot are not one conversation"
    );
}

/// A forum topic / platform thread is its own conversation, so replies in one
/// topic do not carry another topic's turns.
#[test]
fn threads_resolve_to_their_own_conversation() {
    let base = traits::ChannelMessage {
        sender_aliases: Vec::new(),
        id: "1".into(),
        sender: "alice".into(),
        reply_target: "chan99".into(),
        content: "hi".into(),
        channel: "discord".into(),
        timestamp: 1,
        thread_ts: None,
        reply_anchor: None,
        is_direct: false,
    };
    let parent = conversation_history_key(&base);
    let threaded = conversation_history_key(&traits::ChannelMessage {
        thread_ts: Some("thread42".into()),
        ..base
    });

    assert_ne!(parent, threaded);
}

/// History and `/model` routing must share one key. Leaving them different
/// reintroduces the same class in a quieter form: a pin set in one chat
/// following the person into every other chat they are in.
#[test]
fn route_override_key_follows_the_conversation_not_the_person() {
    let chat_a = conversation_history_key(&traits::ChannelMessage {
        sender_aliases: Vec::new(),
        id: "1".into(),
        sender: "alice".into(),
        reply_target: "chat-a".into(),
        content: "/model".into(),
        channel: "telegram".into(),
        timestamp: 1,
        thread_ts: None,
        reply_anchor: None,
        is_direct: false,
    });
    let chat_b = conversation_history_key(&traits::ChannelMessage {
        sender_aliases: Vec::new(),
        id: "2".into(),
        sender: "alice".into(),
        reply_target: "chat-b".into(),
        content: "hi".into(),
        channel: "telegram".into(),
        timestamp: 2,
        thread_ts: None,
        reply_anchor: None,
        is_direct: false,
    });

    assert_ne!(
        chat_a, chat_b,
        "a /model pin must not follow the sender into another chat"
    );
}

/// One Telegram update, as the Bot API delivers it: a message in `chat`,
/// optionally inside a forum topic.
///
/// The chat id picks the chat type: positive is a one-to-one chat (Telegram's
/// `private`), negative is a group or supergroup. Without `chat.type` set the
/// parser's `is_direct` falls through to `false` and a fixture described as a
/// DM is treated as a group, which the DM-detection catalog and prompt would
/// then disagree with.
fn telegram_update(message_id: i64, chat: i64, topic: Option<i64>) -> serde_json::Value {
    let chat_type = if chat > 0 { "private" } else { "supergroup" };
    let mut message = serde_json::json!({
        "message_id": message_id,
        "text": "hi",
        "from": { "id": 555 },
        "chat": { "id": chat, "type": chat_type },
    });
    if let Some(topic) = topic {
        message["message_thread_id"] = serde_json::json!(topic);
    }
    serde_json::json!({ "update_id": message_id, "message": message })
}

/// The conversation key Telegram's own parser produces for `update`.
fn telegram_key(update: &serde_json::Value) -> String {
    let channel =
        crate::channels::telegram::TelegramChannel::new("t".into(), vec!["*".into()], false);
    let (msg, _) = channel
        .parse_update_message(update)
        .expect("the update parses");
    conversation_history_key(&msg)
}

/// The conversation key Discord's own classifier produces for a message.
fn discord_key(message_id: &str, channel_id: &str) -> String {
    let channel = crate::channels::discord::DiscordChannel::new(
        "t".into(),
        None,
        vec!["*".into()],
        false,
        false,
    );
    let payload = serde_json::json!({
        "id": message_id,
        "channel_id": channel_id,
        "content": "hi",
        "author": { "id": "U_OK", "username": "rantaiclaw_user" },
    });
    match channel.classify_inbound(&payload, "U_BOT") {
        crate::channels::discord::DiscordInbound::Deliver(msg) => conversation_history_key(&msg),
        other => panic!("the message must be delivered: {other:?}"),
    }
}

/// The conversation key Slack's own classifier produces for a message.
fn slack_key(message: &serde_json::Value) -> String {
    let channel = crate::channels::slack::SlackChannel::new(
        "xoxb-placeholder".into(),
        None,
        vec!["*".into()],
    );
    match channel.classify_inbound(message, "U_BOT", "", "C_CHAN") {
        crate::channels::slack::SlackInbound::Deliver(msg) => conversation_history_key(&msg),
        other => panic!("the message must be delivered: {other:?}"),
    }
}

/// Two consecutive messages in one chat are one conversation on every tier
/// channel, checked through each channel's own inbound parser.
///
/// #480 keyed history by chat and verified it on Telegram and Discord. Two
/// days later #506 set their inbound `thread_ts` to the prompting message id so
/// replies would quote it, and from then on every message was its own
/// conversation: no history past one exchange, and a `/model` stored under a
/// key no later message read. The break was in the parsers, so a hand-built
/// `ChannelMessage` cannot catch it and none is used here.
#[test]
fn every_tier_channel_keeps_one_conversation_across_consecutive_messages() {
    assert_eq!(
        telegram_key(&telegram_update(10, 555, None)),
        telegram_key(&telegram_update(12, 555, None)),
        "Telegram DM"
    );
    assert_eq!(
        telegram_key(&telegram_update(20, -100_200_300, None)),
        telegram_key(&telegram_update(21, -100_200_300, None)),
        "Telegram group"
    );
    assert_eq!(
        telegram_key(&telegram_update(30, -100_200_300, Some(7))),
        telegram_key(&telegram_update(31, -100_200_300, Some(7))),
        "Telegram forum topic"
    );

    assert_eq!(
        discord_key("MSG_1", "C_CHAN"),
        discord_key("MSG_2", "C_CHAN"),
        "Discord channel"
    );

    // The messages carry the bot mention, because in a channel the bot only
    // answers what is addressed to it; the token is stripped from the content.
    let root =
        serde_json::json!({ "user": "U1", "text": "<@U_BOT> hi", "ts": "1700000001.000100" });
    let reply = serde_json::json!({
        "user": "U1", "text": "<@U_BOT> and then", "ts": "1700000002.000100",
        "thread_ts": "1700000001.000100"
    });
    assert_eq!(slack_key(&root), slack_key(&reply), "Slack thread");

    #[cfg(feature = "whatsapp-web")]
    {
        use crate::channels::whatsapp_web::WhatsAppWebChannel;
        use wa_rs_binary::jid::Jid;
        let chat = "15550001111@s.whatsapp.net";
        let first = WhatsAppWebChannel::inbound_channel_message(
            "3EB0A1",
            "+15550001111".into(),
            chat.into(),
            "hi".into(),
            1_700_000_000,
            &Jid::pn("15550001111"),
        );
        let next = WhatsAppWebChannel::inbound_channel_message(
            "3EB0A2",
            "+15550001111".into(),
            chat.into(),
            "and then".into(),
            1_700_000_005,
            &Jid::pn("15550001111"),
        );
        assert_eq!(
            conversation_history_key(&first),
            conversation_history_key(&next),
            "WhatsApp Web chat"
        );
    }
}

/// The other half: what is a separate conversation stays separate, so keeping
/// consecutive messages together cannot degrade into one key per channel.
#[test]
fn separate_conversations_keep_separate_keys_on_every_tier_channel() {
    assert_ne!(
        telegram_key(&telegram_update(30, -100_200_300, Some(7))),
        telegram_key(&telegram_update(31, -100_200_300, Some(8))),
        "two forum topics"
    );
    assert_ne!(
        telegram_key(&telegram_update(10, 555, None)),
        telegram_key(&telegram_update(11, -100_200_300, None)),
        "a DM and a group"
    );
    // A Discord thread is a channel of its own.
    assert_ne!(
        discord_key("MSG_1", "C_CHAN"),
        discord_key("MSG_2", "C_THREAD"),
        "a Discord thread and its parent channel"
    );
    // Each top-level Slack message starts its own thread, by design.
    let first =
        serde_json::json!({ "user": "U1", "text": "<@U_BOT> hi", "ts": "1700000001.000100" });
    let second =
        serde_json::json!({ "user": "U1", "text": "<@U_BOT> hi again", "ts": "1700000003.000100" });
    assert_ne!(
        slack_key(&first),
        slack_key(&second),
        "two top-level Slack messages"
    );
}

/// F-22 as it was found: in one Telegram DM, message 383 asked for three
/// colours and 385 asked which one was second. History held them under keys
/// ending `:383` and `:385`, two conversations of two turns each, so the bot
/// could not see its own previous answer.
#[test]
fn a_telegram_dm_is_one_conversation_from_message_383_to_385() {
    let first = telegram_key(&telegram_update(383, 555, None));
    let next = telegram_key(&telegram_update(385, 555, None));
    assert_eq!(first, next);
    assert_eq!(
        first, "telegram:555",
        "the key is the chat, with no per-message suffix"
    );
}

/// A message in the Telegram DM `555`, as the real parser builds it.
fn telegram_dm(message_id: i64, text: &str) -> traits::ChannelMessage {
    let mut update = telegram_update(message_id, 555, None);
    update["message"]["text"] = serde_json::json!(text);
    let channel =
        crate::channels::telegram::TelegramChannel::new("t".into(), vec!["*".into()], false);
    channel
        .parse_update_message(&update)
        .expect("the update parses")
        .0
}

/// Records each `SendMessage` whole, so a test can read where a reply was
/// addressed as well as what it said, and counts `stop_typing`, which is what
/// removes Slack's working notice.
struct AddressRecordingChannel {
    name: &'static str,
    /// What this channel answers for `Channel::bot_username`. `None` is a bot
    /// that never learned its own name, which must refuse every `@`-addressed
    /// command on a slash channel (plan 361).
    bot_username: Option<&'static str>,
    sent: tokio::sync::Mutex<Vec<SendMessage>>,
    stop_typing_calls: AtomicUsize,
}

impl AddressRecordingChannel {
    fn named(name: &'static str) -> Self {
        Self {
            name,
            bot_username: None,
            sent: tokio::sync::Mutex::new(Vec::new()),
            stop_typing_calls: AtomicUsize::new(0),
        }
    }

    fn named_with_bot_username(name: &'static str, bot_username: &'static str) -> Self {
        Self {
            bot_username: Some(bot_username),
            ..Self::named(name)
        }
    }
}

#[async_trait::async_trait]
impl Channel for AddressRecordingChannel {
    fn name(&self) -> &str {
        self.name
    }

    async fn bot_username(&self) -> Option<String> {
        self.bot_username.map(str::to_string)
    }

    async fn send(&self, message: &SendMessage) -> anyhow::Result<()> {
        self.sent.lock().await.push(message.clone());
        Ok(())
    }

    async fn listen(
        &self,
        _tx: tokio::sync::mpsc::Sender<traits::ChannelMessage>,
        _cancel: CancellationToken,
    ) -> anyhow::Result<()> {
        Ok(())
    }

    async fn stop_typing(&self, _recipient: &str) -> anyhow::Result<()> {
        self.stop_typing_calls.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

/// F-23's smaller sibling. The provider-failure message hardcoded `/models`,
/// and Slack's prefix is empty, so on Slack it named a command that channel
/// never delivers.
///
/// Fed back through the parser rather than compared as a string, because the
/// question a reader would ask is not "does this text match a pattern" but "can
/// this channel actually run what the message tells them to run". An earlier
/// draft of this test rebuilt the sentence itself with `command_prefix`, which
/// made it pass against the unfixed code: it was testing its own arithmetic.
#[test]
fn the_provider_failure_message_names_a_command_each_channel_can_run() {
    let mut unusable = Vec::new();

    for channel in ["telegram", "discord", "whatsapp", "whatsapp_web", "slack"] {
        let prefix = commands::command_prefix(channel);
        let message = dispatch::provider_init_failure_message("openai", "boom", prefix);
        let named = format!("{prefix}models");

        if !message.contains(&format!("`{named}`")) {
            unusable.push(format!(
                "{channel}: message does not name `{named}`: {message}"
            ));
            continue;
        }
        if commands::parse_runtime_command(channel, &named, None).is_none() {
            unusable.push(format!(
                "{channel}: the message says to run `{named}`, which this channel does not accept"
            ));
        }
    }

    assert!(unusable.is_empty(), "{unusable:#?}");
}

// ── shutdown drain (plan 353) ────────────────────────────

/// A message in its own chat and thread, quoting its own id, so each notice a
/// drain sends can be traced to the message it answers.
fn drain_message(chat: &str) -> traits::ChannelMessage {
    traits::ChannelMessage {
        id: format!("msg-{chat}"),
        sender: "rantaiclaw_user".into(),
        reply_target: chat.into(),
        content: "write something long".into(),
        channel: "test-channel".into(),
        timestamp: 1,
        thread_ts: Some(format!("thread-{chat}")),
        reply_anchor: Some(format!("anchor-{chat}")),
        sender_aliases: Vec::new(),
        is_direct: false,
    }
}

/// Plan 353 (D3): a turn still running when the drain deadline passes is not
/// cut off in silence. Its conversation gets exactly one notice to send the
/// message again, in the same thread and quoting the same message, and the
/// typing indicator is stopped on the way out. The loop returns inside the
/// daemon's 16-second drain, with a sender still open as the gateway holds one.
#[tokio::test(start_paused = true)]
async fn a_turn_still_running_at_the_drain_deadline_gets_one_restart_notice() {
    let _env = crate::test_env::ENV_LOCK.lock().await;
    let home = TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());

    let channel_impl = Arc::new(AddressRecordingChannel::named("test-channel"));
    let channel: Arc<dyn Channel> = channel_impl.clone();
    let ctx = dispatch_ctx(
        vec![channel],
        Arc::new(SlowProvider {
            delay: Duration::from_mins(10),
        }),
        routing::RuntimeConfigSlot::default(),
    );
    let (tx, rx) = tokio::sync::mpsc::channel(8);
    let shutdown = CancellationToken::new();
    let dispatch = tokio::spawn(run_message_dispatch_loop(rx, ctx, 4, shutdown.clone()));

    tx.send(drain_message("chat-1")).await.expect("queued");
    // Let the turn start and park in the provider.
    tokio::time::sleep(Duration::from_secs(1)).await;
    shutdown.cancel();
    tokio::time::timeout(Duration::from_secs(16), dispatch)
        .await
        .expect("the dispatch loop must return inside the 16-second drain")
        .expect("the dispatch loop must not panic");

    let sent = channel_impl.sent.lock().await;
    assert_eq!(sent.len(), 1, "exactly one message: {sent:?}");
    assert_eq!(sent[0].content, RESTART_NOTICE);
    assert!(!sent[0].may_attach, "the restart notice is runtime text");
    assert_eq!(sent[0].recipient, "chat-1");
    assert_eq!(sent[0].thread_ts.as_deref(), Some("thread-chat-1"));
    assert_eq!(sent[0].reply_anchor.as_deref(), Some("anchor-chat-1"));
    assert_eq!(channel_impl.stop_typing_calls.load(Ordering::SeqCst), 1);
    drop(tx);
}

/// Plan 359 (F-31): the user turn is written before the model is called, so a
/// turn the drain stops leaves an unanswered request in history. On 2026-09-12
/// the owner sent an unrelated "halo" afterwards and received the 1500-word
/// story from the stopped turn. History must end with the request and a note
/// saying it was never answered.
#[tokio::test(start_paused = true)]
async fn a_turn_stopped_by_the_drain_is_recorded_as_interrupted() {
    let _env = crate::test_env::ENV_LOCK.lock().await;
    let home = TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());

    let channel_impl = Arc::new(AddressRecordingChannel::named("test-channel"));
    let channel: Arc<dyn Channel> = channel_impl.clone();
    let ctx = dispatch_ctx(
        vec![channel],
        Arc::new(SlowProvider {
            delay: Duration::from_mins(10),
        }),
        routing::RuntimeConfigSlot::default(),
    );
    // Kept so history can be read after the loop takes the context.
    let history_ctx = Arc::clone(&ctx);
    let (tx, rx) = tokio::sync::mpsc::channel(8);
    let shutdown = CancellationToken::new();
    let dispatch = tokio::spawn(run_message_dispatch_loop(rx, ctx, 4, shutdown.clone()));

    tx.send(drain_message("chat-1")).await.expect("queued");
    // Let the turn start and park in the provider.
    tokio::time::sleep(Duration::from_secs(1)).await;
    shutdown.cancel();
    tokio::time::timeout(Duration::from_secs(16), dispatch)
        .await
        .expect("the dispatch loop must return inside the 16-second drain")
        .expect("the dispatch loop must not panic");

    {
        let sent = channel_impl.sent.lock().await;
        assert_eq!(sent.len(), 1, "the conversation is told once: {sent:?}");
        assert_eq!(sent[0].content, RESTART_NOTICE);
    }

    let key = dispatch::conversation_history_key(&drain_message("chat-1"));
    let histories = history_ctx
        .conversation_histories
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let turns = histories
        .get(&key)
        .expect("the stopped request is in history");

    assert_eq!(turns.len(), 2, "{turns:?}");
    assert_eq!(turns[0].role, "user");
    assert_eq!(turns[0].content, "write something long");
    assert_eq!(turns[1].role, "assistant");
    assert_eq!(
        turns[1].content, INTERRUPTED_TURN_MARKER,
        "the request must not be left dangling: {turns:?}"
    );
    drop(tx);
}

/// Effort rule 2: a test of a helper never tests that anything calls it. The
/// unit test proves the sanitizer removes the marker; this proves the reply path
/// runs the sanitizer, which is the half that would have let a parroted marker
/// through.
#[tokio::test]
async fn the_interruption_marker_never_reaches_the_chat() {
    let _env = crate::test_env::ENV_LOCK.lock().await;
    let home = TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());

    let channel_impl = Arc::new(AddressRecordingChannel::named("test-channel"));
    let channel: Arc<dyn Channel> = channel_impl.clone();
    let ctx = dispatch_ctx(
        vec![channel],
        Arc::new(FixedReplyProvider {
            reply: format!("Here you go. {INTERRUPTED_TURN_MARKER}"),
        }),
        routing::RuntimeConfigSlot::default(),
    );

    process_channel_message(
        Arc::clone(&ctx),
        drain_message("chat-1"),
        CancellationToken::new(),
    )
    .await;

    let sent = channel_impl.sent.lock().await;
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(
        !sent[0].content.contains(INTERRUPTED_TURN_MARKER),
        "the marker must never reach a reader: {sent:?}"
    );
    assert!(
        sent[0].content.contains("Here you go."),
        "the rest of the reply must survive: {sent:?}"
    );
}

/// The premise the guard rests on: a turn the drain reaches before its first
/// poll records nothing, so there is no request for a note to close. Without
/// this, `record_interruption` would write an assistant turn into a conversation
/// that never had a user turn written for it.
#[tokio::test]
async fn a_turn_the_drain_reached_before_it_began_records_nothing() {
    let _env = crate::test_env::ENV_LOCK.lock().await;
    let home = TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());

    let channel_impl = Arc::new(AddressRecordingChannel::named("test-channel"));
    let channel: Arc<dyn Channel> = channel_impl.clone();
    let ctx = dispatch_ctx(
        vec![channel],
        Arc::new(SlowProvider {
            delay: Duration::from_mins(10),
        }),
        routing::RuntimeConfigSlot::default(),
    );

    let token = CancellationToken::new();
    token.cancel();
    let end = process_channel_message(Arc::clone(&ctx), drain_message("chat-1"), token).await;

    assert_eq!(end, TurnEnd::NotStarted);
    let key = dispatch::conversation_history_key(&drain_message("chat-1"));
    let histories = ctx
        .conversation_histories
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    assert!(
        histories.get(&key).is_none_or(Vec::is_empty),
        "nothing may be recorded for a turn that never began: {histories:?}"
    );
}

/// Plan 353 (D3): a message that has not started when the token fires is never
/// dropped in silence. One waiting for a free worker and one still in the queue
/// each get the notice, and the running turn gets its own at the deadline.
#[tokio::test(start_paused = true)]
async fn messages_not_started_when_the_token_fires_get_the_restart_notice() {
    let _env = crate::test_env::ENV_LOCK.lock().await;
    let home = TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());

    let channel_impl = Arc::new(AddressRecordingChannel::named("test-channel"));
    let channel: Arc<dyn Channel> = channel_impl.clone();
    let ctx = dispatch_ctx(
        vec![channel],
        Arc::new(SlowProvider {
            delay: Duration::from_mins(10),
        }),
        routing::RuntimeConfigSlot::default(),
    );
    let (tx, rx) = tokio::sync::mpsc::channel(8);
    let shutdown = CancellationToken::new();
    // One worker: chat-1 runs, chat-2 waits for the worker, chat-3 stays queued.
    let dispatch = tokio::spawn(run_message_dispatch_loop(rx, ctx, 1, shutdown.clone()));

    let chats = ["chat-1", "chat-2", "chat-3"];
    for chat in chats {
        tx.send(drain_message(chat)).await.expect("queued");
    }
    tokio::time::sleep(Duration::from_secs(1)).await;
    shutdown.cancel();
    tokio::time::timeout(Duration::from_secs(16), dispatch)
        .await
        .expect("the dispatch loop must return inside the 16-second drain")
        .expect("the dispatch loop must not panic");

    let sent = channel_impl.sent.lock().await;
    let mut mismatches = Vec::new();
    for chat in chats {
        let answers: Vec<&SendMessage> = sent.iter().filter(|m| m.recipient == chat).collect();
        let thread = format!("thread-{chat}");
        let told_to_resend = answers.len() == 1
            && answers[0].content == RESTART_NOTICE
            && answers[0].thread_ts.as_deref() == Some(thread.as_str());
        if !told_to_resend {
            mismatches.push(format!("{chat}: {answers:?}"));
        }
    }
    assert!(
        mismatches.is_empty(),
        "every conversation must get one notice to resend:\n{}",
        mismatches.join("\n")
    );
    drop(tx);
}

/// Records, in order, each message sent and the runtime's `close`, so a test
/// can see which came first.
struct OrderRecordingChannel {
    events: Arc<std::sync::Mutex<Vec<&'static str>>>,
}

#[async_trait::async_trait]
impl Channel for OrderRecordingChannel {
    fn name(&self) -> &str {
        "test-channel"
    }

    async fn send(&self, _message: &SendMessage) -> anyhow::Result<()> {
        self.events
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push("send");
        Ok(())
    }

    async fn listen(
        &self,
        _tx: tokio::sync::mpsc::Sender<traits::ChannelMessage>,
        cancel: CancellationToken,
    ) -> anyhow::Result<()> {
        cancel.cancelled().await;
        Ok(())
    }

    async fn close(&self) {
        self.events
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push("close");
    }
}

/// Plan 353: the runtime closes its channels only after the dispatch loop has
/// returned, so a channel that sends through its listener's connection
/// (WhatsApp Web) can still deliver the notice for a turn the drain stopped.
#[tokio::test(start_paused = true)]
async fn the_runtime_closes_channels_only_after_dispatch_has_finished() {
    let _env = crate::test_env::ENV_LOCK.lock().await;
    let home = TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());

    let events = Arc::new(std::sync::Mutex::new(Vec::new()));
    let channel: Arc<dyn Channel> = Arc::new(OrderRecordingChannel {
        events: Arc::clone(&events),
    });
    let ctx = dispatch_ctx(
        vec![Arc::clone(&channel)],
        Arc::new(SlowProvider {
            delay: Duration::from_mins(10),
        }),
        routing::RuntimeConfigSlot::default(),
    );
    let (tx, rx) = tokio::sync::mpsc::channel(8);
    tx.send(drain_message("chat-1")).await.expect("queued");
    let runtime = ChannelRuntime {
        ctx,
        channels: vec![channel],
        tx,
        rx,
        max_in_flight_messages: 4,
        initial_backoff_secs: 1,
        max_backoff_secs: 1,
    };
    let shutdown = CancellationToken::new();
    let running = tokio::spawn(run_channel_runtime(runtime, shutdown.clone(), None));

    tokio::time::sleep(Duration::from_secs(1)).await;
    shutdown.cancel();
    tokio::time::timeout(Duration::from_secs(16), running)
        .await
        .expect("the runtime must stop inside the 16-second drain")
        .expect("the runtime must not panic")
        .expect("the runtime must stop cleanly");

    let events = events.lock().unwrap_or_else(|e| e.into_inner()).clone();
    assert_eq!(
        events,
        ["send", "close"],
        "the restart notice must go out before the channel is closed"
    );
}

/// Counts `flush` calls only: the runtime-teardown test below asserts on the
/// flush, and nothing else about the observer matters to it.
struct FlushCountingObserver {
    flush_count: Arc<AtomicUsize>,
}

impl crate::observability::Observer for FlushCountingObserver {
    fn record_event(&self, _event: &crate::observability::ObserverEvent) {}
    fn record_metric(&self, _metric: &crate::observability::traits::ObserverMetric) {}
    fn flush(&self) {
        self.flush_count.fetch_add(1, Ordering::SeqCst);
    }
    fn name(&self) -> &str {
        "flush-counting"
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// A graceful stop of the channel runtime — the token cancelled, dispatch
/// returned, listeners joined — must flush the context's observer. The
/// standalone `channels` server and the TUI-hosted runtime own no observer
/// above [`run_channel_runtime`], so this flush is the only one they get.
#[tokio::test(start_paused = true)]
async fn run_channel_runtime_flushes_the_observer_after_the_listeners_stop() {
    let _env = crate::test_env::ENV_LOCK.lock().await;
    let home = TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());

    let flush_count = Arc::new(AtomicUsize::new(0));
    let ctx = dispatch_ctx_with_observer(
        vec![],
        Arc::new(SlowProvider {
            delay: Duration::from_mins(10),
        }),
        routing::RuntimeConfigSlot::default(),
        Arc::new(FlushCountingObserver {
            flush_count: Arc::clone(&flush_count),
        }),
    );
    let (tx, rx) = tokio::sync::mpsc::channel(8);
    let runtime = ChannelRuntime {
        ctx,
        channels: vec![],
        tx,
        rx,
        max_in_flight_messages: 4,
        initial_backoff_secs: 1,
        max_backoff_secs: 1,
    };
    let shutdown = CancellationToken::new();
    let running = tokio::spawn(run_channel_runtime(runtime, shutdown.clone(), None));

    tokio::time::sleep(Duration::from_secs(1)).await;
    shutdown.cancel();
    tokio::time::timeout(Duration::from_secs(16), running)
        .await
        .expect("the runtime must stop inside the 16-second drain")
        .expect("the runtime must not panic")
        .expect("the runtime must stop cleanly");

    assert!(
        flush_count.load(Ordering::SeqCst) >= 1,
        "a graceful channel runtime shutdown must flush its observer"
    );
}

/// Provider that holds every call on a `Notify` gate. Lets a test pin a worker
/// inside `chat_with_history` for as long as the busy check needs.
struct GateHeldProvider {
    gate: tokio::sync::Notify,
    call_count: AtomicUsize,
}
impl GateHeldProvider {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            gate: tokio::sync::Notify::new(),
            call_count: AtomicUsize::new(0),
        })
    }
    fn release_one(&self) {
        self.gate.notify_one();
    }
}
#[async_trait::async_trait]
impl Provider for GateHeldProvider {
    async fn chat_with_system(
        &self,
        _system_prompt: Option<&str>,
        _message: &str,
        _model: &str,
        _temperature: f64,
    ) -> anyhow::Result<String> {
        Ok("fallback".to_string())
    }
    async fn chat_with_history(
        &self,
        _messages: &[ChatMessage],
        _model: &str,
        _temperature: f64,
    ) -> anyhow::Result<String> {
        self.call_count.fetch_add(1, Ordering::SeqCst);
        self.gate.notified().await;
        Ok("held".to_string())
    }
}

/// The daemon path. `start_channels_with_cancellation` reaches the dispatch
/// worker and the bus-request handler through `run_channel_runtime`, which
/// spawns `run_message_dispatch_loop` and `run_channel_bus_requests` with the
/// SAME `Arc<ChannelRuntimeContext>`. The webhook dispatch path
/// (`spawn_webhook_dispatch`) spawns `run_message_dispatch_loop` directly —
/// it has no listeners to supervise — but it shares
/// `build_bus_request_wiring` for the request side, so the bus-request
/// handler still reads from the same `Arc` the worker writes to. That shared
/// `Arc` is what makes the worker's in-flight counter the same map the
/// bus-request handler reads — and is what the previous busy test could not
/// prove (it built the wiring by hand around `run_message_dispatch_loop`).
///
/// Drive the production function with a held turn: the bus-request handler
/// must see `Busy` while the worker is in flight, and `Done` once the worker
/// has released the counter. If someone rebuilds `run_channel_runtime`
/// without the counter — or hands the dispatch loop and the request handler
/// different `Arc`s — the request handler sees `Done` immediately and the
/// `Busy` assertion fails.
#[tokio::test]
async fn run_channel_runtime_wires_dispatch_and_bus_request_to_one_in_flight_counter() {
    let _env = crate::test_env::ENV_LOCK.lock().await;
    let home = TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());

    let provider = GateHeldProvider::new();
    let ctx = dispatch_ctx(
        vec![],
        provider.clone(),
        routing::RuntimeConfigSlot::default(),
    );

    let (tx, rx) = tokio::sync::mpsc::channel(8);
    let runtime = ChannelRuntime {
        ctx: Arc::clone(&ctx),
        channels: vec![],
        tx: tx.clone(),
        rx,
        max_in_flight_messages: 1,
        initial_backoff_secs: 1,
        max_backoff_secs: 1,
    };
    let bus = Arc::new(ChannelBus::default());
    let shutdown = CancellationToken::new();
    let runtime_handle = tokio::spawn({
        let bus = Arc::clone(&bus);
        async move { run_channel_runtime(runtime, shutdown, Some(bus)).await }
    });

    // Build a message that resolves to a stable `conversation_history_key`.
    let msg = drain_message("chat-wire");
    let key = conversation_history_key(&msg);
    tx.send(msg).await.expect("send");

    // Worker has incremented the counter. The bus-request handler reads the
    // same map, so the same request that increments the counter would see
    // `Busy` here.
    for _ in 0..200 {
        if provider.call_count.load(Ordering::SeqCst) >= 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        provider.call_count.load(Ordering::SeqCst) >= 1,
        "worker must have entered the held call"
    );
    for _ in 0..200 {
        let n = ctx
            .in_flight_counter
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
            .copied()
            .unwrap_or(0);
        if n >= 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let n = ctx
        .in_flight_counter
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
        .copied()
        .unwrap_or(0);
    assert_eq!(
        n, 1,
        "the dispatch loop registered the counter for this conversation key"
    );

    // The bus-request handler is the daemon's own worker: a DROP request for
    // the same key sees `Busy` because the counter is non-zero on the SAME
    // `Arc` the dispatch loop is writing to.
    let busy = bus
        .try_request_drop(key.clone())
        .await
        .expect("request reaches the runtime");
    assert!(
        matches!(busy, crate::channels::ChannelBusReply::Busy),
        "DROP must be Busy while the dispatch worker holds the counter"
    );

    // Release the worker, the counter drops, the next DROP returns `Done`.
    provider.release_one();
    for _ in 0..200 {
        let n = ctx
            .in_flight_counter
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
            .copied()
            .unwrap_or(0);
        if n == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let done = bus
        .try_request_drop(key.clone())
        .await
        .expect("request reaches the runtime");
    assert!(
        matches!(done, crate::channels::ChannelBusReply::Done),
        "DROP must be Done after the worker finishes"
    );

    // Tear down: drop the bus's senders and our clone, the dispatch loop and
    // the bus-request handler both exit.
    drop(tx);
    bus.clear().await;
    bus.clear_request_sender().await;
    tokio::time::timeout(Duration::from_secs(10), runtime_handle)
        .await
        .expect("run_channel_runtime did not finish in time")
        .expect("run_channel_runtime panicked")
        .expect("run_channel_runtime errored");
}

/// The webhook dispatch path. `spawn_webhook_dispatch` is the path `rantaiclaw
/// gateway` standalone takes; before this fix it published only the message
/// sender, so the bus's `request_tx` stayed `None` and every `DELETE` against
/// a channel conversation took the `Closed` fallback. This test drives the
/// production wiring helper `install_webhook_dispatch_wiring` (the body of
/// `spawn_webhook_dispatch` after `build_channel_runtime`) with a hand-built
/// `ChannelRuntime`, so the request-with-answer side is installed exactly the
/// way the production call site installs it: publishing `request_tx` into the
/// bus, the handler reading from the same `Arc`, and `clear_request_sender`
/// resetting the slot when the runtime stops. The counter is empty so the
/// request handler answers `Done` (no worker registered), which is what the
/// Closed fallback would otherwise mask.
///
/// Mutation: skip the `publish_request_sender` call inside the wiring helper
/// and the live `try_request_drop` assertion fails with `Closed`, because no
/// sender means no handler reachable through it.
#[tokio::test]
async fn webhook_dispatch_wiring_publishes_request_sender_for_gateway_to_use() {
    let _env = crate::test_env::ENV_LOCK.lock().await;
    let home = TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());

    let provider = Arc::new(CallCountingProvider {
        calls: AtomicUsize::new(0),
    });
    let ctx = dispatch_ctx(
        vec![],
        provider.clone(),
        routing::RuntimeConfigSlot::default(),
    );

    let (tx, rx) = tokio::sync::mpsc::channel(8);
    let runtime = ChannelRuntime {
        ctx: Arc::clone(&ctx),
        channels: vec![],
        tx: tx.clone(),
        rx,
        max_in_flight_messages: 1,
        initial_backoff_secs: 1,
        max_backoff_secs: 1,
    };
    let bus = Arc::new(ChannelBus::default());
    let shutdown = CancellationToken::new();
    // Drives the production wiring helper, exactly the way `spawn_webhook_dispatch`
    // does once `build_channel_runtime` returns `Some`. A dropped
    // `publish_request_sender` line inside that helper would leave `request_tx`
    // uninstalled, so the live `try_request_drop` below would return `Closed`.
    let dispatch_handle =
        install_webhook_dispatch_wiring(runtime, shutdown.clone(), Arc::clone(&bus)).await;

    // The request side is published: a DROP request against this bus reaches
    // the handler rather than returning `Closed`. Without the publish the bus
    // would refuse with `Closed` even though the handler task is alive.
    let reply = bus
        .try_request_drop("webhook:test:chat".to_string())
        .await
        .expect("request reaches the wiring helper, not the Closed fallback");
    assert!(
        matches!(reply, ChannelBusReply::Done),
        "DROP must be Done while the dispatch is live"
    );

    // No worker ever registered for this key, so the counter is empty. The
    // guard is scoped to this block so it is dropped before the awaits below.
    {
        let counts = ctx
            .in_flight_counter
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        assert!(
            counts.is_empty(),
            "no worker registered: counter stays empty"
        );
    }

    // Tear down: cancel the token so the dispatch loop returns. The wiring
    // helper then clears the bus's message and request senders before it joins
    // the request handler. After that, a late request must be refused with
    // `Closed` rather than blocking on a sender that has gone.
    shutdown.cancel();
    drop(tx);
    let join_result = tokio::time::timeout(Duration::from_secs(10), dispatch_handle)
        .await
        .expect("webhook dispatch did not exit after shutdown");
    join_result.expect("webhook dispatch panicked");

    let after = bus
        .try_request_drop("webhook:test:chat".to_string())
        .await
        .err()
        .expect("post-teardown request must be refused");
    assert!(
        matches!(after, BusRequestRejection::Closed),
        "post-teardown request must take the Closed arm, not a stale reply"
    );
}

/// `spawn_webhook_dispatch` is the path the standalone gateway takes for its
/// webhooks. It used to call `build_channel_runtime(config, None)`, so the
/// dispatch loop recorded tool-call events through a private observer that
/// nobody ever flushed. The gateway now owns one observer, hands it to this
/// function, and flushes it on shutdown; this asserts the exact `Arc` handed
/// in is the one the dispatch loop records through.
///
/// Mutation: pass `None` to `build_channel_runtime` inside
/// `spawn_webhook_dispatch` (its pre-fix form) and the injected observer's
/// event count stays zero — this test fails.
#[tokio::test]
async fn webhook_dispatch_records_through_the_injected_observer() {
    let _env = crate::test_env::ENV_LOCK.lock().await;
    let home = TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());

    struct EventCountingObserver {
        event_count: Arc<AtomicUsize>,
    }
    impl crate::observability::Observer for EventCountingObserver {
        fn record_event(&self, _event: &crate::observability::ObserverEvent) {
            self.event_count.fetch_add(1, Ordering::SeqCst);
        }
        fn record_metric(&self, _metric: &crate::observability::traits::ObserverMetric) {}
        fn flush(&self) {}
        fn name(&self) -> &str {
            "event-counting"
        }
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
    }

    let mut config = crate::config::Config::default();
    config.workspace_dir = home.path().to_path_buf();
    config.default_model = Some("test-model".into());
    config.channels_config.telegram = Some(crate::config::schema::TelegramConfig {
        bot_token: "123:TEST".into(),
        allowed_users: vec!["*".into()],
        stream_mode: crate::config::schema::StreamMode::Off,
        draft_update_interval_ms: 1000,
        interrupt_on_new_message: false,
        mention_only: false,
    });

    let event_count = Arc::new(AtomicUsize::new(0));
    let observer: Arc<dyn crate::observability::Observer> = Arc::new(EventCountingObserver {
        event_count: Arc::clone(&event_count),
    });

    let bus = Arc::new(ChannelBus::default());
    let shutdown = CancellationToken::new();
    let handle =
        spawn_webhook_dispatch(&config, Some(observer), shutdown.clone(), Arc::clone(&bus))
            .await
            .expect("build_channel_runtime must succeed")
            .expect("a configured channel yields a webhook dispatch loop");

    bus.try_send(traits::ChannelMessage {
        id: "msg-webhook-observer".into(),
        sender: "rantaiclaw_user".into(),
        reply_target: "chat-webhook-observer".into(),
        content: "hello".into(),
        channel: "telegram".into(),
        timestamp: 1,
        thread_ts: None,
        reply_anchor: None,
        sender_aliases: Vec::new(),
        is_direct: true,
    })
    .await
    .expect("the dispatch loop must be reachable through the bus");

    for _ in 0..200 {
        if event_count.load(Ordering::SeqCst) >= 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        event_count.load(Ordering::SeqCst) >= 1,
        "webhook dispatch must record through the observer the gateway injected and flushes"
    );

    shutdown.cancel();
    let _ = tokio::time::timeout(Duration::from_secs(10), handle).await;
}

/// A worker that panics inside `process_channel_message` used to leak its
/// in-flight refcount: the explicit decrement at the end of the closure was
/// the last statement, so unwind skipped it and the key stayed pinned to
/// `Busy` for the rest of the daemon's life. The `InFlightCountGuard` carries
/// the decrement on `Drop`, so it runs on unwind too. This test drives a
/// dispatch loop with a provider that panics, then asks the bus-request handler
/// to drop the same key — the request handler must see an empty counter and
/// answer `Done`, not `Busy`. Mutation: skip the guard's `Drop` impl and the
/// request handler stays on `Busy` forever (the assertion fails on the first
/// `try_request_drop`).
#[tokio::test]
async fn panic_in_worker_still_decrements_in_flight_counter() {
    let _env = crate::test_env::ENV_LOCK.lock().await;
    let home = TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());

    struct PanicProvider;
    #[async_trait::async_trait]
    impl Provider for PanicProvider {
        async fn chat_with_system(
            &self,
            _system_prompt: Option<&str>,
            _message: &str,
            _model: &str,
            _temperature: f64,
        ) -> anyhow::Result<String> {
            panic!("deliberate panic from the test provider")
        }
        async fn chat_with_history(
            &self,
            _messages: &[ChatMessage],
            _model: &str,
            _temperature: f64,
        ) -> anyhow::Result<String> {
            panic!("deliberate panic from the test provider")
        }
    }

    let provider = Arc::new(PanicProvider);
    let ctx = dispatch_ctx(
        vec![],
        provider.clone(),
        routing::RuntimeConfigSlot::default(),
    );

    let (tx, rx) = tokio::sync::mpsc::channel(8);
    let runtime = ChannelRuntime {
        ctx: Arc::clone(&ctx),
        channels: vec![],
        tx: tx.clone(),
        rx,
        max_in_flight_messages: 1,
        initial_backoff_secs: 1,
        max_backoff_secs: 1,
    };
    let bus = Arc::new(ChannelBus::default());
    let shutdown = CancellationToken::new();
    let runtime_handle = tokio::spawn({
        let bus = Arc::clone(&bus);
        async move { run_channel_runtime(runtime, shutdown, Some(bus)).await }
    });

    let msg = drain_message("chat-panic");
    let key = conversation_history_key(&msg);
    tx.send(msg).await.expect("send");

    // Wait for the worker to register the counter. The provider panics
    // immediately, so the increment is observable as soon as the worker enters
    // `process_channel_message`.
    for _ in 0..200 {
        let n = ctx
            .in_flight_counter
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
            .copied()
            .unwrap_or(0);
        if n >= 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    // Give the dispatch loop time to finish the worker and unwind the panic.
    // The supervisor's join handler absorbs the panic; the counter must come
    // back to zero even though the body never reached its last statement.
    for _ in 0..200 {
        let n = ctx
            .in_flight_counter
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
            .copied()
            .unwrap_or(0);
        if n == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let n = ctx
        .in_flight_counter
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
        .copied()
        .unwrap_or(0);
    assert_eq!(
        n, 0,
        "the in-flight refcount must drop to zero even on a worker panic"
    );

    // The bus-request handler reads the same map and answers `Done`.
    let reply = bus
        .try_request_drop(key.clone())
        .await
        .expect("request reaches the wiring helper, not the Closed fallback");
    assert!(
        matches!(reply, ChannelBusReply::Done),
        "DROP must be Done after the panic-path decrement"
    );

    // Tear down.
    drop(tx);
    bus.clear().await;
    bus.clear_request_sender().await;
    let _ = tokio::time::timeout(Duration::from_secs(10), runtime_handle).await;
}

/// A slow provider that counts the turns that reached it.
struct CallCountingProvider {
    calls: AtomicUsize,
}

#[async_trait::async_trait]
impl Provider for CallCountingProvider {
    async fn chat_with_system(
        &self,
        _system_prompt: Option<&str>,
        message: &str,
        _model: &str,
        _temperature: f64,
    ) -> anyhow::Result<String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        tokio::time::sleep(Duration::from_mins(10)).await;
        Ok(format!("echo: {message}"))
    }
}

/// Plan 353: once the shutdown token has fired, the loop starts nothing new.
/// Both of its waits used to pick at random between the fired token and a
/// ready message or free worker, so a queued message could still start a turn
/// after shutdown began. The choice is random, so the case runs many rounds.
#[tokio::test(start_paused = true)]
async fn a_message_queued_when_the_token_fires_never_starts_a_turn() {
    let _env = crate::test_env::ENV_LOCK.lock().await;
    let home = TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());

    for round in 0..64 {
        let channel_impl = Arc::new(AddressRecordingChannel::named("test-channel"));
        let channel: Arc<dyn Channel> = channel_impl.clone();
        let provider = Arc::new(CallCountingProvider {
            calls: AtomicUsize::new(0),
        });
        let ctx = dispatch_ctx(
            vec![channel],
            provider.clone(),
            routing::RuntimeConfigSlot::default(),
        );
        let (tx, rx) = tokio::sync::mpsc::channel(8);
        tx.send(drain_message("chat-1")).await.expect("queued");
        let shutdown = CancellationToken::new();
        shutdown.cancel();

        tokio::time::timeout(
            Duration::from_secs(16),
            run_message_dispatch_loop(rx, ctx, 4, shutdown),
        )
        .await
        .expect("the dispatch loop must return inside the 16-second drain");

        assert_eq!(
            provider.calls.load(Ordering::SeqCst),
            0,
            "round {round}: a turn started after the token"
        );
        let sent = channel_impl.sent.lock().await;
        assert_eq!(sent.len(), 1, "round {round}: {sent:?}");
        assert_eq!(sent[0].content, RESTART_NOTICE, "round {round}");
        drop(tx);
    }
}

/// Plan 353 (D3): each conversation gets one notice, however many of its
/// messages the drain stopped. A running turn, a message waiting for a worker
/// and a queued message in the same chat get a single line between them.
#[tokio::test(start_paused = true)]
async fn a_conversation_gets_one_restart_notice_however_many_messages_it_had() {
    let _env = crate::test_env::ENV_LOCK.lock().await;
    let home = TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());

    let channel_impl = Arc::new(AddressRecordingChannel::named("test-channel"));
    let channel: Arc<dyn Channel> = channel_impl.clone();
    let ctx = dispatch_ctx(
        vec![channel],
        Arc::new(SlowProvider {
            delay: Duration::from_mins(10),
        }),
        routing::RuntimeConfigSlot::default(),
    );
    let (tx, rx) = tokio::sync::mpsc::channel(8);
    let shutdown = CancellationToken::new();
    // One worker: chat-1's first message runs, its second waits for the worker,
    // and its third and chat-2's message stay queued.
    let dispatch = tokio::spawn(run_message_dispatch_loop(rx, ctx, 1, shutdown.clone()));
    for chat in ["chat-1", "chat-1", "chat-1", "chat-2"] {
        tx.send(drain_message(chat)).await.expect("queued");
    }
    tokio::time::sleep(Duration::from_secs(1)).await;
    shutdown.cancel();
    tokio::time::timeout(Duration::from_secs(16), dispatch)
        .await
        .expect("the dispatch loop must return inside the 16-second drain")
        .expect("the dispatch loop must not panic");

    let sent = channel_impl.sent.lock().await;
    let notices = |chat: &str| {
        sent.iter()
            .filter(|m| m.recipient == chat && m.content == RESTART_NOTICE)
            .count()
    };
    assert_eq!(
        (notices("chat-1"), notices("chat-2")),
        (1, 1),
        "one notice per conversation: {sent:?}"
    );
    assert_eq!(sent.len(), 2, "nothing but the two notices: {sent:?}");
    drop(tx);
}

// ── a failed attachment is visible (plan 355) ───────────

/// A channel that records every attempt and refuses the ones carrying an
/// attachment marker. That is how all four tier channels fail: the text goes
/// first, the upload after, and the upload is what breaks.
#[derive(Default)]
struct AttachmentFailingChannel {
    attempts: tokio::sync::Mutex<Vec<SendMessage>>,
}

#[async_trait::async_trait]
impl Channel for AttachmentFailingChannel {
    fn name(&self) -> &str {
        "test-channel"
    }

    async fn send(&self, message: &SendMessage) -> anyhow::Result<()> {
        self.attempts.lock().await.push(message.clone());
        let (_text, attachments) = crate::channels::media::split_outbound(message);
        if attachments.is_empty() {
            Ok(())
        } else {
            anyhow::bail!("attachment path not found: {}", attachments[0].target);
        }
    }

    async fn listen(
        &self,
        _tx: tokio::sync::mpsc::Sender<traits::ChannelMessage>,
        _cancel: CancellationToken,
    ) -> anyhow::Result<()> {
        Ok(())
    }
}

/// A provider that answers with one fixed reply, so a test can pin exactly what
/// the channel was asked to deliver.
struct FixedReplyProvider {
    reply: String,
}

#[async_trait::async_trait]
impl Provider for FixedReplyProvider {
    async fn chat_with_system(
        &self,
        _system_prompt: Option<&str>,
        _message: &str,
        _model: &str,
        _temperature: f64,
    ) -> anyhow::Result<String> {
        Ok(self.reply.clone())
    }
}

/// Plan 355 (F-16): the text landed, the attachment did not, and the chat was
/// told nothing — observed four times on 2026-09-12. The conversation now gets
/// one line naming the file, in its own thread, and history keeps what the
/// person actually read rather than claiming the whole reply was lost.
#[tokio::test]
async fn a_failed_attachment_tells_the_conversation_and_history_keeps_what_was_read() {
    let _env = crate::test_env::ENV_LOCK.lock().await;
    let home = TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());

    let channel_impl = Arc::new(AttachmentFailingChannel::default());
    let channel: Arc<dyn Channel> = channel_impl.clone();
    let mut ctx = dispatch_ctx(
        vec![channel],
        Arc::new(FixedReplyProvider {
            reply: "Ini dia: [DOCUMENT:/tmp/catatan.txt]".to_string(),
        }),
        routing::RuntimeConfigSlot::default(),
    );
    // Attachments are an owner's. A guest's reply is filtered before it is sent.
    Arc::get_mut(&mut ctx)
        .expect("the context is not shared yet")
        .approval_owners = Arc::new(vec!["rantaiclaw_user".to_string()]);

    process_channel_message(
        Arc::clone(&ctx),
        drain_message("chat-1"),
        CancellationToken::new(),
    )
    .await;

    let attempts = channel_impl.attempts.lock().await;
    assert_eq!(
        attempts.len(),
        2,
        "the reply, then one notice: {attempts:?}"
    );
    assert!(
        attempts[0].content.contains("[DOCUMENT:"),
        "the first attempt is the reply itself: {attempts:?}"
    );
    assert!(
        attempts[0].may_attach,
        "the reply may attach, which is why the channel tried to upload: {attempts:?}"
    );
    let notice = &attempts[1];
    assert!(
        !notice.may_attach,
        "the delivery notice is runtime text and names a file the model chose: {notice:?}"
    );
    assert!(
        notice.content.contains("catatan.txt"),
        "the notice must name the file: {notice:?}"
    );
    assert!(
        !notice.content.contains("[DOCUMENT:"),
        "the notice must not carry a marker of its own: {notice:?}"
    );
    assert_eq!(notice.thread_ts.as_deref(), Some("thread-chat-1"));
    assert_eq!(notice.reply_anchor.as_deref(), Some("anchor-chat-1"));
    drop(attempts);

    let key = conversation_history_key(&drain_message("chat-1"));
    let histories = ctx
        .conversation_histories
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let turns = histories.get(&key).expect("history for the conversation");
    let last = turns.last().expect("an assistant turn");
    assert_eq!(last.role, "assistant");
    assert!(
        last.content.contains("Ini dia:") && last.content.contains(UNDELIVERED_ATTACHMENT_NOTE),
        "history keeps the text read plus the note: {last:?}"
    );
    assert!(
        !last.content.contains(UNDELIVERED_TURN_MARKER),
        "the blanket marker claims too much: {last:?}"
    );
}

/// The capability branch in `process_channel_message` (dispatch.rs) used to
/// ship the user-facing sentence and `return TurnEnd::Finished` without
/// pairing the user turn appended at the start of the turn, so after a
/// vision refusal the conversation ended with an unpaired user turn. The next
/// message landed as a second consecutive user turn and the assistant turn
/// the model would have produced ahead of it was the failed one.
///
/// `FixedReplyProvider` keeps the default capabilities (`vision: false`), so
/// the loop's vision gate at `agent/loop_.rs:1850` raises
/// `ProviderCapabilityError { capability: "vision", .. }` before the LLM is
/// ever called; that error is what dispatch's capability branch catches.
#[tokio::test]
async fn a_vision_refusal_pairs_the_user_turn_in_history() {
    let _env = crate::test_env::ENV_LOCK.lock().await;
    let home = TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());

    let channel_impl = Arc::new(AddressRecordingChannel::named("test-channel"));
    let channel: Arc<dyn Channel> = channel_impl.clone();
    let ctx = dispatch_ctx(
        vec![channel],
        Arc::new(FixedReplyProvider {
            reply: String::new(),
        }),
        routing::RuntimeConfigSlot::default(),
    );

    let msg = traits::ChannelMessage {
        id: "msg-vision-1".into(),
        sender: "rantaiclaw_user".into(),
        reply_target: "chat-1".into(),
        content: "look at this [IMAGE:/tmp/cat.png]".into(),
        channel: "test-channel".into(),
        timestamp: 1,
        thread_ts: Some("thread-chat-1".into()),
        reply_anchor: Some("anchor-chat-1".into()),
        sender_aliases: Vec::new(),
        is_direct: false,
    };

    process_channel_message(Arc::clone(&ctx), msg.clone(), CancellationToken::new()).await;

    let sent = channel_impl.sent.lock().await;
    assert_eq!(sent.len(), 1, "one vision-refusal reply: {sent:?}");
    assert!(
        sent[0].content.contains("cannot read images"),
        "the reply names the vision capability: {sent:?}"
    );
    drop(sent);

    let key = conversation_history_key(&msg);
    let histories = ctx
        .conversation_histories
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let turns = histories.get(&key).expect("history for the conversation");
    let last = turns.last().expect("at least one turn recorded");
    assert_eq!(
        last.role, "assistant",
        "the capability branch must pair the user turn with an assistant entry, \
         otherwise the next message lands as a second consecutive user turn: {turns:?}"
    );
    assert!(
        last.content.contains(FAILED_TURN_MARKER),
        "the pairing carries the failed-turn marker: {last:?}"
    );
}

/// The context-overflow branch in `process_channel_message` (dispatch.rs)
/// used to compact history, tell the chat to resend, and
/// `return TurnEnd::Finished` without pairing the user turn appended at the
/// start of the turn — the same gap the capability branch beside it had. The
/// resent message then landed as a second consecutive user turn, and the
/// assistant turn the model would have produced ahead of it was the failed
/// one.
///
/// `FailingProvider` raises an error the overflow detector matches
/// ("exceeds the context window"), which is what drives dispatch into the
/// overflow branch. The message is plain text so the vision gate stays out of
/// the way and the provider is actually called.
#[tokio::test]
async fn a_context_overflow_pairs_the_user_turn_in_history() {
    let _env = crate::test_env::ENV_LOCK.lock().await;
    let home = TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());

    let channel_impl = Arc::new(AddressRecordingChannel::named("test-channel"));
    let channel: Arc<dyn Channel> = channel_impl.clone();
    let ctx = dispatch_ctx(
        vec![channel],
        Arc::new(FailingProvider {
            error:
                "OpenAI Codex stream error: Your input exceeds the context window of this model."
                    .to_string(),
        }),
        routing::RuntimeConfigSlot::default(),
    );

    let msg = drain_message("chat-1");
    process_channel_message(Arc::clone(&ctx), msg.clone(), CancellationToken::new()).await;

    let sent = channel_impl.sent.lock().await;
    assert_eq!(sent.len(), 1, "one overflow reply: {sent:?}");
    assert!(
        sent[0].content.contains("Context window exceeded")
            && sent[0].content.contains("Please resend"),
        "the reply asks the user to resend: {sent:?}"
    );
    drop(sent);

    let key = conversation_history_key(&msg);
    let histories = ctx
        .conversation_histories
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let turns = histories.get(&key).expect("history for the conversation");
    let last = turns.last().expect("at least one turn recorded");
    assert_eq!(
        last.role, "assistant",
        "the overflow branch must pair the user turn with an assistant entry, \
         otherwise the resent message lands as a second consecutive user turn: {turns:?}"
    );
    assert!(
        last.content.contains(FAILED_TURN_MARKER),
        "the pairing carries the failed-turn marker: {last:?}"
    );
}

/// Control for the test above: a reply whose attachment goes through sends one
/// message and records the reply itself, so the notice cannot be firing on
/// success.
#[tokio::test]
async fn a_delivered_reply_gets_no_notice_and_no_note() {
    let _env = crate::test_env::ENV_LOCK.lock().await;
    let home = TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());

    let channel_impl = Arc::new(AddressRecordingChannel::named("test-channel"));
    let channel: Arc<dyn Channel> = channel_impl.clone();
    let ctx = dispatch_ctx(
        vec![channel],
        Arc::new(FixedReplyProvider {
            reply: "Ini dia: [DOCUMENT:/tmp/catatan.txt]".to_string(),
        }),
        routing::RuntimeConfigSlot::default(),
    );

    process_channel_message(
        Arc::clone(&ctx),
        drain_message("chat-1"),
        CancellationToken::new(),
    )
    .await;

    let sent = channel_impl.sent.lock().await;
    assert_eq!(sent.len(), 1, "one send, no notice: {sent:?}");
    drop(sent);

    let key = conversation_history_key(&drain_message("chat-1"));
    let histories = ctx
        .conversation_histories
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let last = histories
        .get(&key)
        .and_then(|turns| turns.last())
        .expect("an assistant turn");
    assert!(
        !last.content.contains(UNDELIVERED_ATTACHMENT_NOTE)
            && !last.content.contains(UNDELIVERED_TURN_MARKER),
        "a delivered reply records no note: {last:?}"
    );
}

/// Plan 355 (F-26): a reply that was only a marker sent no text at all, so the
/// chat showed nothing — no file, no message, no error. Telegram, 06:38:25 and
/// 06:38:48 on 2026-09-12.
#[tokio::test]
async fn a_marker_only_reply_is_not_silence() {
    let _env = crate::test_env::ENV_LOCK.lock().await;
    let home = TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());

    let channel_impl = Arc::new(AttachmentFailingChannel::default());
    let channel: Arc<dyn Channel> = channel_impl.clone();
    let mut ctx = dispatch_ctx(
        vec![channel],
        Arc::new(FixedReplyProvider {
            reply: "[DOCUMENT:/tmp/catatan.txt]".to_string(),
        }),
        routing::RuntimeConfigSlot::default(),
    );
    // Attachments are an owner's. A guest's reply is filtered before it is sent.
    Arc::get_mut(&mut ctx)
        .expect("the context is not shared yet")
        .approval_owners = Arc::new(vec!["rantaiclaw_user".to_string()]);

    process_channel_message(
        Arc::clone(&ctx),
        drain_message("chat-1"),
        CancellationToken::new(),
    )
    .await;

    let attempts = channel_impl.attempts.lock().await;
    assert_eq!(
        attempts.len(),
        2,
        "the reply, then one notice: {attempts:?}"
    );
    assert!(
        attempts[1].content.contains("catatan.txt"),
        "the notice must name the file: {attempts:?}"
    );
}

/// Plan 355 (F-28): on 2026-09-12 a model read the runtime's own bookkeeping
/// back to the user — WhatsApp received exactly `(the previous reply was not
/// delivered)`, 38 characters. Bookkeeping the model may repeat never goes out.
#[test]
fn the_runtimes_own_history_notes_never_reach_the_chat() {
    let tools: Vec<Box<dyn Tool>> = vec![];
    for note in [
        UNDELIVERED_TURN_MARKER,
        UNDELIVERED_ATTACHMENT_NOTE,
        INTERRUPTED_TURN_MARKER,
        TIMED_OUT_TURN_MARKER,
        FAILED_TURN_MARKER,
    ] {
        let out = sanitize::sanitize_channel_response(&format!("Here you go. {note}"), &tools);
        assert!(!out.contains(note), "`{note}` survived: {out}");
        assert!(out.contains("Here you go."), "{out}");
    }
}

/// Plan 355 step 4, second clause: stripping the runtime's own note can empty a
/// reply. What goes out is then the existing fallback rather than silence. The
/// test pins the promise — something non-empty, and never the note itself —
/// rather than the sentence, which names malformed tool output even though the
/// cause here was a parroted note.
#[tokio::test]
async fn a_reply_that_was_only_an_internal_note_still_says_something() {
    let _env = crate::test_env::ENV_LOCK.lock().await;
    let home = TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());

    let channel_impl = Arc::new(AddressRecordingChannel::named("test-channel"));
    let channel: Arc<dyn Channel> = channel_impl.clone();
    let ctx = dispatch_ctx(
        vec![channel],
        Arc::new(FixedReplyProvider {
            reply: UNDELIVERED_TURN_MARKER.to_string(),
        }),
        routing::RuntimeConfigSlot::default(),
    );

    process_channel_message(
        Arc::clone(&ctx),
        drain_message("chat-1"),
        CancellationToken::new(),
    )
    .await;

    let sent = channel_impl.sent.lock().await;
    assert_eq!(sent.len(), 1, "one reply, not silence: {sent:?}");
    assert!(
        !sent[0].content.contains(UNDELIVERED_TURN_MARKER),
        "the note itself must never go out: {sent:?}"
    );
    assert!(
        !sent[0].content.trim().is_empty(),
        "an empty bubble is not an answer: {sent:?}"
    );
}

/// The classifier reads what the person saw from the reply's shape. The
/// end-to-end tests above prove dispatch calls it; this pins its decisions.
#[test]
fn a_failed_delivery_is_classified_by_what_the_person_saw() {
    let half = DeliveryFailure::classify("Ini dia: [DOCUMENT:/tmp/catatan.txt]");
    assert_eq!(
        half,
        DeliveryFailure::TextDelivered {
            files: vec!["catatan.txt".to_string()],
        }
    );
    assert!(half.notice().contains("catatan.txt"));

    // History is what the next turn reasons from, so it keeps the text the
    // person read and the model's own reply, without the markers. The runtime
    // no longer writes `[Used tools: …]` prose labels into history (the model
    // would copy them back), so a failed-delivery entry the runtime builds
    // from a sanitized reply carries no such label either.
    let recorded = half.history_entry("Ini dia: [DOCUMENT:/tmp/catatan.txt]");
    assert!(
        recorded.contains("Ini dia:") && recorded.contains(UNDELIVERED_ATTACHMENT_NOTE),
        "{recorded}"
    );
    assert!(!recorded.contains("[DOCUMENT:"), "{recorded}");
    assert!(
        !recorded.contains("[Used tools:"),
        "a failed-delivery history entry must not smuggle a prose label back into the model: {recorded}"
    );

    // A channel uploads in order and stops at the first failure, so with several
    // markers the notice must not claim a file the person may have received.
    let several = DeliveryFailure::classify(
        "Dua berkas: [DOCUMENT:/tmp/a.txt] [IMAGE:https://example.com/chart.png]",
    );
    let notice = several.notice();
    let lowered = notice.to_lowercase();
    assert!(
        lowered.contains("at least one")
            && lowered.contains("a.txt")
            && lowered.contains("chart.png"),
        "{notice}"
    );
    assert!(
        !notice.contains("I could not attach a.txt"),
        "naming one file as failed is a claim this side cannot make: {notice}"
    );

    let marker_only = DeliveryFailure::classify("[DOCUMENT:/tmp/catatan.txt]");
    assert_eq!(
        marker_only,
        DeliveryFailure::NothingSent {
            files: vec!["catatan.txt".to_string()],
        }
    );
    assert!(marker_only.notice().contains("catatan.txt"));
    assert_eq!(
        marker_only.history_entry("[DOCUMENT:/tmp/catatan.txt]"),
        UNDELIVERED_TURN_MARKER
    );

    let plain = DeliveryFailure::classify("just text");
    assert_eq!(plain, DeliveryFailure::NothingSent { files: Vec::new() });
    assert!(!plain.notice().contains("attach"), "{}", plain.notice());
    assert_eq!(plain.history_entry("just text"), UNDELIVERED_TURN_MARKER);
}

/// A reply inside a Slack thread, as Slack's own classifier builds it.
fn slack_thread_reply() -> traits::ChannelMessage {
    let channel = crate::channels::slack::SlackChannel::new(
        "xoxb-placeholder".into(),
        None,
        vec!["*".into()],
    );
    let message = serde_json::json!({
        "user": "U1", "text": "<@U_BOT> and then", "ts": "1700000002.000100",
        "thread_ts": "1700000001.000100"
    });
    match channel.classify_inbound(&message, "U_BOT", "", "C_CHAN") {
        crate::channels::slack::SlackInbound::Deliver(msg) => msg,
        other => panic!("the message must be delivered: {other:?}"),
    }
}

/// Replies on Telegram still quote the message they answer, the model's
/// answer and a runtime command's reply alike, now that the quote no longer
/// travels in `thread_ts`.
#[tokio::test]
async fn telegram_replies_quote_the_message_they_answer() {
    let _env = crate::test_env::ENV_LOCK.lock().await;
    let home = tempfile::TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());

    let channel_impl = Arc::new(AddressRecordingChannel::named("telegram"));
    let channel: Arc<dyn Channel> = channel_impl.clone();
    let ctx = dispatch_ctx(
        vec![channel],
        Arc::new(ModelCaptureProvider::default()),
        routing::RuntimeConfigSlot::default(),
    );

    for (message_id, text) in [(383, "/model"), (385, "hello")] {
        process_channel_message(
            Arc::clone(&ctx),
            telegram_dm(message_id, text),
            CancellationToken::new(),
        )
        .await;
    }

    let sent = channel_impl.sent.lock().await;
    let anchors: Vec<Option<&str>> = sent.iter().map(|m| m.reply_anchor.as_deref()).collect();
    assert_eq!(
        anchors,
        [Some("383"), Some("385")],
        "each reply must quote the message it answers: {sent:?}"
    );
    assert!(
        sent.iter().all(|m| m.thread_ts.is_none()),
        "Telegram has no platform thread: {sent:?}"
    );
}

/// With `thread_replies = false` a reply neither quotes nor threads.
///
/// The switch cleared one field while there was one. With two, clearing only
/// `thread_ts` leaves Telegram and Discord quoting with threading off, and
/// clearing only the anchor leaves Slack answering inside the thread. Both
/// channels go through the dispatch loop, which is where the switch lives.
#[tokio::test]
async fn threading_off_clears_both_the_thread_and_the_quote() {
    let _env = crate::test_env::ENV_LOCK.lock().await;
    let home = tempfile::TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());

    let telegram_impl = Arc::new(AddressRecordingChannel::named("telegram"));
    let slack_impl = Arc::new(AddressRecordingChannel::named("slack"));
    let telegram: Arc<dyn Channel> = telegram_impl.clone();
    let slack: Arc<dyn Channel> = slack_impl.clone();
    let threading_off = routing::RuntimeConfigSlot {
        state: Some(routing::RuntimeConfigState {
            defaults: ChannelRuntimeDefaults {
                default_provider: "test-provider".to_string(),
                model: "default-model".to_string(),
                temperature: 0.0,
                api_key: None,
                provider_api_keys: Arc::new(HashMap::new()),
                model_routes: Arc::new(Vec::new()),
                api_url: None,
                reliability: crate::config::ReliabilityConfig::default(),
                approval_owners: Arc::new(Vec::new()),
                guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
                allowed_commands: Arc::new(Vec::new()),
                autonomy_level: crate::security::AutonomyLevel::Supervised,
                autonomy_preset: Some(crate::approval::policy_writer::PolicyPreset::Manual),
                allowlists: Arc::new(HashMap::new()),
                message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
                max_tool_iterations: 5,

                min_relevance_score: 0.0,
                autonomous_tools: false,
                mention_only: Arc::new(HashMap::new()),
                thread_replies: Arc::new(HashMap::from([
                    ("telegram".to_string(), false),
                    ("slack".to_string(), false),
                ])),
            },
            last_applied_stamp: None,
            last_reload_error: None,
        }),
        ..routing::RuntimeConfigSlot::default()
    };
    let ctx = dispatch_ctx(
        vec![telegram, slack],
        Arc::new(ModelCaptureProvider::default()),
        threading_off,
    );

    // The inputs carry both fields, so an empty result is the switch at work
    // and not a parser that never set them.
    let telegram_message = telegram_dm(383, "hello");
    let slack_message = slack_thread_reply();
    assert!(telegram_message.reply_anchor.is_some());
    assert!(slack_message.thread_ts.is_some());

    let (tx, rx) = tokio::sync::mpsc::channel::<traits::ChannelMessage>(2);
    tx.send(telegram_message).await.unwrap();
    tx.send(slack_message).await.unwrap();
    drop(tx);
    run_message_dispatch_loop(rx, ctx, 1, CancellationToken::new()).await;

    let telegram_sent = telegram_impl.sent.lock().await;
    assert_eq!(telegram_sent.len(), 1, "{telegram_sent:?}");
    assert_eq!(
        telegram_sent[0].reply_anchor, None,
        "with threading off a Telegram reply must not quote"
    );
    let slack_sent = slack_impl.sent.lock().await;
    assert_eq!(slack_sent.len(), 1, "{slack_sent:?}");
    assert_eq!(
        slack_sent[0].thread_ts, None,
        "with threading off a Slack reply must not go into the thread"
    );
}

/// Every reply dispatch and the runtime commands send is built by
/// `ChannelMessage::reply`, which copies the chat, the thread and the quote
/// together. A site that builds its own `SendMessage` can copy one field and
/// forget another, and nothing fails: the reply still arrives, unquoted or
/// outside its thread. The behaviour tests above cover the answer and the
/// command reply; this covers the error, timeout and approval paths beside
/// them.
#[test]
fn dispatch_and_commands_build_every_reply_through_channel_message_reply() {
    for (file, source) in [
        ("dispatch.rs", include_str!("dispatch.rs")),
        ("commands.rs", include_str!("commands.rs")),
    ] {
        let production = production_half(source);
        for (n, line) in production.lines().enumerate() {
            if line.trim_start().starts_with("//") {
                continue;
            }
            assert!(
                !line.contains("SendMessage::new(") && !line.contains("SendMessage {"),
                "{file}:{} builds a reply by hand instead of through `reply`: {line}",
                n + 1
            );
        }
    }
}

/// `/model` in a Telegram DM, then an ordinary message: that message runs on
/// the model the DM switched to, and the next `/model` says so.
///
/// On 2026-09-11 the switch answered "Model switched" and the next `/model`
/// still showed the old model. The choice was stored under the key of the
/// `/model` message itself, which no later message reads.
#[tokio::test]
async fn a_model_switch_in_a_telegram_dm_reaches_the_next_message() {
    let _env = crate::test_env::ENV_LOCK.lock().await;
    let home = tempfile::TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());

    let channel_impl = Arc::new(TelegramRecordingChannel::default());
    let channel: Arc<dyn Channel> = channel_impl.clone();
    let provider_impl = Arc::new(ModelCaptureProvider::default());
    let mut ctx = dispatch_ctx(
        vec![channel],
        provider_impl.clone(),
        routing::RuntimeConfigSlot::default(),
    );
    // Switching the model runs on the owner's keys, so the sender is the owner.
    Arc::get_mut(&mut ctx)
        .expect("the context is not shared yet")
        .approval_owners = Arc::new(vec!["555".to_string()]);

    for (message_id, text) in [
        (383, "/model switched-model"),
        (385, "hello"),
        (387, "/model"),
    ] {
        process_channel_message(
            Arc::clone(&ctx),
            telegram_dm(message_id, text),
            CancellationToken::new(),
        )
        .await;
    }

    assert_eq!(
        provider_impl
            .models
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_slice(),
        &["switched-model".to_string()],
        "the ordinary message must run on the model this DM switched to"
    );
    let sent = channel_impl.sent_messages.lock().await;
    assert_eq!(sent.len(), 3, "{sent:?}");
    assert!(
        sent[2].contains("Current model: `switched-model`"),
        "the next /model must report the switch: {}",
        sent[2]
    );
}

/// The next message in a Telegram DM sees the bot's own previous answer.
///
/// The drive of 2026-09-11 asked for three colours, then which one was second,
/// and got "I have not mentioned any colours". Each message had its own key,
/// so history never held more than the exchange in progress.
#[tokio::test]
async fn a_telegram_dm_carries_the_previous_exchange_into_the_next_message() {
    let _env = crate::test_env::ENV_LOCK.lock().await;
    let home = tempfile::TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());

    let provider_impl = Arc::new(HistoryCaptureProvider::default());
    let channel: Arc<dyn Channel> = Arc::new(TelegramRecordingChannel::default());
    let ctx = dispatch_ctx(
        vec![channel],
        provider_impl.clone(),
        routing::RuntimeConfigSlot::default(),
    );

    process_channel_message(
        Arc::clone(&ctx),
        telegram_dm(383, "name three colours"),
        CancellationToken::new(),
    )
    .await;
    process_channel_message(
        ctx,
        telegram_dm(385, "which colour was second?"),
        CancellationToken::new(),
    )
    .await;

    let calls = provider_impl
        .calls
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    assert_eq!(calls.len(), 2);
    let roles: Vec<&str> = calls[1].iter().map(|(role, _)| role.as_str()).collect();
    assert_eq!(
        roles,
        ["system", "user", "assistant", "user"],
        "the second message must see the first exchange"
    );
    assert!(calls[1][2].1.contains("response-1"), "{:?}", calls[1]);
}

/// The thread every Slack message from [`tier_message`] replies inside.
const SLACK_THREAD_ROOT: &str = "1700000000.000100";

/// A message with `text` in one conversation on a tier channel, built by that
/// channel's own inbound parser. `id` keeps consecutive messages distinct.
fn tier_message(channel: &str, id: u32, text: &str) -> traits::ChannelMessage {
    match channel {
        "telegram" => telegram_dm(i64::from(id), text),
        "discord" => {
            let discord = crate::channels::discord::DiscordChannel::new(
                "t".into(),
                None,
                vec!["*".into()],
                false,
                false,
            );
            let payload = serde_json::json!({
                "id": format!("MSG_{id}"),
                "channel_id": "C_CHAN",
                "content": text,
                "author": { "id": "U_OK", "username": "rantaiclaw_user" },
            });
            match discord.classify_inbound(&payload, "U_BOT") {
                crate::channels::discord::DiscordInbound::Deliver(msg) => msg,
                other => panic!("the message must be delivered: {other:?}"),
            }
        }
        "slack" => {
            let slack = crate::channels::slack::SlackChannel::new(
                "xoxb-placeholder".into(),
                None,
                vec!["*".into()],
            );
            let payload = serde_json::json!({
                "user": "U1",
                "text": format!("<@U_BOT> {text}"),
                "ts": format!("1700000{id:03}.000200"),
                "thread_ts": SLACK_THREAD_ROOT,
                // The tier fixture is a DM (channel name and conversation are
                // both `slack`, and Slack carries the same prompt on DMs and
                // channels), so the platform's DM signal must be present —
                // otherwise `is_direct` falls through to `false` and the
                // prompt says "group chat" for a conversation that isn't one.
                "channel_type": "im",
            });
            match slack.classify_inbound(&payload, "U_BOT", "", "D0DM") {
                crate::channels::slack::SlackInbound::Deliver(msg) => msg,
                other => panic!("the message must be delivered: {other:?}"),
            }
        }
        #[cfg(feature = "whatsapp-web")]
        "whatsapp_web" => {
            use wa_rs_binary::jid::Jid;
            crate::channels::whatsapp_web::WhatsAppWebChannel::inbound_channel_message(
                &format!("3EB0{id}"),
                "+15550001111".into(),
                "15550001111@s.whatsapp.net".into(),
                text.into(),
                1_700_000_000,
                &Jid::pn("15550001111"),
            )
        }
        other => panic!("not a tier channel with a parser here: {other}"),
    }
}

/// The command forms a reply tells the user to type: every backticked span
/// whose verb is a runtime command, with its placeholders filled in.
fn named_commands(reply: &str) -> Vec<String> {
    reply
        .split('`')
        .skip(1)
        .step_by(2)
        .filter(|span| {
            matches!(
                span.trim_start_matches('/').split_whitespace().next(),
                Some("model" | "models" | "new" | "clear" | "help" | "start")
            )
        })
        .map(|span| span.replace("<model-id>", "x").replace("<provider>", "x"))
        .collect()
}

/// What a user sees after sending one message.
#[derive(Debug, PartialEq)]
enum TurnOutcome {
    /// The message reached the model.
    Model,
    /// Nothing was sent back and the model was not called.
    Silent,
    /// The runtime's `/model` reply.
    ModelReply,
    /// The runtime cleared the conversation and said what it kept.
    Reset,
    /// The runtime said the command does not exist and listed the ones that do.
    CommandList,
    /// The runtime's welcome with the command list.
    Welcome,
    /// A reply none of the above describes.
    Other(String),
}

/// Classify the turn that `text` produced, from the model calls and replies
/// it added. The markers are what plan 351 requires each reply to say: every
/// list names `/new` and `/clear`, a reset names the command that removes
/// long-term memory, and an unknown-command reply names the command sent.
fn classify_turn(text: &str, model_calls: usize, replies: &[SendMessage]) -> TurnOutcome {
    if model_calls > 0 {
        return TurnOutcome::Model;
    }
    let Some(reply) = replies.first() else {
        return TurnOutcome::Silent;
    };
    let reply = reply.content.as_str();
    let sent_verb = text.split_whitespace().next().unwrap_or("");
    let sent_verb = sent_verb.split('@').next().unwrap_or(sent_verb);
    if reply.contains("Current model") {
        TurnOutcome::ModelReply
    } else if reply.contains("rantaiclaw memory clear") {
        TurnOutcome::Reset
    } else if reply.contains(&format!("`{sent_verb}`")) && reply.contains("`/new`") {
        TurnOutcome::CommandList
    } else if reply.contains("`/new`") && reply.contains("`/clear`") {
        TurnOutcome::Welcome
    } else {
        TurnOutcome::Other(reply.to_string())
    }
}

/// Every slash command gets a runtime answer on the slash channels: a welcome
/// for `/start` and `/help`, a reset for `/new` and `/clear`, the command list
/// for one that does not exist, and silence for a command addressed to another
/// bot. Approval replies and pairing codes are left alone, because they are
/// consumed before a message reaches the runtime commands and the runtime must
/// never claim them. Slack cannot send a leading slash, so none of this applies
/// there. Messages come from each channel's own parser.
///
/// `/clear` used to reach the model, which answered "session cleared" while the
/// conversation kept every turn.
#[tokio::test]
async fn every_slash_command_gets_the_runtime_answer_its_channel_owes() {
    use TurnOutcome::{CommandList, Model, ModelReply, Reset, Silent, Welcome};

    let _env = crate::test_env::ENV_LOCK.lock().await;
    let home = tempfile::TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());

    let inputs = [
        "/start",
        "/start@rantaiclaw_bot",
        "/help",
        "/new",
        "/clear",
        "/model",
        "/foo",
        "/foo@otherbot",
        "/approve x",
        "/claim CODE",
        "hello there",
    ];
    let slash = [
        Welcome,
        Welcome,
        Welcome,
        Reset,
        Reset,
        ModelReply,
        CommandList,
        Silent,
        Model,
        Model,
        Model,
    ];
    let slack = [
        Model, Model, Model, Model, Model, Model, Model, Model, Model, Model, Model,
    ];
    let mut table = vec![
        ("telegram", slash.as_slice()),
        ("discord", slash.as_slice()),
    ];
    if cfg!(feature = "whatsapp-web") {
        table.push(("whatsapp_web", slash.as_slice()));
    }
    table.push(("slack", slack.as_slice()));

    let mut mismatches = Vec::new();
    for (channel_name, expected) in table {
        // Named, so `/start@rantaiclaw_bot` above is a command addressed to THIS
        // bot and must still be answered. A nameless fixture refuses it, which
        // is correct behaviour but proves only the refusal half of the rule.
        let channel_impl = Arc::new(AddressRecordingChannel::named_with_bot_username(
            channel_name,
            "rantaiclaw_bot",
        ));
        let channel: Arc<dyn Channel> = channel_impl.clone();
        let provider_impl = Arc::new(ModelCaptureProvider::default());
        let mut ctx = dispatch_ctx(
            vec![channel],
            provider_impl.clone(),
            routing::RuntimeConfigSlot::default(),
        );
        // Every channel's parser names a different sender. Only an owner is
        // offered every command, so the sender is an owner here to check how
        // each listing and reply spells the commands it names.
        Arc::get_mut(&mut ctx)
            .expect("the context is not shared yet")
            .approval_owners = Arc::new(vec!["*".to_string()]);

        for ((id, text), want) in (1u32..).zip(inputs).zip(expected) {
            let calls_before = provider_impl.call_count.load(Ordering::SeqCst);
            let sent_before = channel_impl.sent.lock().await.len();
            process_channel_message(
                Arc::clone(&ctx),
                tier_message(channel_name, id, text),
                CancellationToken::new(),
            )
            .await;
            let calls = provider_impl.call_count.load(Ordering::SeqCst) - calls_before;
            let replies = channel_impl.sent.lock().await[sent_before..].to_vec();

            let got = classify_turn(text, calls, &replies);
            if &got != want {
                mismatches.push(format!(
                    "{channel_name} {text:?}: got {got:?}, want {want:?}"
                ));
            }
            if calls == 0 {
                for reply in &replies {
                    for form in named_commands(&reply.content) {
                        if commands::parse_runtime_command(channel_name, &form, None).is_none() {
                            mismatches.push(format!(
                                "{channel_name} {text:?}: the reply names `{form}`, which this channel does not accept"
                            ));
                        }
                    }
                }
            }
        }
    }
    assert!(
        mismatches.is_empty(),
        "runtime command mismatches:\n{}",
        mismatches.join("\n")
    );
}

/// `/new` clears the conversation it is sent in and leaves every other one
/// alone, and the next message there starts without the old turns.
#[tokio::test]
async fn new_clears_only_the_conversation_it_is_sent_in() {
    let _env = crate::test_env::ENV_LOCK.lock().await;
    let home = tempfile::TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());

    let channel: Arc<dyn Channel> = Arc::new(AddressRecordingChannel::named("telegram"));
    let provider_impl = Arc::new(HistoryCaptureProvider::default());
    let ctx = dispatch_ctx(
        vec![channel],
        provider_impl.clone(),
        routing::RuntimeConfigSlot::default(),
    );

    let group_message = |message_id: i64, text: &str| {
        let mut update = telegram_update(message_id, -100_200_300, None);
        update["message"]["text"] = serde_json::json!(text);
        crate::channels::telegram::TelegramChannel::new("t".into(), vec!["*".into()], false)
            .parse_update_message(&update)
            .expect("the update parses")
            .0
    };
    let dm_key = conversation_history_key(&telegram_dm(1, "x"));
    let group_key = conversation_history_key(&group_message(2, "x"));
    assert_ne!(dm_key, group_key, "the fixture needs two conversations");

    for msg in [
        telegram_dm(1, "remember the colour blue"),
        group_message(2, "remember the colour red"),
        telegram_dm(3, "/new"),
    ] {
        process_channel_message(Arc::clone(&ctx), msg, CancellationToken::new()).await;
    }

    {
        let histories = ctx
            .conversation_histories
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        assert!(
            histories.get(&dm_key).is_none_or(Vec::is_empty),
            "the DM's history must be gone: {:?}",
            histories.get(&dm_key)
        );
        assert_eq!(
            histories.get(&group_key).map(Vec::len),
            Some(2),
            "the group keeps its own turns"
        );
    }

    process_channel_message(
        Arc::clone(&ctx),
        telegram_dm(4, "which colour?"),
        CancellationToken::new(),
    )
    .await;
    let calls = provider_impl
        .calls
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let last = calls.last().expect("the model was called");
    let roles: Vec<&str> = last.iter().map(|(role, _)| role.as_str()).collect();
    assert_eq!(
        roles,
        ["system", "user"],
        "after /new the DM starts without the old turns: {last:?}"
    );
}

/// Runtime commands answer on every tier channel, and every command a reply
/// tells the user to type is one their channel accepts.
///
/// `/model` used to work on Telegram and Discord only; on WhatsApp Web and
/// Slack it went to the model, which answered as a chatbot. The replies also
/// named `/model` everywhere, and Slack cannot send a leading slash, so a reply
/// there would teach a command that never arrives. Messages come from each
/// channel's own parser.
#[tokio::test]
async fn every_command_a_runtime_reply_names_is_one_its_channel_accepts() {
    let _env = crate::test_env::ENV_LOCK.lock().await;
    let home = tempfile::TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());

    let mut channels = vec![("telegram", "/"), ("discord", "/"), ("slack", "")];
    if cfg!(feature = "whatsapp-web") {
        channels.push(("whatsapp_web", "/"));
    }
    for (channel_name, prefix) in channels {
        let channel_impl = Arc::new(AddressRecordingChannel::named(channel_name));
        let channel: Arc<dyn Channel> = channel_impl.clone();
        let provider_impl = Arc::new(ModelCaptureProvider::default());
        let mut ctx = dispatch_ctx(
            vec![channel],
            provider_impl.clone(),
            routing::RuntimeConfigSlot::default(),
        );
        // Every channel's parser names a different sender. A refused switch
        // names no command, so the sender is an owner here to check how the
        // switch replies spell the commands they name.
        Arc::get_mut(&mut ctx)
            .expect("the context is not shared yet")
            .approval_owners = Arc::new(vec!["*".to_string()]);

        let commands = ["model", "models", "models no-such-provider", "model x"];
        for (id, command) in (1u32..).zip(commands) {
            process_channel_message(
                Arc::clone(&ctx),
                tier_message(channel_name, id, &format!("{prefix}{command}")),
                CancellationToken::new(),
            )
            .await;
        }

        assert_eq!(
            provider_impl.call_count.load(Ordering::SeqCst),
            0,
            "{channel_name}: a runtime command reached the model"
        );
        let sent = channel_impl.sent.lock().await;
        assert_eq!(
            sent.len(),
            commands.len(),
            "{channel_name}: one runtime reply per command: {sent:?}"
        );
        for reply in sent.iter() {
            for form in named_commands(&reply.content) {
                assert!(
                    commands::parse_runtime_command(channel_name, &form, None).is_some(),
                    "{channel_name}: the reply names `{form}`, which this channel does not accept: {}",
                    reply.content
                );
            }
        }
    }
}

/// Slack takes `models` without the slash it cannot send, answers inside the
/// thread the command came from, and leaves a sentence that starts with the
/// same word to the model.
#[tokio::test]
async fn slack_answers_a_bare_command_in_its_thread_and_leaves_sentences_to_the_model() {
    let _env = crate::test_env::ENV_LOCK.lock().await;
    let home = tempfile::TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());

    let channel_impl = Arc::new(AddressRecordingChannel::named("slack"));
    let channel: Arc<dyn Channel> = channel_impl.clone();
    let provider_impl = Arc::new(ModelCaptureProvider::default());
    let ctx = dispatch_ctx(
        vec![channel],
        provider_impl.clone(),
        routing::RuntimeConfigSlot::default(),
    );

    process_channel_message(
        Arc::clone(&ctx),
        tier_message("slack", 1, "models"),
        CancellationToken::new(),
    )
    .await;
    assert_eq!(
        provider_impl.call_count.load(Ordering::SeqCst),
        0,
        "a bare `models` is a runtime command on Slack"
    );
    {
        let sent = channel_impl.sent.lock().await;
        assert_eq!(sent.len(), 1, "{sent:?}");
        assert!(
            sent[0].content.contains("Current provider"),
            "{}",
            sent[0].content
        );
        assert_eq!(
            sent[0].thread_ts.as_deref(),
            Some(SLACK_THREAD_ROOT),
            "the reply stays in the thread the command came from"
        );
    }

    process_channel_message(
        ctx,
        tier_message("slack", 2, "model apa yang kamu pakai?"),
        CancellationToken::new(),
    )
    .await;
    assert_eq!(
        provider_impl.call_count.load(Ordering::SeqCst),
        1,
        "a sentence that starts with `model` is chat, not a command"
    );
}

/// Approval prompts and runtime commands spell their verbs with one prefix
/// rule. With two copies, one learns that Slack cannot send a leading slash and
/// the other does not, which is how a Slack owner was once told to type
/// `/approve`, a message that never arrives.
#[test]
fn approval_prompts_and_runtime_commands_share_one_prefix_rule() {
    let approvals = production_half(include_str!("approval_relay.rs"));
    let runtime_commands = production_half(include_str!("commands.rs"));
    assert!(
        approvals.contains("commands::command_prefix("),
        "the approval prompt must print the prefix the runtime commands parse"
    );
    let copies = approvals.matches("\"slack\" => \"\"").count()
        + runtime_commands.matches("\"slack\" => \"\"").count();
    assert_eq!(
        copies, 1,
        "the Slack exception to the slash prefix must be written once"
    );
}

/// A native dispatcher turn that ran three tool calls in one response stores
/// them as one carrier assistant row plus three `tool` rows
/// (`NativeToolDispatcher::to_provider_messages`, `src/agent/dispatcher.rs`).
/// The normalizer must keep every `tool` row whose carrier is present — a run
/// of `tool` rows after a carrier stays together, not just the first one.
#[test]
fn normalize_keeps_three_results_after_native_carrier() {
    let carrier_payload = serde_json::json!({
        "content": "",
        "tool_calls": [
            {"id": "c-1", "name": "a", "arguments": {}},
            {"id": "c-2", "name": "b", "arguments": {}},
            {"id": "c-3", "name": "c", "arguments": {}},
        ]
    })
    .to_string();
    let turns = vec![
        ChatMessage::user("q1"),
        ChatMessage::assistant(carrier_payload),
        ChatMessage::tool(r#"{"tool_call_id":"c-1","content":"r1"}"#),
        ChatMessage::tool(r#"{"tool_call_id":"c-2","content":"r2"}"#),
        ChatMessage::tool(r#"{"tool_call_id":"c-3","content":"r3"}"#),
        ChatMessage::assistant("reply"),
    ];

    let normalized = normalize_cached_channel_turns(turns);

    assert_eq!(
        normalized.len(),
        6,
        "every tool row stays attached: {normalized:?}"
    );
    let tool_rows: Vec<_> = normalized
        .iter()
        .filter(|t| t.role == "tool")
        .map(|t| t.content.as_str())
        .collect();
    assert_eq!(
        tool_rows,
        vec![
            r#"{"tool_call_id":"c-1","content":"r1"}"#,
            r#"{"tool_call_id":"c-2","content":"r2"}"#,
            r#"{"tool_call_id":"c-3","content":"r3"}"#,
        ],
        "all three results survive, none orphaned: {normalized:?}"
    );
}

/// Compaction through `drop_overlong_rows` shares the same attachment rule:
/// a `tool` row whose body exceeds the per-message char cap is dropped
/// together with its preceding carrier row and every other `tool` row in the
/// same run, since the model would see the carrier with a missing result in
/// its next prompt.
#[tokio::test]
async fn compact_drops_carrier_and_all_three_results_when_one_oversize() {
    let (_env, _audit) = crate::test_env::redirect_audit_temp().await;
    let ctx = minimal_channel_context();
    let sender_key = "compact-test:chat-oversize-three";

    let carrier_payload = serde_json::json!({
        "content": "",
        "tool_calls": [
            {"id": "c-1", "name": "a", "arguments": {}},
            {"id": "c-2", "name": "b", "arguments": {}},
            {"id": "c-3", "name": "c", "arguments": {}},
        ]
    })
    .to_string();
    let long_result = serde_json::json!({
        "tool_call_id": "c-2",
        "content": "x".repeat(5000),
    })
    .to_string();

    let mut turns = Vec::new();
    for i in 0..14 {
        turns.push(ChatMessage::user(format!("fill-q-{i}")));
        turns.push(ChatMessage::assistant(format!("fill-a-{i}")));
    }
    turns.push(ChatMessage::user("late-q"));
    turns.push(ChatMessage::assistant(carrier_payload));
    turns.push(ChatMessage::tool(
        r#"{"tool_call_id":"c-1","content":"r1"}"#,
    ));
    turns.push(ChatMessage::tool(long_result));
    turns.push(ChatMessage::tool(
        r#"{"tool_call_id":"c-3","content":"r3"}"#,
    ));
    turns.push(ChatMessage::assistant("after"));
    ctx.conversation_histories
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(sender_key.to_string(), turns);

    let _ = super::history::compact_sender_history(&ctx, sender_key);

    let stored = ctx
        .conversation_histories
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(sender_key)
        .cloned()
        .unwrap_or_default();
    assert!(
        !stored.iter().any(|t| t.role == "tool"),
        "every tool row leaves with its carrier when one result is oversize: {stored:?}"
    );
    assert!(
        !stored
            .iter()
            .any(|t| t.role == "assistant" && t.content.contains("\"tool_calls\"")),
        "the carrier is dropped together with its results: {stored:?}"
    );
    assert!(
        stored
            .iter()
            .any(|t| t.role == "user" && t.content == "late-q"),
        "the surrounding turns survive: {stored:?}"
    );
    assert!(
        stored
            .iter()
            .any(|t| t.role == "assistant" && t.content == "after"),
        "the trailing assistant survives: {stored:?}"
    );
}

/// A carrier whose tool-call tag uses one of the parser's accepted aliases
/// (`<toolcall>`, `<tool-call>`, `<invoke>` — see `parse_tool_calls_for_provider`
/// and `TOOL_CALL_OPEN_TAGS`) still looks like a carrier to the normalizer:
/// a `tool`-role row that follows an alias carrier stays attached, not dropped
/// as an orphan.
#[test]
fn normalize_keeps_tool_row_after_alias_carrier() {
    for alias in &["<toolcall>", "<tool-call>", "<invoke>"] {
        let carrier = format!("{alias}\n{{\"name\":\"x\",\"arguments\":{{}}}}\n</toolcall>");
        let turns = vec![
            ChatMessage::user("q1"),
            ChatMessage::assistant(carrier),
            ChatMessage::tool(r#"{"tool_call_id":"c-1","content":"r1"}"#),
            ChatMessage::assistant("a1"),
        ];

        let normalized = normalize_cached_channel_turns(turns);

        assert_eq!(
            normalized.len(),
            4,
            "alias `{alias}` is recognised as a carrier so the tool row attaches: {normalized:?}"
        );
        assert!(
            normalized[1].content.contains(alias),
            "the carrier keeps its alias tag: {:?}",
            normalized[1]
        );
        assert_eq!(
            normalized[2].role, "tool",
            "the tool row survives: {normalized:?}"
        );
    }
}

/// Compaction follows the same attachment rule for alias carriers: the pair
/// either survives whole or leaves together, never an orphan result row.
#[tokio::test]
async fn compact_drops_alias_carrier_and_results_together_when_oversize() {
    let (_env, _audit) = crate::test_env::redirect_audit_temp().await;
    let ctx = minimal_channel_context();
    let sender_key = "compact-test:chat-alias-oversize";

    let alias = "<toolcall>";
    let carrier = format!("{alias}\n{{\"name\":\"x\",\"arguments\":{{}}}}\n</toolcall>");
    let long_results: String = format!("[Tool results]\n{}", "x".repeat(5000));

    let mut turns = Vec::new();
    for i in 0..14 {
        turns.push(ChatMessage::user(format!("fill-q-{i}")));
        turns.push(ChatMessage::assistant(format!("fill-a-{i}")));
    }
    turns.push(ChatMessage::user("late-q"));
    turns.push(ChatMessage::assistant(carrier));
    turns.push(ChatMessage::user(long_results));
    turns.push(ChatMessage::assistant("after"));
    ctx.conversation_histories
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(sender_key.to_string(), turns);

    let _ = super::history::compact_sender_history(&ctx, sender_key);

    let stored = ctx
        .conversation_histories
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(sender_key)
        .cloned()
        .unwrap_or_default();
    assert!(
        !stored
            .iter()
            .any(|t| t.role == "user" && t.content.starts_with("[Tool results]")),
        "the XML tool-results user row is dropped with its alias carrier: {stored:?}"
    );
    assert!(
        !stored.iter().any(|t| t.content.contains("<toolcall>")),
        "no carrier row that paired the dropped result survives: {stored:?}"
    );
}

/// A carrier written in GLM's line grammar (`name/param>value`, the format
/// `parse_glm_style_tool_calls` accepts in `agent/loop_.rs`) is a real carrier
/// for the normalizer: a `tool` row that follows it must stay attached, not
/// be dropped as orphan, the same way it does after an XML or native carrier.
#[test]
fn normalize_keeps_tool_row_after_glm_grammar_carrier() {
    let carrier = "shell/command>ls -la\nhttp_request/url>https://example.com";
    let turns = vec![
        ChatMessage::user("q1"),
        ChatMessage::assistant(carrier.to_string()),
        ChatMessage::tool(r#"{"tool_call_id":"c-1","content":"r1"}"#),
        ChatMessage::assistant("a1"),
    ];

    let normalized = normalize_cached_channel_turns(turns);

    assert_eq!(
        normalized.len(),
        4,
        "GLM line grammar is a carrier so the tool row attaches: {normalized:?}"
    );
    assert_eq!(normalized[1].role, "assistant");
    assert!(
        normalized[1].content.contains("shell/command>ls -la"),
        "the carrier row keeps its GLM shape: {:?}",
        normalized[1]
    );
    assert_eq!(normalized[2].role, "tool");
}

/// Compaction follows the same attachment rule for GLM grammar carriers: an
/// oversize `[Tool results]` user row that pairs one must leave with the
/// carrier, never an orphan result row.
#[tokio::test]
async fn compact_drops_glm_grammar_carrier_and_results_together_when_oversize() {
    let (_env, _audit) = crate::test_env::redirect_audit_temp().await;
    let ctx = minimal_channel_context();
    let sender_key = "compact-test:chat-glm-oversize";

    let carrier = "shell/command>ls -la";
    let long_results: String = format!("[Tool results]\n{}", "x".repeat(5000));

    let mut turns = Vec::new();
    for i in 0..14 {
        turns.push(ChatMessage::user(format!("fill-q-{i}")));
        turns.push(ChatMessage::assistant(format!("fill-a-{i}")));
    }
    turns.push(ChatMessage::user("late-q"));
    turns.push(ChatMessage::assistant(carrier.to_string()));
    turns.push(ChatMessage::user(long_results));
    turns.push(ChatMessage::assistant("after"));
    ctx.conversation_histories
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(sender_key.to_string(), turns);

    let _ = super::history::compact_sender_history(&ctx, sender_key);

    let stored = ctx
        .conversation_histories
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(sender_key)
        .cloned()
        .unwrap_or_default();
    assert!(
        !stored
            .iter()
            .any(|t| t.role == "user" && t.content.starts_with("[Tool results]")),
        "the GLM tool-results user row is dropped with its carrier: {stored:?}"
    );
    assert!(
        !stored
            .iter()
            .any(|t| t.role == "assistant" && t.content.contains("shell/command>ls -la")),
        "no carrier row that paired the dropped result survives: {stored:?}"
    );
}

/// The other GLM line-grammar shape `parse_glm_style_tool_calls` in
/// `agent/loop_.rs` accepts is `name/{json}` — a line whose first
/// `/`-prefixed token is a tool name and whose rest is a JSON object that
/// parses. A carrier whose call lines all use this form (no `>` anywhere,
/// no tags, no fences, no `"tool_calls"`) must still be a carrier: the
/// dispatcher stores the raw response text, so this is the shape a GLM
/// assistant row lands in. Otherwise `drop_overlong_rows` would keep the
/// carrier while dropping every attached `[Tool results]` row, orphaning
/// the carrier.
#[test]
fn normalize_keeps_tool_row_after_glm_json_form_carrier() {
    let carrier = r#"shell/{"command":"ls -la"}
http_request/{"url":"https://example.com"}"#;
    let turns = vec![
        ChatMessage::user("q1"),
        ChatMessage::assistant(carrier.to_string()),
        ChatMessage::tool(r#"{"tool_call_id":"c-1","content":"r1"}"#),
        ChatMessage::assistant("a1"),
    ];

    let normalized = normalize_cached_channel_turns(turns);

    assert_eq!(
        normalized.len(),
        4,
        "GLM `name/{{json}}` line grammar is a carrier so the tool row attaches: {normalized:?}"
    );
    assert_eq!(normalized[1].role, "assistant");
    assert!(
        normalized[1]
            .content
            .contains(r#"shell/{"command":"ls -la"}"#),
        "the carrier row keeps its GLM JSON shape: {:?}",
        normalized[1]
    );
    assert_eq!(normalized[2].role, "tool");
}

/// Compaction follows the same attachment rule for `name/{json}` GLM
/// carriers: an oversize `[Tool results]` user row that pairs one must
/// leave with the carrier, never an orphan result row.
#[tokio::test]
async fn compact_drops_glm_json_form_carrier_and_results_together_when_oversize() {
    let (_env, _audit) = crate::test_env::redirect_audit_temp().await;
    let ctx = minimal_channel_context();
    let sender_key = "compact-test:chat-glm-json-oversize";

    let carrier = r#"shell/{"command":"ls -la"}"#;
    let long_results: String = format!("[Tool results]\n{}", "x".repeat(5000));

    let mut turns = Vec::new();
    for i in 0..14 {
        turns.push(ChatMessage::user(format!("fill-q-{i}")));
        turns.push(ChatMessage::assistant(format!("fill-a-{i}")));
    }
    turns.push(ChatMessage::user("late-q"));
    turns.push(ChatMessage::assistant(carrier.to_string()));
    turns.push(ChatMessage::user(long_results));
    turns.push(ChatMessage::assistant("after"));
    ctx.conversation_histories
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(sender_key.to_string(), turns);

    let _ = super::history::compact_sender_history(&ctx, sender_key);

    let stored = ctx
        .conversation_histories
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(sender_key)
        .cloned()
        .unwrap_or_default();
    assert!(
        !stored
            .iter()
            .any(|t| t.role == "user" && t.content.starts_with("[Tool results]")),
        "the GLM `name/{{json}}` tool-results user row is dropped with its carrier: {stored:?}"
    );
    assert!(
        !stored.iter().any(|t| {
            t.role == "assistant" && t.content.contains(r#"shell/{"command":"ls -la"}"#)
        }),
        "no `name/{{json}}` carrier row that paired the dropped result survives: {stored:?}"
    );
}

/// A plain assistant row that merely contains `>` (with or without `/`) is not
/// a carrier — the recogniser must not false-positive on prose that happens
/// to look tool-call-shaped, or it would glue an unrelated `tool` row to the
/// plain assistant row above it. The two `/`-shaped samples each pin one
/// requirement: `src/main.rs` passes the alphanumeric gate but has neither a
/// `>` after the slash nor a `{`-opening rest, so only the `>`/`{json}`
/// requirement rejects it — without that clause the recogniser would
/// false-positive on any `alphanumeric/rest` line; `check foo/bar baz quux`
/// is rejected only by the alphanumeric gate, because the space in its tool
/// part ends recognition before the `>`/`{json}` requirement is reached.
#[test]
fn is_tool_call_carrier_rejects_plain_prose_with_gt() {
    for prose in [
        "the answer is > 5 and we stop here.",
        "ratio > threshold, so done.",
        "if a > b and b > c, the chain holds.",
        "no tool call here, just punctuation > end.",
        "src/main.rs",
        "check foo/bar baz quux",
    ] {
        assert!(
            !is_tool_call_carrier(prose),
            "plain prose with `>` is not a carrier: {prose}"
        );
    }
}

/// A native tool result lands in the cached channel turns as a `tool`-role
/// message (`NativeToolDispatcher::to_provider_messages` flattens each
/// `ToolResults` entry to a `ChatMessage::tool`). The normalizer must pass
/// these through untouched so the next turn's provider still sees the result;
/// the cache keeps each `tool` row attached to its preceding assistant
/// carrier so the next prompt is well-formed.
#[test]
fn tool_role_is_preserved_through_normalize() {
    let turns = vec![
        ChatMessage::user("q1"),
        ChatMessage::assistant("<tool_call>{...}</tool_call>"),
        ChatMessage::tool("tool output"),
        ChatMessage::assistant("a1"),
    ];

    let normalized = normalize_cached_channel_turns(turns);

    assert_eq!(
        normalized.len(),
        4,
        "the tool role passes through and does not perturb the user/assistant pairing"
    );
    assert_eq!(normalized[0].role, "user");
    assert_eq!(normalized[0].content, "q1");
    assert_eq!(normalized[1].role, "assistant");
    assert_eq!(normalized[2].role, "tool");
    assert_eq!(normalized[2].content, "tool output");
    assert_eq!(normalized[3].role, "assistant");
    assert_eq!(normalized[3].content, "a1");
}

/// Sixty user/tool/assistant turns, normalized in one pass, must keep the
/// cache well-formed: every row at index >=1 immediately follows a call row,
/// the normalized slice starts at a `user` row, and no `tool` row appears
/// before any user row exists in the conversation.
#[test]
fn normalize_sixty_turns_keeps_user_first_and_tools_attached() {
    let mut turns = Vec::new();
    for i in 0..60 {
        turns.push(ChatMessage::user(format!("q{i}")));
        turns.push(ChatMessage::assistant(format!(
            "<tool_call>{{\"name\":\"memory_store\",\"arguments\":{{\"i\":{i}}}}}"
        )));
        turns.push(ChatMessage::tool(format!("tool output {i}")));
        turns.push(ChatMessage::assistant(format!("a{i}")));
    }

    let normalized = normalize_cached_channel_turns(turns);

    assert_eq!(
        normalized.len(),
        240,
        "60 turns each emit 4 rows (user, carrier, tool, assistant): {normalized:?}"
    );
    assert_eq!(normalized[0].role, "user", "the cache starts at a user row");
    for (idx, turn) in normalized.iter().enumerate() {
        if turn.role == "tool" {
            assert!(idx >= 1, "a tool row cannot be the first row");
            let preceding = &normalized[idx - 1];
            assert_eq!(
                preceding.role, "assistant",
                "a tool row must immediately follow an assistant call row, got: {preceding:?}"
            );
            assert!(
                preceding.content.contains("<tool_call>"),
                "the preceding assistant row must be a carrier, got: {preceding:?}"
            );
        }
    }
    for turn in &normalized {
        assert!(
            !turn.content.contains("<tool_call>\n…"),
            "tool bodies must never be ellipsis-truncated by the normalizer"
        );
    }
}

/// An XML-shape cache: the dispatcher flattens `ToolResults` into a single
/// `user` row whose content starts with `[Tool results]`. The normalizer must
/// keep that user row attached to the preceding XML carrier assistant row
/// (the only one whose text contains `<tool_call>` blocks) and must not
/// truncate the row mid-block.
#[test]
fn normalize_xml_tool_results_user_row_stays_attached_to_call_row() {
    let turns = vec![
        ChatMessage::user("q1"),
        ChatMessage::assistant("<tool_call>{...}</tool_call>some text after"),
        ChatMessage::user("[Tool results]\n<tool_result name=\"x\">\nhello\n</tool_result>"),
        ChatMessage::assistant("a1"),
    ];

    let normalized = normalize_cached_channel_turns(turns);

    assert_eq!(
        normalized.len(),
        4,
        "the XML [Tool results] user row must stay attached, not merge or drop"
    );
    assert_eq!(normalized[0].role, "user");
    assert_eq!(normalized[0].content, "q1");
    assert_eq!(normalized[1].role, "assistant");
    assert!(
        normalized[1].content.contains("<tool_call>"),
        "the assistant row is the XML carrier: {:?}",
        normalized[1]
    );
    assert_eq!(normalized[2].role, "user");
    assert!(
        normalized[2].content.starts_with("[Tool results]"),
        "the tool-results user row survives untouched"
    );
    assert!(
        !normalized[2].content.contains("…"),
        "the tool body must not be ellipsis-truncated"
    );
    assert_eq!(normalized[3].role, "assistant");
    assert_eq!(normalized[3].content, "a1");
}

/// An orphan `tool` row at the start of the cache (no preceding assistant
/// call row in the kept slice, e.g. after a load-time strip removed the
/// call row but the result row remained) must be dropped by the normalizer.
#[test]
fn normalize_drops_orphan_tool_rows() {
    let turns = vec![
        ChatMessage::tool("leftover from a dropped pair"),
        ChatMessage::user("q1"),
        ChatMessage::assistant("<tool_call>{...}</tool_call>"),
        ChatMessage::tool("attached"),
    ];

    let normalized = normalize_cached_channel_turns(turns);

    assert!(
        normalized
            .iter()
            .filter(|t| t.role == "tool" && t.content == "leftover from a dropped pair")
            .count()
            == 0,
        "an orphan tool row at the head is dropped: {normalized:?}"
    );
    assert!(
        normalized
            .iter()
            .any(|t| t.role == "tool" && t.content == "attached"),
        "the attached tool row survives: {normalized:?}"
    );
}

/// A `tool` row whose preceding assistant row is a plain text response (no
/// tool-call marker) is an orphan — the call row was dropped earlier or never
/// landed. The normalizer must drop it instead of handing the next turn's
/// provider a result with no matching call.
#[test]
fn normalize_drops_tool_row_after_plain_assistant() {
    let turns = vec![
        ChatMessage::user("q1"),
        ChatMessage::assistant("just a plain text reply"),
        ChatMessage::tool("a result with no matching call"),
        ChatMessage::assistant("<tool_call>{...}</tool_call>"),
        ChatMessage::tool("an attached result"),
    ];

    let normalized = normalize_cached_channel_turns(turns);

    assert!(
        !normalized
            .iter()
            .any(|t| t.role == "tool" && t.content == "a result with no matching call"),
        "an orphan tool row is dropped: {normalized:?}"
    );
    assert!(
        normalized
            .iter()
            .any(|t| t.role == "tool" && t.content == "an attached result"),
        "the attached tool row survives: {normalized:?}"
    );
}

/// Compaction must never truncate a tool body mid-block. A 5,000-character
/// `tool` row whose char-count exceeds `CHANNEL_HISTORY_COMPACT_CONTENT_CHARS`
/// (600) must either be kept whole or be dropped together with the preceding
/// call row; the model cannot safely consume a partially-truncated body.
#[tokio::test]
async fn compact_does_not_truncate_long_tool_body_mid_block() {
    let (_env, _audit) = crate::test_env::redirect_audit_temp().await;
    let ctx = minimal_channel_context();
    let sender_key = "compact-test:chat-1";

    let long_tool_body: String = "x".repeat(5000);
    let tool_payload = serde_json::json!({
        "tool_call_id": "call-x",
        "content": long_tool_body,
    })
    .to_string();
    let call_row = ChatMessage::assistant(
        "<tool_call>{\"name\":\"x\",\"arguments\":{},\"id\":\"call-x\"}".to_string(),
    );

    // 15 user/assistant turns before the long-tool pair, so the pair lands in
    // the last 12 (positions 31 and 32).
    let mut turns = Vec::new();
    for i in 0..15 {
        turns.push(ChatMessage::user(format!("fill-q-{i}")));
        turns.push(ChatMessage::assistant(format!("fill-a-{i}")));
    }
    turns.push(ChatMessage::user("late-q"));
    turns.push(call_row.clone());
    turns.push(ChatMessage::tool(tool_payload.clone()));
    ctx.conversation_histories
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(sender_key.to_string(), turns);

    let compacted = super::history::compact_sender_history(&ctx, sender_key);
    assert!(compacted, "compaction reports a change happened");

    let stored = ctx
        .conversation_histories
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(sender_key)
        .cloned()
        .unwrap_or_default();

    let tool_rows: Vec<_> = stored.iter().filter(|t| t.role == "tool").collect();
    assert_eq!(
        tool_rows.len(),
        0,
        "a tool row whose body exceeds the per-message char limit must be dropped together with its call row, found: {tool_rows:?}"
    );
    let still_has_call = stored
        .iter()
        .any(|t| t.role == "assistant" && t.content.contains("call-x"));
    assert!(
        !still_has_call,
        "the call row is dropped together with the dropped tool body: {stored:?}"
    );
}

/// A tool row whose body fits within the per-message char limit (600) but is
/// in the kept slice must survive compaction unchanged — whole call rows
/// survive compaction as a unit, never half-truncated.
#[tokio::test]
async fn compact_keeps_short_tool_row_whole() {
    let (_env, _audit) = crate::test_env::redirect_audit_temp().await;
    let ctx = minimal_channel_context();
    let sender_key = "compact-test:chat-3";

    let call_row = ChatMessage::assistant(
        "<tool_call>{\"name\":\"x\",\"arguments\":{},\"id\":\"call-x\"}".to_string(),
    );
    let tool_row = ChatMessage::tool("short body that does not exceed the cap");

    let mut turns = Vec::new();
    for i in 0..15 {
        turns.push(ChatMessage::user(format!("fill-q-{i}")));
        turns.push(ChatMessage::assistant(format!("fill-a-{i}")));
    }
    turns.push(ChatMessage::user("late-q"));
    turns.push(call_row);
    turns.push(tool_row);
    ctx.conversation_histories
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(sender_key.to_string(), turns);

    let _ = super::history::compact_sender_history(&ctx, sender_key);
    let stored = ctx
        .conversation_histories
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(sender_key)
        .cloned()
        .unwrap_or_default();

    assert!(
        stored
            .iter()
            .any(|t| t.role == "tool" && t.content == "short body that does not exceed the cap"),
        "the kept tool row survives whole: {stored:?}"
    );
}

/// A user/assistant row whose body exceeds the per-message char limit must be
/// dropped whole (no mid-row truncation), so the cache is always well-formed.
/// The test plants a 5,000-char user row at index 16 (within the kept slice of
/// 12 messages), so current behaviour would ellipsis-truncate it.
#[tokio::test]
async fn compact_drops_user_row_whose_body_exceeds_limit() {
    let (_env, _audit) = crate::test_env::redirect_audit_temp().await;
    let ctx = minimal_channel_context();
    let sender_key = "compact-test:chat-2";

    let long_user_body: String = "u".repeat(5000);
    let mut turns = Vec::new();
    // First 8 user/assistant pairs (indices 0..16).
    for i in 0..8 {
        turns.push(ChatMessage::user(format!("q-{i}")));
        turns.push(ChatMessage::assistant(format!("a-{i}")));
    }
    // The long user row lands at index 16 — inside the kept slice (last 12).
    turns.push(ChatMessage::user(long_user_body.clone()));
    // A few short ones to ensure the long row is followed by something kept.
    turns.push(ChatMessage::assistant("after-long"));
    turns.push(ChatMessage::user("late-q"));
    turns.push(ChatMessage::assistant("late-a"));
    ctx.conversation_histories
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(sender_key.to_string(), turns);

    let _ = super::history::compact_sender_history(&ctx, sender_key);

    let stored = ctx
        .conversation_histories
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(sender_key)
        .cloned()
        .unwrap_or_default();

    let cap = CHANNEL_HISTORY_COMPACT_CONTENT_CHARS + '…'.len_utf8();
    for turn in &stored {
        assert!(
            turn.content.chars().count() <= cap,
            "a kept row must be at or below the cap (truncated with ellipsis): {turn:?}"
        );
        if turn.content.starts_with('u') {
            assert!(
                turn.content.ends_with('…'),
                "an overlong plain user row is truncated, not dropped: {turn:?}"
            );
        }
    }
}

/// `append_sender_turn` must trim in whole turns, never leave the cache with a
/// `tool` row whose preceding call row was sliced off.
#[tokio::test]
async fn append_trims_in_whole_turns() {
    let (_env, _audit) = crate::test_env::redirect_audit_temp().await;
    let ctx = minimal_channel_context();
    let sender_key = "append-trim:chat-1";

    // Pre-fill the cache with MAX_CHANNEL_HISTORY user rows that don't use
    // tools (one turn each), then push a tool-using turn and assert the trim
    // drops the oldest user/assistant pair (whole) and the new tool-using
    // turn lands intact at the end.
    let max = super::MAX_CHANNEL_HISTORY;
    for i in 0..max {
        super::history::append_sender_turn(&ctx, sender_key, ChatMessage::user(format!("q-{i}")));
        super::history::append_sender_turn(
            &ctx,
            sender_key,
            ChatMessage::assistant(format!("a-{i}")),
        );
    }
    super::history::append_sender_turn(&ctx, sender_key, ChatMessage::user("late-q"));
    super::history::append_sender_turn(
        &ctx,
        sender_key,
        ChatMessage::assistant("<tool_call>{\"name\":\"x\"}</tool_call>"),
    );
    super::history::append_sender_turn(&ctx, sender_key, ChatMessage::tool("short result"));

    let stored = ctx
        .conversation_histories
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(sender_key)
        .cloned()
        .unwrap_or_default();
    assert!(stored.len() <= max, "the cap is respected: {stored:?}");
    assert_eq!(
        stored[0].role, "user",
        "the first row is always a user row, never an orphan tool row: {stored:?}"
    );
    for (idx, turn) in stored.iter().enumerate() {
        if turn.role == "tool" {
            let preceding = &stored[idx - 1];
            assert!(
                preceding.role == "assistant"
                    && crate::channels::dispatch::is_tool_call_carrier(&preceding.content),
                "a tool row must immediately follow its carrier, got: {preceding:?} at idx {}",
                idx - 1
            );
        }
    }
    // The trim cut at the new turn boundary; the carrier+result pair at the
    // end is intact.
    let last_three: Vec<_> = stored.iter().rev().take(3).collect();
    assert_eq!(last_three[2].role, "user", "late-q survives: {stored:?}");
    assert_eq!(last_three[1].role, "assistant", "the carrier survives");
    assert!(
        last_three[1].content.contains("<tool_call>"),
        "the carrier has its tool-call marker: {last_three:?}"
    );
    assert_eq!(last_three[0].role, "tool", "the result survives");
}

/// Build a `ChannelRuntimeContext` with only the fields `compact_sender_history`
/// reads (history map + optional history store). Used by the INV 2 tests.
fn minimal_channel_context() -> ChannelRuntimeContext {
    let mut channels_by_name: HashMap<String, Arc<dyn Channel>> = HashMap::new();
    channels_by_name.insert(
        "telegram".to_string(),
        Arc::new(RecordingChannel::default()) as Arc<dyn Channel>,
    );
    ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider: Arc::new(ToolCallingProvider),
        default_provider: Arc::new("test-provider".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("test-model".to_string()),
        temperature: 0.0,
        max_tool_iterations: 10,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions::default(),
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(Vec::new()),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    }
}

#[tokio::test]
async fn message_dispatch_processes_messages_in_parallel() {
    let channel_impl = Arc::new(RecordingChannel::default());
    let channel: Arc<dyn Channel> = channel_impl.clone();

    let mut channels_by_name = HashMap::new();
    channels_by_name.insert(channel.name().to_string(), channel);

    let runtime_ctx = Arc::new(ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider: Arc::new(SlowProvider {
            delay: Duration::from_millis(250),
        }),
        default_provider: Arc::new("test-provider".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("test-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 10,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions::default(),
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(Vec::new()),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    });

    let (tx, rx) = tokio::sync::mpsc::channel::<traits::ChannelMessage>(4);
    tx.send(traits::ChannelMessage {
        sender_aliases: Vec::new(),
        id: "1".to_string(),
        sender: "alice".to_string(),
        reply_target: "alice".to_string(),
        content: "hello".to_string(),
        channel: "test-channel".to_string(),
        timestamp: 1,
        thread_ts: None,
        reply_anchor: None,
        is_direct: false,
    })
    .await
    .unwrap();
    tx.send(traits::ChannelMessage {
        sender_aliases: Vec::new(),
        id: "2".to_string(),
        sender: "bob".to_string(),
        reply_target: "bob".to_string(),
        content: "world".to_string(),
        channel: "test-channel".to_string(),
        timestamp: 2,
        thread_ts: None,
        reply_anchor: None,
        is_direct: false,
    })
    .await
    .unwrap();
    drop(tx);

    let started = Instant::now();
    run_message_dispatch_loop(rx, runtime_ctx, 2, CancellationToken::new()).await;
    let elapsed = started.elapsed();

    assert!(
        elapsed < Duration::from_millis(430),
        "expected parallel dispatch (<430ms), got {:?}",
        elapsed
    );

    let sent_messages = channel_impl.sent_messages.lock().await;
    assert_eq!(sent_messages.len(), 2);
}

#[tokio::test]
async fn message_dispatch_interrupts_in_flight_telegram_request_and_preserves_context() {
    // Effort rule 3 (F-6): this drives the dispatch loop and touches history, so
    // it must not write into the developer's real profile. Time is deliberately
    // not paused: the two messages are ordered by a real delay below.
    let _env = crate::test_env::ENV_LOCK.lock().await;
    let home = TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());

    let channel_impl = Arc::new(TelegramRecordingChannel::default());
    let channel: Arc<dyn Channel> = channel_impl.clone();

    let mut channels_by_name = HashMap::new();
    channels_by_name.insert(channel.name().to_string(), channel);

    let provider_impl = Arc::new(DelayedHistoryCaptureProvider {
        delay: Duration::from_millis(250),
        calls: std::sync::Mutex::new(Vec::new()),
    });

    let runtime_ctx = Arc::new(ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider: provider_impl.clone(),
        default_provider: Arc::new("test-provider".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("test-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 10,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions::default(),
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: true,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(Vec::new()),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    });

    let (tx, rx) = tokio::sync::mpsc::channel::<traits::ChannelMessage>(8);
    let send_task = tokio::spawn(async move {
        tx.send(traits::ChannelMessage {
            sender_aliases: Vec::new(),
            id: "msg-1".to_string(),
            sender: "alice".to_string(),
            reply_target: "chat-1".to_string(),
            content: "forwarded content".to_string(),
            channel: "telegram".to_string(),
            timestamp: 1,
            thread_ts: None,
            reply_anchor: None,
            is_direct: false,
        })
        .await
        .unwrap();
        tokio::time::sleep(Duration::from_millis(40)).await;
        tx.send(traits::ChannelMessage {
            sender_aliases: Vec::new(),
            id: "msg-2".to_string(),
            sender: "alice".to_string(),
            reply_target: "chat-1".to_string(),
            content: "summarize this".to_string(),
            channel: "telegram".to_string(),
            timestamp: 2,
            thread_ts: None,
            reply_anchor: None,
            is_direct: false,
        })
        .await
        .unwrap();
    });

    run_message_dispatch_loop(rx, runtime_ctx, 4, CancellationToken::new()).await;
    send_task.await.unwrap();

    let sent_messages = channel_impl.sent_messages.lock().await;
    assert_eq!(sent_messages.len(), 1);
    assert!(sent_messages[0].starts_with("chat-1:"));
    assert!(sent_messages[0].contains("response-2"));
    drop(sent_messages);

    let calls = provider_impl
        .calls
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    assert_eq!(calls.len(), 2);
    let second_call = &calls[1];
    assert!(second_call
        .iter()
        .any(|(role, content)| { role == "user" && content.contains("forwarded content") }));
    assert!(second_call
        .iter()
        .any(|(role, content)| { role == "user" && content.contains("summarize this") }));
    assert!(
        !second_call.iter().any(|(role, _)| role == "assistant"),
        "cancelled turn should not persist an assistant response"
    );
    // Plan 359 writes an interruption note on the restart path only. This path
    // is the other one: the sender is still here and their context is theirs.
    assert!(
        !second_call
            .iter()
            .any(|(_, content)| content.contains(INTERRUPTED_TURN_MARKER)),
        "a newer message from the same sender is not a restart: {second_call:?}"
    );
}

#[tokio::test]
async fn message_dispatch_interrupt_scope_is_same_sender_same_chat() {
    let channel_impl = Arc::new(TelegramRecordingChannel::default());
    let channel: Arc<dyn Channel> = channel_impl.clone();

    let mut channels_by_name = HashMap::new();
    channels_by_name.insert(channel.name().to_string(), channel);

    let runtime_ctx = Arc::new(ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider: Arc::new(SlowProvider {
            delay: Duration::from_millis(180),
        }),
        default_provider: Arc::new("test-provider".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("test-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 10,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions::default(),
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: true,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(Vec::new()),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    });

    let (tx, rx) = tokio::sync::mpsc::channel::<traits::ChannelMessage>(8);
    let send_task = tokio::spawn(async move {
        tx.send(traits::ChannelMessage {
            sender_aliases: Vec::new(),
            id: "msg-a".to_string(),
            sender: "alice".to_string(),
            reply_target: "chat-1".to_string(),
            content: "first chat".to_string(),
            channel: "telegram".to_string(),
            timestamp: 1,
            thread_ts: None,
            reply_anchor: None,
            is_direct: false,
        })
        .await
        .unwrap();
        tokio::time::sleep(Duration::from_millis(30)).await;
        tx.send(traits::ChannelMessage {
            sender_aliases: Vec::new(),
            id: "msg-b".to_string(),
            sender: "alice".to_string(),
            reply_target: "chat-2".to_string(),
            content: "second chat".to_string(),
            channel: "telegram".to_string(),
            timestamp: 2,
            thread_ts: None,
            reply_anchor: None,
            is_direct: false,
        })
        .await
        .unwrap();
    });

    run_message_dispatch_loop(rx, runtime_ctx, 4, CancellationToken::new()).await;
    send_task.await.unwrap();

    let sent_messages = channel_impl.sent_messages.lock().await;
    assert_eq!(sent_messages.len(), 2);
    assert!(sent_messages.iter().any(|msg| msg.starts_with("chat-1:")));
    assert!(sent_messages.iter().any(|msg| msg.starts_with("chat-2:")));
}

#[tokio::test]
async fn process_channel_message_cancels_scoped_typing_task() {
    let channel_impl = Arc::new(RecordingChannel::default());
    let channel: Arc<dyn Channel> = channel_impl.clone();

    let mut channels_by_name = HashMap::new();
    channels_by_name.insert(channel.name().to_string(), channel);

    let runtime_ctx = Arc::new(ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider: Arc::new(SlowProvider {
            delay: Duration::from_millis(20),
        }),
        default_provider: Arc::new("test-provider".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("test-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 10,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions::default(),
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(Vec::new()),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    });

    process_channel_message(
        runtime_ctx,
        traits::ChannelMessage {
            sender_aliases: Vec::new(),
            id: "typing-msg".to_string(),
            sender: "alice".to_string(),
            reply_target: "chat-typing".to_string(),
            content: "hello".to_string(),
            channel: "test-channel".to_string(),
            timestamp: 1,
            thread_ts: None,
            reply_anchor: None,
            is_direct: false,
        },
        CancellationToken::new(),
    )
    .await;

    let starts = channel_impl.start_typing_calls.load(Ordering::SeqCst);
    let stops = channel_impl.stop_typing_calls.load(Ordering::SeqCst);
    assert_eq!(starts, 1, "start_typing should be called once");
    assert_eq!(stops, 1, "stop_typing should be called once");
}

#[test]
fn prompt_contains_all_sections() {
    let ws = make_workspace();
    let tools = vec![("shell", "Run commands"), ("file_read", "Read files")];
    let prompt = build_system_prompt(ws.path(), "test-model", &tools, &[], None, None, true);

    // Section headers
    assert!(prompt.contains("## Tools"), "missing Tools section");
    assert!(prompt.contains("## Safety"), "missing Safety section");
    assert!(prompt.contains("## Workspace"), "missing Workspace section");
    assert!(
        prompt.contains("## Project Context"),
        "missing Project Context"
    );
    assert!(
        prompt.contains("## Current Date & Time"),
        "missing Date/Time"
    );
    assert!(prompt.contains("## Runtime"), "missing Runtime section");
}

#[test]
fn prompt_injects_tools() {
    let ws = make_workspace();
    let tools = vec![
        ("shell", "Run commands"),
        ("memory_recall", "Search memory"),
    ];
    let prompt = build_system_prompt(ws.path(), "gpt-4o", &tools, &[], None, None, true);

    assert!(prompt.contains("**shell**"));
    assert!(prompt.contains("**memory_recall**"));
    // Descriptions reach the model via native specs / the XML tool block; the
    // `## Tools` section is names only after plan 531.
}

#[test]
fn prompt_includes_single_tool_protocol_block_after_append() {
    let ws = make_workspace();
    let tools = vec![("shell", "Run commands")];
    let mut prompt = build_system_prompt(ws.path(), "gpt-4o", &tools, &[], None, None, true);

    assert!(
        !prompt.contains("## Tool Use Protocol"),
        "build_system_prompt should not emit protocol block directly"
    );

    prompt.push_str(&build_tool_instructions(&[]));

    assert_eq!(
        prompt.matches("## Tool Use Protocol").count(),
        1,
        "protocol block should appear exactly once in the final prompt"
    );
}

#[test]
fn prompt_injects_safety() {
    let ws = make_workspace();
    let prompt = build_system_prompt(ws.path(), "model", &[], &[], None, None, true);

    assert!(prompt.contains("Do not exfiltrate private data"));
    assert!(prompt.contains("Do not run destructive commands"));
    assert!(prompt.contains("Prefer `trash` over `rm`"));
}

#[test]
fn prompt_injects_workspace_files() {
    let ws = make_workspace();
    let prompt = build_system_prompt(ws.path(), "model", &[], &[], None, None, true);

    assert!(prompt.contains("### SOUL.md"), "missing SOUL.md header");
    assert!(prompt.contains("Be helpful"), "missing SOUL content");
    assert!(prompt.contains("### IDENTITY.md"), "missing IDENTITY.md");
    assert!(
        prompt.contains("Name: RantaiClaw"),
        "missing IDENTITY content"
    );
    assert!(prompt.contains("### USER.md"), "missing USER.md");
    assert!(prompt.contains("### AGENTS.md"), "missing AGENTS.md");
    assert!(prompt.contains("### TOOLS.md"), "missing TOOLS.md");
    // HEARTBEAT.md is intentionally excluded from channel prompts — it's only
    // relevant to the heartbeat worker and causes LLMs to emit spurious
    // "HEARTBEAT_OK" acknowledgments in channel conversations.
    assert!(
        !prompt.contains("### HEARTBEAT.md"),
        "HEARTBEAT.md should not be in channel prompt"
    );
    assert!(prompt.contains("### MEMORY.md"), "missing MEMORY.md");
    assert!(prompt.contains("User likes Rust"), "missing MEMORY content");
}

#[test]
fn prompt_missing_file_markers() {
    let tmp = TempDir::new().unwrap();
    // Empty workspace — no files at all
    let prompt = build_system_prompt(tmp.path(), "model", &[], &[], None, None, true);

    assert!(prompt.contains("[File not found: SOUL.md]"));
    assert!(prompt.contains("[File not found: AGENTS.md]"));
    assert!(prompt.contains("[File not found: IDENTITY.md]"));
}

#[test]
fn prompt_bootstrap_only_if_exists() {
    let ws = make_workspace();
    // No BOOTSTRAP.md — should not appear
    let prompt = build_system_prompt(ws.path(), "model", &[], &[], None, None, true);
    assert!(
        !prompt.contains("### BOOTSTRAP.md"),
        "BOOTSTRAP.md should not appear when missing"
    );

    // Create BOOTSTRAP.md — should appear
    std::fs::write(ws.path().join("BOOTSTRAP.md"), "# Bootstrap\nFirst run.").unwrap();
    let prompt2 = build_system_prompt(ws.path(), "model", &[], &[], None, None, true);
    assert!(
        prompt2.contains("### BOOTSTRAP.md"),
        "BOOTSTRAP.md should appear when present"
    );
    assert!(prompt2.contains("First run"));
}

#[test]
fn prompt_no_daily_memory_injection() {
    let ws = make_workspace();
    let memory_dir = ws.path().join("memory");
    std::fs::create_dir_all(&memory_dir).unwrap();
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    std::fs::write(
        memory_dir.join(format!("{today}.md")),
        "# Daily\nSome note.",
    )
    .unwrap();

    let prompt = build_system_prompt(ws.path(), "model", &[], &[], None, None, true);

    // Daily notes should NOT be in the system prompt (on-demand via tools)
    assert!(
        !prompt.contains("Daily Notes"),
        "daily notes should not be auto-injected"
    );
    assert!(
        !prompt.contains("Some note"),
        "daily content should not be in prompt"
    );
}

#[test]
fn prompt_runtime_metadata() {
    let ws = make_workspace();
    let prompt = build_system_prompt(ws.path(), "claude-sonnet-4", &[], &[], None, None, true);

    assert!(prompt.contains("Model: claude-sonnet-4"));
    assert!(prompt.contains(&format!("OS: {}", std::env::consts::OS)));
    assert!(prompt.contains("Host:"));
}

#[test]
fn prompt_skills_include_instructions_and_tools() {
    let ws = make_workspace();
    let skills = vec![crate::skills::Skill {
        name: "code-review".into(),
        description: "Review code for bugs".into(),
        version: "1.0.0".into(),
        author: None,
        tags: vec![],
        tools: vec![crate::skills::SkillTool {
            name: "lint".into(),
            description: "Run static checks".into(),
            kind: "shell".into(),
            command: "cargo clippy".into(),
            args: HashMap::new(),
        }],
        prompts: vec!["Always run cargo test before final response.".into()],
        location: None,
        requires: crate::skills::SkillRequires::default(),
        install_recipes: Vec::new(),
        remote: false,
        origin: None,
    }];

    let prompt = build_system_prompt(ws.path(), "model", &[], &skills, None, None, true);

    assert!(prompt.contains("<available_skills>"), "missing skills XML");
    assert!(prompt.contains("<name>code-review</name>"));
    assert!(prompt.contains("<description>Review code for bugs</description>"));
    assert!(prompt.contains("SKILL.md</location>"));
    assert!(prompt.contains("<instructions>"));
    assert!(
        prompt.contains("<instruction>Always run cargo test before final response.</instruction>")
    );
    assert!(prompt.contains("<tools>"));
    assert!(prompt.contains("<name>lint</name>"));
    assert!(prompt.contains("<kind>shell</kind>"));
    assert!(!prompt.contains("loaded on demand"));
}

#[test]
fn prompt_skills_compact_mode_omits_instructions_and_tools() {
    let ws = make_workspace();
    let skills = vec![crate::skills::Skill {
        name: "code-review".into(),
        description: "Review code for bugs".into(),
        version: "1.0.0".into(),
        author: None,
        tags: vec![],
        tools: vec![crate::skills::SkillTool {
            name: "lint".into(),
            description: "Run static checks".into(),
            kind: "shell".into(),
            command: "cargo clippy".into(),
            args: HashMap::new(),
        }],
        prompts: vec!["Always run cargo test before final response.".into()],
        location: None,
        requires: crate::skills::SkillRequires::default(),
        install_recipes: Vec::new(),
        remote: false,
        origin: None,
    }];

    let prompt = build_system_prompt_with_mode(
        ws.path(),
        "model",
        &[],
        &skills,
        None,
        None,
        false,
        crate::config::SkillsPromptInjectionMode::Compact,
        PromptAudience::Owner,
        OwnerFiles::Load,
        crate::security::AutonomyLevel::Supervised,
    );

    assert!(prompt.contains("<available_skills>"), "missing skills XML");
    assert!(prompt.contains("<name>code-review</name>"));
    assert!(prompt.contains("<location>skills/code-review/SKILL.md</location>"));
    assert!(prompt.contains("loaded on demand"));
    assert!(!prompt.contains("<instructions>"));
    assert!(
        !prompt.contains("<instruction>Always run cargo test before final response.</instruction>")
    );
    assert!(!prompt.contains("<tools>"));
}

#[test]
fn prompt_skills_escape_reserved_xml_chars() {
    let ws = make_workspace();
    let skills = vec![crate::skills::Skill {
        name: "code<review>&".into(),
        description: "Review \"unsafe\" and 'risky' bits".into(),
        version: "1.0.0".into(),
        author: None,
        tags: vec![],
        tools: vec![crate::skills::SkillTool {
            name: "run\"linter\"".into(),
            description: "Run <lint> & report".into(),
            kind: "shell&exec".into(),
            command: "cargo clippy".into(),
            args: HashMap::new(),
        }],
        prompts: vec!["Use <tool_call> and & keep output \"safe\"".into()],
        location: None,
        requires: crate::skills::SkillRequires::default(),
        install_recipes: Vec::new(),
        remote: false,
        origin: None,
    }];

    let prompt = build_system_prompt(ws.path(), "model", &[], &skills, None, None, true);

    assert!(prompt.contains("<name>code&lt;review&gt;&amp;</name>"));
    assert!(prompt.contains(
        "<description>Review &quot;unsafe&quot; and &apos;risky&apos; bits</description>"
    ));
    assert!(prompt.contains("<name>run&quot;linter&quot;</name>"));
    assert!(prompt.contains("<description>Run &lt;lint&gt; &amp; report</description>"));
    assert!(prompt.contains("<kind>shell&amp;exec</kind>"));
    assert!(prompt.contains(
        "<instruction>Use &lt;tool_call&gt; and &amp; keep output &quot;safe&quot;</instruction>"
    ));
}

#[test]
fn prompt_truncation() {
    let ws = make_workspace();
    // Write a file larger than BOOTSTRAP_MAX_CHARS
    let big_content = "x".repeat(BOOTSTRAP_MAX_CHARS + 1000);
    std::fs::write(ws.path().join("AGENTS.md"), &big_content).unwrap();

    let prompt = build_system_prompt(ws.path(), "model", &[], &[], None, None, true);

    assert!(
        prompt.contains("truncated at"),
        "large files should be truncated"
    );
    assert!(
        !prompt.contains(&big_content),
        "full content should not appear"
    );
}

#[test]
fn prompt_empty_files_skipped() {
    let ws = make_workspace();
    std::fs::write(ws.path().join("TOOLS.md"), "").unwrap();

    let prompt = build_system_prompt(ws.path(), "model", &[], &[], None, None, true);

    // Empty file should not produce a header
    assert!(
        !prompt.contains("### TOOLS.md"),
        "empty files should be skipped"
    );
}

#[test]
fn channel_log_truncation_is_utf8_safe_for_multibyte_text() {
    let msg = "Hello from RantaiClaw 🌍. Current status is healthy, and café-style UTF-8 text stays safe in logs.";

    // Reproduces the production crash path where channel logs truncate at 80 chars.
    let result = std::panic::catch_unwind(|| crate::util::truncate_with_ellipsis(msg, 80));
    assert!(
        result.is_ok(),
        "truncate_with_ellipsis should never panic on UTF-8"
    );

    let truncated = result.unwrap();
    assert!(!truncated.is_empty());
    assert!(truncated.is_char_boundary(truncated.len()));
}

#[test]
fn prompt_contains_channel_capabilities() {
    let ws = make_workspace();
    let prompt = build_system_prompt(ws.path(), "model", &[], &[], None, None, true);

    assert!(
        prompt.contains("## Channel Capabilities"),
        "missing Channel Capabilities section"
    );
    assert!(
        prompt.contains("running as a messaging bot"),
        "missing channel context"
    );
    assert!(
        prompt.contains("NEVER repeat, describe, or echo credentials"),
        "missing security instruction"
    );
}

#[test]
fn prompt_workspace_path() {
    let ws = make_workspace();
    let prompt = build_system_prompt(ws.path(), "model", &[], &[], None, None, true);

    assert!(prompt.contains(&format!("Working directory: `{}`", ws.path().display())));
}

/// Builds the channel system prompt for a guest audience or an owner audience
/// over the workspace `ws`, with no skills and no tools.
fn channel_prompt_for(ws: &TempDir, guest: bool) -> String {
    build_system_prompt_with_mode(
        ws.path(),
        "model",
        &[],
        &[],
        None,
        None,
        false,
        crate::config::SkillsPromptInjectionMode::Full,
        if guest {
            PromptAudience::Guest
        } else {
            PromptAudience::Owner
        },
        OwnerFiles::Load,
        crate::security::AutonomyLevel::Supervised,
    )
}

/// A guest prompt describes the guest's turn, not the host: no absolute
/// workspace path (it carries the OS user name), no host name, no timezone
/// of the machine, no `TOOLS.md` (its scaffold asks the owner for SSH
/// hosts and device nicknames) and no `AGENTS.md` (its scaffold names tools).
#[test]
fn guest_prompt_carries_no_host_or_workspace_details() {
    let ws = make_workspace();
    std::fs::write(
        ws.path().join("TOOLS.md"),
        "# Tools\nSSH host: box-a.internal.example",
    )
    .unwrap();
    let path = ws.path().display().to_string();

    let guest = channel_prompt_for(&ws, true);

    assert!(
        !guest.contains(&path),
        "the absolute workspace path reached a guest prompt:\n{guest}"
    );
    assert!(
        guest.contains("File paths are relative to the bot's workspace."),
        "the guest workspace section is missing:\n{guest}"
    );
    assert!(
        !guest.contains("Host:"),
        "the host line reached a guest prompt:\n{guest}"
    );
    assert!(
        guest.contains("Timezone: UTC"),
        "a guest prompt must state UTC, not the host zone:\n{guest}"
    );
    assert!(
        !guest.contains("### TOOLS.md") && !guest.contains("box-a.internal.example"),
        "TOOLS.md reached a guest prompt:\n{guest}"
    );
    // `AGENTS.md` is the owner's operating manual, so it stays out of a guest's
    // prompt. The files that describe the bot stay.
    assert!(!guest.contains("### AGENTS.md"), "{guest}");
    assert!(guest.contains("### SOUL.md"), "{guest}");
    assert!(guest.contains("### IDENTITY.md"), "{guest}");
}

/// Control for the test above: the owner prompt keeps all four, byte for
/// byte what it had before the guest prompt was narrowed.
#[test]
fn owner_prompt_keeps_host_workspace_and_tools_file() {
    let ws = make_workspace();
    let path = ws.path().display().to_string();

    let owner = channel_prompt_for(&ws, false);

    assert!(
        owner.contains(&format!("Working directory: `{path}`")),
        "{owner}"
    );
    assert!(owner.contains("Host: "), "{owner}");
    assert!(
        owner.contains(&format!("Timezone: {}", chrono::Local::now().format("%Z"))),
        "{owner}"
    );
    assert!(owner.contains("### TOOLS.md"), "{owner}");
    assert!(owner.contains("### AGENTS.md"), "{owner}");
}

#[tokio::test]
async fn build_memory_context_includes_recalled_entries() {
    let tmp = TempDir::new().unwrap();
    let mem = SqliteMemory::new(tmp.path()).unwrap();
    mem.store("age_fact", "Age is 45", MemoryCategory::Core, None)
        .await
        .unwrap();

    let context = build_memory_context(&mem, "age", 0.0, &crate::memory::MemoryView::All).await;
    assert!(context.contains("[Memory context]"));
    assert!(context.contains("Age is 45"));
}

#[tokio::test]
async fn build_memory_context_surfaces_conversation_scoped_entry() {
    let tmp = TempDir::new().unwrap();
    let mem = SqliteMemory::new(tmp.path()).unwrap();
    // Stored under a specific conversation scope, it must be recalled when
    // that conversation's view asks. Curated category: `conversation` entries
    // are transcript rows and are excluded from injection outright.
    mem.store(
        "scoped_fact",
        "Project ships Friday",
        MemoryCategory::Core,
        Some("telegram:u1"),
    )
    .await
    .unwrap();

    let view = crate::memory::MemoryView::Only("telegram:u1".to_string());
    let context = build_memory_context(&mem, "ship", 0.0, &view).await;
    assert!(context.contains("Project ships Friday"));
}

#[tokio::test]
async fn process_channel_message_restores_per_sender_history_on_follow_ups() {
    let channel_impl = Arc::new(RecordingChannel::default());
    let channel: Arc<dyn Channel> = channel_impl.clone();

    let mut channels_by_name = HashMap::new();
    channels_by_name.insert(channel.name().to_string(), channel);

    let provider_impl = Arc::new(HistoryCaptureProvider::default());

    let runtime_ctx = Arc::new(ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider: provider_impl.clone(),
        default_provider: Arc::new("test-provider".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("test-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 5,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions::default(),
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(Vec::new()),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    });

    process_channel_message(
        runtime_ctx.clone(),
        traits::ChannelMessage {
            sender_aliases: Vec::new(),
            id: "msg-a".to_string(),
            sender: "alice".to_string(),
            reply_target: "chat-1".to_string(),
            content: "hello".to_string(),
            channel: "test-channel".to_string(),
            timestamp: 1,
            thread_ts: None,
            reply_anchor: None,
            is_direct: false,
        },
        CancellationToken::new(),
    )
    .await;

    process_channel_message(
        runtime_ctx,
        traits::ChannelMessage {
            sender_aliases: Vec::new(),
            id: "msg-b".to_string(),
            sender: "alice".to_string(),
            reply_target: "chat-1".to_string(),
            content: "follow up".to_string(),
            channel: "test-channel".to_string(),
            timestamp: 2,
            thread_ts: None,
            reply_anchor: None,
            is_direct: false,
        },
        CancellationToken::new(),
    )
    .await;

    let calls = provider_impl
        .calls
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].len(), 2);
    assert_eq!(calls[0][0].0, "system");
    assert_eq!(calls[0][1].0, "user");
    assert_eq!(calls[1].len(), 4);
    assert_eq!(calls[1][0].0, "system");
    assert_eq!(calls[1][1].0, "user");
    assert_eq!(calls[1][2].0, "assistant");
    assert_eq!(calls[1][3].0, "user");
    assert!(calls[1][1].1.contains("hello"));
    assert!(calls[1][2].1.contains("response-1"));
    assert!(calls[1][3].1.contains("follow up"));
}

#[tokio::test]
async fn process_channel_message_enriches_current_turn_without_persisting_context() {
    let channel_impl = Arc::new(RecordingChannel::default());
    let channel: Arc<dyn Channel> = channel_impl.clone();

    let mut channels_by_name = HashMap::new();
    channels_by_name.insert(channel.name().to_string(), channel);

    let provider_impl = Arc::new(HistoryCaptureProvider::default());
    let runtime_ctx = Arc::new(ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider: provider_impl.clone(),
        default_provider: Arc::new("test-provider".to_string()),
        memory: Arc::new(RecallMemory),
        tools_registry: Arc::new(vec![]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("test-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 5,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions::default(),
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(vec!["alice".to_string()]),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    });

    process_channel_message(
        runtime_ctx.clone(),
        traits::ChannelMessage {
            sender_aliases: Vec::new(),
            id: "msg-ctx-1".to_string(),
            sender: "alice".to_string(),
            reply_target: "chat-ctx".to_string(),
            content: "hello".to_string(),
            channel: "test-channel".to_string(),
            timestamp: 1,
            thread_ts: None,
            reply_anchor: None,
            // A named owner in a direct chat: the one place the whole store is read.
            is_direct: true,
        },
        CancellationToken::new(),
    )
    .await;

    let calls = provider_impl
        .calls
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].len(), 2);
    assert_eq!(calls[0][1].0, "user");
    assert!(calls[0][1].1.contains("[Memory context]"));
    assert!(calls[0][1].1.contains("Age is 45"));
    assert!(calls[0][1].1.contains("hello"));

    let histories = runtime_ctx
        .conversation_histories
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let turns = histories
        .get(&conversation::ConversationKey::new("test-channel", "chat-ctx").resolve())
        .expect("history should be stored for sender");
    assert_eq!(turns[0].role, "user");
    assert_eq!(turns[0].content, "hello");
    assert!(!turns[0].content.contains("[Memory context]"));
}

#[tokio::test]
async fn process_channel_message_telegram_keeps_system_instruction_at_top_only() {
    let channel_impl = Arc::new(TelegramRecordingChannel::default());
    let channel: Arc<dyn Channel> = channel_impl.clone();

    let mut channels_by_name = HashMap::new();
    channels_by_name.insert(channel.name().to_string(), channel);

    let provider_impl = Arc::new(HistoryCaptureProvider::default());
    let mut histories = HashMap::new();
    histories.insert(
        conversation::ConversationKey::new("telegram", "chat-telegram").resolve(),
        vec![
            ChatMessage::assistant("stale assistant"),
            ChatMessage::user("earlier user question"),
            ChatMessage::assistant("earlier assistant reply"),
        ],
    );

    let runtime_ctx = Arc::new(ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider: provider_impl.clone(),
        default_provider: Arc::new("test-provider".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("test-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 5,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(histories)),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions::default(),
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        // An owner: a guest is told nothing about attachments.
        approval_owners: Arc::new(vec!["alice".to_string()]),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    });

    process_channel_message(
        runtime_ctx.clone(),
        traits::ChannelMessage {
            sender_aliases: Vec::new(),
            id: "tg-msg-1".to_string(),
            sender: "alice".to_string(),
            reply_target: "chat-telegram".to_string(),
            content: "hello".to_string(),
            channel: "telegram".to_string(),
            timestamp: 1,
            thread_ts: None,
            reply_anchor: None,
            is_direct: false,
        },
        CancellationToken::new(),
    )
    .await;

    let calls = provider_impl
        .calls
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].len(), 4);

    let roles = calls[0]
        .iter()
        .map(|(role, _)| role.as_str())
        .collect::<Vec<_>>();
    assert_eq!(roles, vec!["system", "user", "assistant", "user"]);
    // Pinned as a promise, not a sentence: the instruction is addressed to this
    // platform and carries the marker vocabulary. Plan 356 rewrote the wording,
    // and a test that greps one sentence fails for a change it should not judge.
    assert!(
        calls[0][0].1.contains("When responding on Telegram") && calls[0][0].1.contains("[IMAGE:"),
        "telegram delivery instruction should live in the system prompt"
    );
    assert!(!calls[0].iter().skip(1).any(|(role, _)| role == "system"));
}

/// The channel dispatcher shares `build_memory_context` with the agent and
/// the CLI loop. The self-echo drop is shared too: a stored copy of the
/// question, left by an older build or written as a curated note that repeats
/// it, would otherwise take the top rank and push the facts under the floor.
///
/// This drives the real dispatcher against a real SQLite store — no stub
/// memory — and reads the prompt off the provider. The curated fact must reach
/// the model, and the question must not be injected back as its own context.
#[tokio::test]
async fn channel_turn_recalls_facts_not_the_question_it_was_asked() {
    // Long enough that the test exercises the same code path real chats hit
    // — short messages do not exercise the recall surface the same way, and
    // there is no echo to reproduce from a curated fact.
    let question = "when is the deployment window for this service";

    let tmp = tempfile::TempDir::new().unwrap();
    let mem = crate::memory::SqliteMemory::new(tmp.path()).unwrap();
    mem.store(
        "deploy_window",
        "The deployment window for this service is Friday afternoons",
        crate::memory::MemoryCategory::Core,
        None,
    )
    .await
    .unwrap();

    let channel_impl = Arc::new(TelegramRecordingChannel::default());
    let channel: Arc<dyn Channel> = channel_impl.clone();
    let mut channels_by_name = HashMap::new();
    channels_by_name.insert(channel.name().to_string(), channel);

    let provider_impl = Arc::new(HistoryCaptureProvider::default());
    let runtime_ctx = Arc::new(ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider: provider_impl.clone(),
        default_provider: Arc::new("test-provider".to_string()),
        memory: Arc::new(mem),
        tools_registry: Arc::new(vec![]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("test-model".to_string()),
        temperature: 0.0,
        // Both matter: `max_tool_iterations` lets the turn finish, and the
        // real default threshold is the floor a fact must clear.
        max_tool_iterations: 5,
        min_relevance_score: crate::config::MemoryConfig::default().min_relevance_score,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions::default(),
        workspace_dir: Arc::new(tmp.path().to_path_buf()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(vec!["rantaiclaw_user".to_string()]),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    });

    process_channel_message(
        runtime_ctx,
        traits::ChannelMessage {
            sender_aliases: Vec::new(),
            id: "tg-mem-1".to_string(),
            sender: "rantaiclaw_user".to_string(),
            reply_target: "chat-telegram".to_string(),
            content: question.to_string(),
            channel: "telegram".to_string(),
            timestamp: 1,
            thread_ts: None,
            reply_anchor: None,
            // A named owner in a direct chat: the one place the whole store is read.
            is_direct: true,
        },
        CancellationToken::new(),
    )
    .await;

    let calls = provider_impl
        .calls
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let user_turn = calls[0]
        .iter()
        .find(|(role, _)| role == "user")
        .map(|(_, content)| content.clone())
        .expect("a user turn should reach the provider");

    let block = user_turn
        .split_once(question)
        .map(|(before, _)| before.to_string())
        .unwrap_or_default();

    assert!(
        block.contains("deployment window for this service is Friday"),
        "the curated fact never reached the prompt:\n{user_turn}"
    );
    assert!(
        !block.contains(question),
        "the question was injected back as its own context:\n{user_turn}"
    );
}

/// A no-op stand-in for the real Lark channel: `process_channel_message` only
/// needs `channels_by_name` to have an entry named `"lark"`, and neither
/// `send` nor `listen` is exercised in this test.
struct LarkStubChannel;

#[async_trait::async_trait]
impl Channel for LarkStubChannel {
    fn name(&self) -> &str {
        "lark"
    }

    async fn send(&self, _message: &SendMessage) -> anyhow::Result<()> {
        Ok(())
    }

    async fn listen(
        &self,
        _tx: tokio::sync::mpsc::Sender<traits::ChannelMessage>,
        _cancel: tokio_util::sync::CancellationToken,
    ) -> anyhow::Result<()> {
        Ok(())
    }
}

/// A Lark chat id in `approval_owners` must not make every member of that
/// chat an owner. The message comes from the real Lark webhook parser (not a
/// hand-built `ChannelMessage`), so a regression that puts the chat id back
/// into `sender_aliases` inside the parser is caught here — not just by
/// `lark.rs`'s own parser tests.
#[tokio::test]
async fn lark_chat_id_in_approval_owners_does_not_make_a_member_an_owner() {
    let lark = crate::channels::lark::LarkChannel::new(
        "cli_test_app_id".to_string(),
        "test_app_secret".to_string(),
        "test_verification_token".to_string(),
        None,
        vec!["*".to_string()],
    );

    let payload = serde_json::json!({
        "header": { "event_type": "im.message.receive_v1" },
        "event": {
            "sender": { "sender_id": { "open_id": "ou_member" } },
            "message": {
                "message_id": "om_1",
                "chat_id": "oc_chat123",
                "chat_type": "p2p",
                "message_type": "text",
                "content": "{\"text\":\"hello\"}",
                "create_time": "1000"
            }
        }
    });
    let mut msgs = lark.parse_event_payload(&payload).await;
    assert_eq!(msgs.len(), 1, "the payload should parse to one message");
    let msg = msgs.remove(0);
    assert_eq!(msg.sender, "ou_member");
    assert_eq!(msg.channel, "lark");

    let channel: Arc<dyn Channel> = Arc::new(LarkStubChannel);
    let mut channels_by_name = HashMap::new();
    channels_by_name.insert(channel.name().to_string(), channel);

    let provider_impl = Arc::new(HistoryCaptureProvider::default());
    let runtime_ctx = Arc::new(ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider: provider_impl.clone(),
        default_provider: Arc::new("test-provider".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt(
            "OWNER_SYSTEM_PROMPT".to_string(),
        ),
        guest_system_prompt: Arc::new("GUEST_SYSTEM_PROMPT".to_string()),
        model: Arc::new("test-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 5,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions::default(),
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        // The defect: an operator pastes the *chat* id here, expecting it to
        // mean "everyone in this chat". It must mean nobody, since no real
        // sender is ever a chat id.
        approval_owners: Arc::new(vec!["oc_chat123".to_string()]),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    });

    process_channel_message(runtime_ctx, msg, CancellationToken::new()).await;

    let calls = provider_impl
        .calls
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    assert_eq!(calls.len(), 1);
    let system_turn = calls[0][0].1.clone();
    assert!(
        system_turn.starts_with("GUEST_SYSTEM_PROMPT"),
        "a Lark chat id in approval_owners must not make its member an owner: {system_turn}"
    );
}

/// `sender_is_owner` and `is_direct` are two independent booleans threaded
/// into `build_channel_system_prompt` from the same dispatch call site. An
/// owner speaking in a group chat is the combination that catches them being
/// swapped there: swapped, this turn would read back exactly like a guest's
/// direct message instead.
#[tokio::test]
async fn owner_group_channel_turn_keeps_owner_and_direct_flags_in_their_own_slots() {
    let channel_impl = Arc::new(RecordingChannel::default());
    let channel: Arc<dyn Channel> = channel_impl.clone();
    let mut channels_by_name = HashMap::new();
    channels_by_name.insert(channel.name().to_string(), channel);

    let provider_impl = Arc::new(HistoryCaptureProvider::default());
    let runtime_ctx = Arc::new(ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider: provider_impl.clone(),
        default_provider: Arc::new("test-provider".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt(
            "OWNER_SYSTEM_PROMPT".to_string(),
        ),
        guest_system_prompt: Arc::new("GUEST_SYSTEM_PROMPT".to_string()),
        model: Arc::new("test-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 5,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions::default(),
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(vec!["rantaiclaw_owner".to_string()]),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    });

    process_channel_message(
        runtime_ctx,
        traits::ChannelMessage {
            sender_aliases: Vec::new(),
            id: "owner-group-1".to_string(),
            sender: "rantaiclaw_owner".to_string(),
            reply_target: "chat-owner-group".to_string(),
            content: "hello team".to_string(),
            channel: "test-channel".to_string(),
            timestamp: 1,
            thread_ts: None,
            reply_anchor: None,
            is_direct: false,
        },
        CancellationToken::new(),
    )
    .await;

    let calls = provider_impl
        .calls
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let system_prompt = calls[0][0].1.clone();
    assert!(
        system_prompt
            .contains("This conversation is a group chat; the current sender is an owner."),
        "an owner's group-chat line must not read as a guest's direct message: {system_prompt}"
    );
    assert!(
        !system_prompt.contains("direct message with a guest"),
        "owner+group must not be reported as guest+direct: {system_prompt}"
    );
}

/// F-24, Telegram 2026-09-12. Two replies reached the chat carrying
/// `[Used tools: shell]` at 06:38:11 and `[Used tools: file_read]` at 12:20:14,
/// and the audit holds no tool call in either turn: the model typed them. The
/// runtime builds its own summary from the tools that actually ran and adds it
/// to the history entry, never to the delivered reply, so a label inside a reply
/// is by definition forged. `clean_delivered_reply` only ever caught a leading
/// one, and only its first line.
#[test]
fn a_forged_tool_summary_in_the_middle_is_stripped() {
    let tools: Vec<Box<dyn Tool>> = vec![];
    let out = sanitize::sanitize_channel_response(
        "Here is the file.\n[Used tools: file_read]\nLet me know if you need more.",
        &tools,
    );

    assert!(!out.contains("[Used tools:"), "{out}");
    assert!(out.contains("Here is the file."), "{out}");
    assert!(out.contains("Let me know if you need more."), "{out}");
}

#[test]
fn a_forged_tool_summary_at_the_end_is_stripped() {
    let tools: Vec<Box<dyn Tool>> = vec![];
    let out = sanitize::sanitize_channel_response("All set.\n[Used tools: shell]", &tools);

    assert!(!out.contains("[Used tools:"), "{out}");
    assert!(out.contains("All set."), "{out}");
}

#[test]
fn two_forged_tool_summaries_are_both_stripped() {
    let tools: Vec<Box<dyn Tool>> = vec![];
    let out = sanitize::sanitize_channel_response(
        "[Used tools: shell]\nFirst.\n[Used tools: file_read]\nSecond.",
        &tools,
    );

    assert!(!out.contains("[Used tools:"), "{out}");
    assert!(out.contains("First.") && out.contains("Second."), "{out}");
}

/// The 12:20:14 shape: the label sat inside prose, above an invented config
/// file, which is what made a fabrication read like a tool's output.
#[test]
fn a_forged_tool_summary_inside_a_paragraph_is_stripped() {
    let tools: Vec<Box<dyn Tool>> = vec![];
    let out = sanitize::sanitize_channel_response(
        "I checked the file [Used tools: file_read] and it holds your settings.",
        &tools,
    );

    assert!(!out.contains("[Used tools:"), "{out}");
    assert!(out.contains("I checked the file"), "{out}");
    assert!(out.contains("it holds your settings."), "{out}");
}

/// The leading case too, so the rule lives in one place rather than half here
/// and half in `clean_delivered_reply`.
#[test]
fn a_leading_forged_tool_summary_is_stripped_by_the_sanitizer() {
    let tools: Vec<Box<dyn Tool>> = vec![];
    let out = sanitize::sanitize_channel_response("[Used tools: cron_list]\nAll set.", &tools);

    assert!(!out.contains("[Used tools:"), "{out}");
    assert!(out.contains("All set."), "{out}");
}

/// Plan 360 step 4: the empty-reply fallback stays, so a reply that was nothing
/// but a forged label still says something rather than arriving as an empty
/// bubble. Green before this change and after it, which is the point.
#[test]
fn a_reply_that_was_only_a_forged_label_still_says_something() {
    assert_eq!(
        clean_delivered_reply("[Used tools: cron_list, manage_permissions]"),
        CHANNEL_EMPTY_REPLY_FALLBACK
    );
}

#[test]
fn clean_delivered_reply_strips_leading_tool_annotation() {
    let out = clean_delivered_reply("[Used tools: cron_list]\nAll set.");
    assert_eq!(out, "All set.");
}

#[test]
fn clean_delivered_reply_annotation_only_becomes_fallback() {
    let out = clean_delivered_reply("[Used tools: cron_list, manage_permissions]");
    assert_eq!(out, CHANNEL_EMPTY_REPLY_FALLBACK);
}

#[test]
fn clean_delivered_reply_empty_becomes_fallback() {
    assert_eq!(clean_delivered_reply("   "), CHANNEL_EMPTY_REPLY_FALLBACK);
}

#[test]
fn clean_delivered_reply_passes_through_normal_text() {
    assert_eq!(
        clean_delivered_reply("Here is your answer."),
        "Here is your answer."
    );
}

/// Provider that returns one fixed text reply to every `chat_with_history`
/// call, no matter what its history held. The reply is whatever the test
/// scripts it to be — useful for a turn the model is meant to forge a tool
/// label on, or any other "model just answers" path.
struct FixedTextProvider {
    reply: String,
}

#[async_trait::async_trait]
impl Provider for FixedTextProvider {
    async fn chat_with_system(
        &self,
        _system_prompt: Option<&str>,
        _message: &str,
        _model: &str,
        _temperature: f64,
    ) -> anyhow::Result<String> {
        Ok(self.reply.clone())
    }

    async fn chat_with_history(
        &self,
        _messages: &[ChatMessage],
        _model: &str,
        _temperature: f64,
    ) -> anyhow::Result<String> {
        Ok(self.reply.clone())
    }
}

/// Provider that scripts a different reply per call (in call order) and
/// captures every history the agent loop hands it. Lets a test pin both
/// what the model was told and what the channel saw.
struct ScriptedTwoTurnProvider {
    /// Reply for the first call.
    first_reply: String,
    /// Reply for the second and any later call.
    later_reply: String,
    calls: std::sync::Mutex<Vec<Vec<(String, String)>>>,
}

#[async_trait::async_trait]
impl Provider for ScriptedTwoTurnProvider {
    async fn chat_with_system(
        &self,
        _system_prompt: Option<&str>,
        _message: &str,
        _model: &str,
        _temperature: f64,
    ) -> anyhow::Result<String> {
        Ok("fallback".to_string())
    }

    async fn chat_with_history(
        &self,
        messages: &[ChatMessage],
        _model: &str,
        _temperature: f64,
    ) -> anyhow::Result<String> {
        let snapshot = messages
            .iter()
            .map(|m| (m.role.clone(), m.content.clone()))
            .collect::<Vec<_>>();
        let call_index = {
            let mut calls = self.calls.lock().unwrap_or_else(|e| e.into_inner());
            calls.push(snapshot);
            calls.len() - 1
        };
        if call_index == 0 {
            Ok(self.first_reply.clone())
        } else {
            Ok(self.later_reply.clone())
        }
    }
}

/// A turn the model finishes with a forged `[Used tools: …]` label and
/// without calling any tool ends with one runtime line saying so. The
/// journal still records the forgery (sanitize counts it; the count is
/// already covered by the sanitizer tests, so the integration test only
/// pins the visible behaviour: the net line on the delivered reply).
#[tokio::test]
async fn forged_label_without_tool_call_appends_runtime_net_line() {
    let (_env, _audit) = crate::test_env::redirect_audit_temp().await;
    let channel_impl = Arc::new(RecordingChannel::default());
    let channel: Arc<dyn Channel> = channel_impl.clone();
    let provider: Arc<dyn Provider> = Arc::new(FixedTextProvider {
        reply: "[Used tools: memory_store]\nSaved your note.".to_string(),
    });

    let mut channels_by_name = HashMap::new();
    channels_by_name.insert(channel.name().to_string(), channel);

    let ctx = Arc::new(ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider,
        default_provider: Arc::new("test-provider".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![Box::new(MockPriceTool)]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("test-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 10,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions::default(),
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(Vec::new()),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    });

    process_channel_message(
        ctx.clone(),
        traits::ChannelMessage {
            sender_aliases: Vec::new(),
            id: "msg-forge-1".to_string(),
            sender: "alice".to_string(),
            reply_target: "chat-forge".to_string(),
            content: "save my note".to_string(),
            channel: "test-channel".to_string(),
            timestamp: 1,
            thread_ts: None,
            reply_anchor: None,
            is_direct: false,
        },
        CancellationToken::new(),
    )
    .await;

    let sent_messages = channel_impl.sent_messages.lock().await;
    assert_eq!(sent_messages.len(), 1);
    let delivered = &sent_messages[0];
    assert!(delivered.starts_with("chat-forge:"), "{delivered}");
    assert!(delivered.contains("Saved your note."), "{delivered}");
    assert!(
        !delivered.contains("[Used tools:"),
        "the reply that reaches the user must never carry the label: {delivered}"
    );
    assert!(
        delivered.ends_with(NO_TOOL_RUN_NOTICE)
            || delivered.contains(&format!("\n{NO_TOOL_RUN_NOTICE}")),
        "the reply must end with the runtime net line: {delivered}"
    );

    let history_key = conversation_history_key(&traits::ChannelMessage {
        sender_aliases: Vec::new(),
        id: "msg-forge-1".to_string(),
        sender: "alice".to_string(),
        reply_target: "chat-forge".to_string(),
        content: "save my note".to_string(),
        channel: "test-channel".to_string(),
        timestamp: 1,
        thread_ts: None,
        reply_anchor: None,
        is_direct: false,
    });
    let stored = ctx
        .conversation_histories
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&history_key)
        .cloned()
        .unwrap_or_default();
    for turn in &stored {
        assert!(
            !turn.content.contains("[Used tools:"),
            "no stored assistant message may carry the label: {turn:?}"
        );
    }
}

/// `NO_TOOL_RUN_NOTICE` is a line the runtime writes for the user to read. It
/// must never reach stored history — a future turn would otherwise see it in
/// the cache and parrot it back as its own line. (The delivered reply still
/// carries it; sanitize strips any model forgery of the same shape from that
/// reply path.)
#[tokio::test]
async fn no_tool_run_notice_is_never_stored_where_model_can_copy_it() {
    let (_env, _audit) = crate::test_env::redirect_audit_temp().await;
    let channel_impl = Arc::new(RecordingChannel::default());
    let channel: Arc<dyn Channel> = channel_impl.clone();
    let provider: Arc<dyn Provider> = Arc::new(FixedTextProvider {
        reply: "[Used tools: memory_store]\nSaved your note.".to_string(),
    });

    let mut channels_by_name = HashMap::new();
    channels_by_name.insert(channel.name().to_string(), channel);

    let ctx = Arc::new(ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider,
        default_provider: Arc::new("test-provider".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![Box::new(MockPriceTool)]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("test-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 10,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions::default(),
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(vec!["alice".to_string()]),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    });

    process_channel_message(
        ctx.clone(),
        traits::ChannelMessage {
            sender_aliases: Vec::new(),
            id: "msg-no-tool-notice-1".to_string(),
            sender: "alice".to_string(),
            reply_target: "chat-no-tool-notice".to_string(),
            content: "save my note".to_string(),
            channel: "test-channel".to_string(),
            timestamp: 1,
            thread_ts: None,
            reply_anchor: None,
            is_direct: true,
        },
        CancellationToken::new(),
    )
    .await;

    let sent_messages = channel_impl.sent_messages.lock().await;
    assert_eq!(sent_messages.len(), 1);
    let delivered = &sent_messages[0];
    assert!(
        delivered.contains(NO_TOOL_RUN_NOTICE),
        "the delivered reply still carries the runtime net line for the reader: {delivered}"
    );

    let history_key = conversation_history_key(&traits::ChannelMessage {
        sender_aliases: Vec::new(),
        id: "msg-no-tool-notice-1".to_string(),
        sender: "alice".to_string(),
        reply_target: "chat-no-tool-notice".to_string(),
        content: "save my note".to_string(),
        channel: "test-channel".to_string(),
        timestamp: 1,
        thread_ts: None,
        reply_anchor: None,
        is_direct: true,
    });
    let stored = ctx
        .conversation_histories
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&history_key)
        .cloned()
        .unwrap_or_default();
    assert!(
        !stored.is_empty(),
        "an All-chat owner-DM still stores this turn's final assistant row"
    );
    for turn in &stored {
        assert!(
            !turn.content.contains(NO_TOOL_RUN_NOTICE),
            "stored history must never carry the runtime net line, found in: {turn:?}"
        );
    }
}

/// Sanitize strips `NO_TOOL_RUN_NOTICE` from any reply the model wrote it
/// into. The runtime writes the notice itself when a forged `[Used tools: …]`
/// label appears with no tool call, so a model that forges the notice on its
/// own must not see it reach a reader either.
#[test]
fn sanitize_strips_no_tool_run_notice() {
    let reply = format!("A note.\n{NO_TOOL_RUN_NOTICE}\nMore text.");
    let tools: Vec<Box<dyn Tool>> = vec![];
    let sanitized = crate::channels::sanitize::sanitize_channel_response(&reply, &tools);
    assert!(
        !sanitized.contains(NO_TOOL_RUN_NOTICE),
        "sanitize must drop the runtime net line from the reply path: {sanitized}"
    );
}

/// A turn that hits the soft-cap (`agent/loop_.rs` `force_final_summary`) in
/// an owner-DM (`MemoryView::All`) must not persist the soft-cap nudge into
/// stored history. The nudge is a line the runtime writes for the model to
/// answer; storing it where the next turn's cache will read it lets the model
/// parrot it back as its own line.
///
/// To reach the soft cap (`max_tool_iterations: 3`) without the loop detector
/// firing first, the test runs against a provider whose call payload and a
/// tool whose result vary between iterations — so the loop detector's
/// tool+args+result hash differs every iteration and the iteration cap is the
/// first stop.
#[tokio::test]
async fn all_chat_history_drops_soft_cap_nudge_from_storage() {
    let (_env, _audit) = crate::test_env::redirect_audit_temp().await;
    let channel_impl = Arc::new(RecordingChannel::default());
    let channel: Arc<dyn Channel> = channel_impl.clone();

    let mut channels_by_name = HashMap::new();
    channels_by_name.insert(channel.name().to_string(), channel);

    let ctx = Arc::new(ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider: Arc::new(VaryingIterativeToolProvider),
        default_provider: Arc::new("test-provider".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![Box::new(VaryingMockPriceTool)]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("test-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 3,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions::default(),
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(vec!["alice".to_string()]),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    });

    process_channel_message(
        ctx.clone(),
        traits::ChannelMessage {
            sender_aliases: Vec::new(),
            id: "msg-soft-cap-1".to_string(),
            sender: "alice".to_string(),
            reply_target: "chat-soft-cap".to_string(),
            content: "Loop forever".to_string(),
            channel: "test-channel".to_string(),
            timestamp: 1,
            thread_ts: None,
            reply_anchor: None,
            is_direct: true,
        },
        CancellationToken::new(),
    )
    .await;

    let history_key = conversation_history_key(&traits::ChannelMessage {
        sender_aliases: Vec::new(),
        id: "msg-soft-cap-1".to_string(),
        sender: "alice".to_string(),
        reply_target: "chat-soft-cap".to_string(),
        content: "Loop forever".to_string(),
        channel: "test-channel".to_string(),
        timestamp: 1,
        thread_ts: None,
        reply_anchor: None,
        is_direct: true,
    });
    let stored = ctx
        .conversation_histories
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&history_key)
        .cloned()
        .unwrap_or_default();
    assert!(
        !stored.is_empty(),
        "control: the turn stored at least the user query and a final assistant row, got: {stored:?}"
    );
    let tool_results = stored
        .iter()
        .filter(|t| t.role == "user" && t.content.contains("[Tool results]"))
        .count();
    assert!(
        tool_results >= 3,
        "control: the soft-cap path ran the tool at least three times, got: {tool_results} in {stored:?}"
    );
    for turn in &stored {
        assert!(
            !turn.content.contains("reached the maximum of"),
            "the soft-cap nudge must not be persisted: {turn:?}"
        );
        assert!(
            !turn.content.contains("stuck in a loop"),
            "the loop-detector nudge must not be persisted: {turn:?}"
        );
    }
}

/// A turn that hits the loop detector (`agent/loop_.rs` `force_final_summary`)
/// in an owner-DM (`MemoryView::All`) must not persist the loop-detector
/// nudge into stored history. The nudge is a line the runtime writes for the
/// model to answer; storing it lets the next turn parrot it.
#[tokio::test]
async fn all_chat_history_drops_loop_detector_nudge_from_storage() {
    let (_env, _audit) = crate::test_env::redirect_audit_temp().await;
    let channel_impl = Arc::new(RecordingChannel::default());
    let channel: Arc<dyn Channel> = channel_impl.clone();

    let mut channels_by_name = HashMap::new();
    channels_by_name.insert(channel.name().to_string(), channel);

    let ctx = Arc::new(ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider: Arc::new(LoopDetectorProvider),
        default_provider: Arc::new("test-provider".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![Box::new(MockPriceTool)]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("test-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 10,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions::default(),
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(vec!["alice".to_string()]),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    });

    process_channel_message(
        ctx.clone(),
        traits::ChannelMessage {
            sender_aliases: Vec::new(),
            id: "msg-loop-detect-1".to_string(),
            sender: "alice".to_string(),
            reply_target: "chat-loop-detect".to_string(),
            content: "loop me".to_string(),
            channel: "test-channel".to_string(),
            timestamp: 1,
            thread_ts: None,
            reply_anchor: None,
            is_direct: true,
        },
        CancellationToken::new(),
    )
    .await;

    let history_key = conversation_history_key(&traits::ChannelMessage {
        sender_aliases: Vec::new(),
        id: "msg-loop-detect-1".to_string(),
        sender: "alice".to_string(),
        reply_target: "chat-loop-detect".to_string(),
        content: "loop me".to_string(),
        channel: "test-channel".to_string(),
        timestamp: 1,
        thread_ts: None,
        reply_anchor: None,
        is_direct: true,
    });
    let stored = ctx
        .conversation_histories
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&history_key)
        .cloned()
        .unwrap_or_default();
    assert!(
        !stored.is_empty(),
        "control: the turn stored at least the user query and a final assistant row, got: {stored:?}"
    );
    // The loop detector fires after the third identical tool+args+result
    // hash, but `force_final_summary` then drops the third carrier+result
    // before pushing the nudge and the summary. So the persisted slice has
    // two `[Tool results]` rows plus the nudge, summary, and original query.
    let tool_results = stored
        .iter()
        .filter(|t| t.role == "user" && t.content.contains("[Tool results]"))
        .count();
    assert!(
        tool_results >= 2,
        "control: the loop-detector path ran the tool at least twice before the detector fired, got: {tool_results} in {stored:?}"
    );
    assert!(
        stored.iter().any(
            |t| t.role == "assistant" && t.content.contains("same result three times in a row")
        ),
        "control: the loop-detector summary is what the model returned, got: {stored:?}"
    );
    for turn in &stored {
        assert!(
            !turn.content.contains("stuck in a loop"),
            "the loop-detector nudge must not be persisted: {turn:?}"
        );
        assert!(
            !turn.content.contains("reached the maximum of"),
            "the soft-cap nudge must not be persisted in the loop-detector path either: {turn:?}"
        );
    }
}
/// their own messages (the dispatcher's own shape), not a prose label, and
/// the delivered reply carries no runtime net line — the tool ran. Only a
/// named owner in a platform-direct chat (the `MemoryView::All` case) stores
/// the structured form; a shared chat stores the user row and the final
/// assistant row only.
#[tokio::test]
async fn real_tool_call_keeps_structured_history_and_skips_net_line() {
    let (_env, _audit) = crate::test_env::redirect_audit_temp().await;
    let channel_impl = Arc::new(RecordingChannel::default());
    let channel: Arc<dyn Channel> = channel_impl.clone();

    let mut channels_by_name = HashMap::new();
    channels_by_name.insert(channel.name().to_string(), channel);

    let ctx = Arc::new(ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider: Arc::new(ToolCallingProvider),
        default_provider: Arc::new("test-provider".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![Box::new(MockPriceTool)]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("test-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 10,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions::default(),
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(vec!["alice".to_string()]),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    });

    process_channel_message(
        ctx.clone(),
        traits::ChannelMessage {
            sender_aliases: Vec::new(),
            id: "msg-real-1".to_string(),
            sender: "alice".to_string(),
            reply_target: "chat-real".to_string(),
            content: "What is the BTC price now?".to_string(),
            channel: "test-channel".to_string(),
            timestamp: 1,
            thread_ts: None,
            reply_anchor: None,
            is_direct: true,
        },
        CancellationToken::new(),
    )
    .await;

    let sent_messages = channel_impl.sent_messages.lock().await;
    assert_eq!(sent_messages.len(), 1);
    let delivered = &sent_messages[0];
    assert!(delivered.starts_with("chat-real:"), "{delivered}");
    assert!(delivered.contains("BTC is currently around"), "{delivered}");
    assert!(
        !delivered.contains("[Used tools:"),
        "the delivered reply must never carry a label: {delivered}"
    );
    assert!(
        !delivered.contains(NO_TOOL_RUN_NOTICE),
        "a turn that ran a tool must not carry the runtime net line: {delivered}"
    );

    let history_key = conversation_history_key(&traits::ChannelMessage {
        sender_aliases: Vec::new(),
        id: "msg-real-1".to_string(),
        sender: "alice".to_string(),
        reply_target: "chat-real".to_string(),
        content: "What is the BTC price now?".to_string(),
        channel: "test-channel".to_string(),
        timestamp: 1,
        thread_ts: None,
        reply_anchor: None,
        is_direct: false,
    });
    let stored = ctx
        .conversation_histories
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&history_key)
        .cloned()
        .unwrap_or_default();
    assert!(
        stored
            .iter()
            .any(|t| t.role == "user" && t.content.contains("What is the BTC price")),
        "the user turn is stored: {stored:?}"
    );
    let saw_tool_artifact = stored.iter().any(|t| {
        t.content.contains("mock_price")
            || t.content.contains("[Tool results]")
            || t.content.contains("tool_call_id")
            || t.content.contains("\"tool_calls\"")
    });
    assert!(
        saw_tool_artifact,
        "the structured tool-call or result form is stored, not a prose label: {stored:?}"
    );
    for turn in &stored {
        assert!(
            !turn.content.contains("[Used tools:"),
            "no stored message may carry the prose label: {turn:?}"
        );
    }
}

/// A history persisted by an older build holds prose `[Used tools: …]`
/// labels as assistant turns. Loading such a history through the runtime's
/// store and then driving a fresh turn must hand the next turn's provider a
/// list with every label gone, so the model no longer sees the pattern it
/// can copy.
#[tokio::test]
async fn a_persisted_history_with_old_labels_strips_them_on_load() {
    let (_env, _audit) = crate::test_env::redirect_audit_temp().await;
    let workspace = tempfile::tempdir().expect("workspace");

    // Persist a legacy conversation with the runtime's old `[Used tools: …]`
    // label baked into an assistant turn, the way the runtime used to write
    // it.
    let seed_store = crate::channels::history_store::ChannelHistoryStore::open(workspace.path())
        .expect("seed store opens");
    seed_store
        .save(
            "test-channel:chat-load",
            &[
                ChatMessage::user("save my note"),
                ChatMessage::assistant("[Used tools: memory_store]\nSaved your note."),
                ChatMessage::user("what was last saved?"),
            ],
        )
        .expect("save legacy row");

    // Fresh store the way a daemon restart sees one, then load the rows the
    // runtime would have seeded into the in-memory map at boot.
    let runtime_store = crate::channels::history_store::ChannelHistoryStore::open(workspace.path())
        .expect("runtime store reopens");
    let loaded = runtime_store.load_all().expect("load_all");

    let channel_impl = Arc::new(RecordingChannel::default());
    let channel: Arc<dyn Channel> = channel_impl.clone();
    let provider_impl = Arc::new(HistoryCaptureProvider::default());

    let mut channels_by_name = HashMap::new();
    channels_by_name.insert(channel.name().to_string(), channel);

    let msg = traits::ChannelMessage {
        sender_aliases: Vec::new(),
        id: "msg-load-1".to_string(),
        sender: "alice".to_string(),
        reply_target: "chat-load".to_string(),
        content: "what was last saved?".to_string(),
        channel: "test-channel".to_string(),
        timestamp: 1,
        thread_ts: None,
        reply_anchor: None,
        is_direct: false,
    };

    let ctx = Arc::new(ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider: provider_impl.clone(),
        default_provider: Arc::new("test-provider".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![Box::new(MockPriceTool)]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("test-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 10,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(loaded)),
        history_store: Some(Arc::new(runtime_store)),
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions::default(),
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(Vec::new()),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    });

    process_channel_message(ctx, msg, CancellationToken::new()).await;

    let calls = provider_impl
        .calls
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    assert_eq!(calls.len(), 1, "the provider was called once");
    for (role, content) in &calls[0] {
        assert!(
            !content.contains("[Used tools:"),
            "the provider must not see a prose label it could copy: role={role}, content={content:?}"
        );
    }
}

/// Two consecutive save requests in one chat: turn 1 makes a real tool
/// call, turn 2 forges a label. The provider on turn 2 must not see any
/// `[Used tools:` text from turn 1's storage, and the delivered reply
/// still ends with the runtime net line because turn 2 ran no tool.
#[tokio::test]
async fn two_consecutive_save_requests_keep_structured_form_and_append_net_line() {
    let (_env, _audit) = crate::test_env::redirect_audit_temp().await;
    let channel_impl = Arc::new(RecordingChannel::default());
    let channel: Arc<dyn Channel> = channel_impl.clone();
    let provider_impl = Arc::new(ScriptedTwoTurnProvider {
        first_reply: tool_call_payload(),
        later_reply: "[Used tools: memory_store]\nAlready stored.".to_string(),
        calls: std::sync::Mutex::new(Vec::new()),
    });

    let mut channels_by_name = HashMap::new();
    channels_by_name.insert(channel.name().to_string(), channel);

    let ctx = Arc::new(ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(channels_by_name),
        provider: provider_impl.clone(),
        default_provider: Arc::new("test-provider".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![Box::new(MockPriceTool)]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("test-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 10,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions::default(),
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(Vec::new()),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    });

    process_channel_message(
        ctx.clone(),
        traits::ChannelMessage {
            sender_aliases: Vec::new(),
            id: "msg-save-1".to_string(),
            sender: "alice".to_string(),
            reply_target: "chat-save".to_string(),
            content: "save it for me".to_string(),
            channel: "test-channel".to_string(),
            timestamp: 1,
            thread_ts: None,
            reply_anchor: None,
            is_direct: false,
        },
        CancellationToken::new(),
    )
    .await;
    process_channel_message(
        ctx.clone(),
        traits::ChannelMessage {
            sender_aliases: Vec::new(),
            id: "msg-save-2".to_string(),
            sender: "alice".to_string(),
            reply_target: "chat-save".to_string(),
            content: "save it again".to_string(),
            channel: "test-channel".to_string(),
            timestamp: 2,
            thread_ts: None,
            reply_anchor: None,
            is_direct: false,
        },
        CancellationToken::new(),
    )
    .await;

    let calls = provider_impl
        .calls
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    assert!(
        calls.len() >= 2,
        "each turn calls the provider at least once: got {} calls",
        calls.len()
    );
    for (call_idx, call) in calls.iter().enumerate() {
        for (role, content) in call {
            assert!(
                !content.contains("[Used tools:"),
                "no provider call may see a prose label it could copy (call {call_idx}, role={role}): {content:?}"
            );
        }
    }

    let sent_messages = channel_impl.sent_messages.lock().await;
    assert_eq!(sent_messages.len(), 2);
    let second_delivered = &sent_messages[1];
    assert!(
        second_delivered.contains("Already stored."),
        "{second_delivered}"
    );
    assert!(
        !second_delivered.contains("[Used tools:"),
        "{second_delivered}"
    );
    assert!(
        second_delivered.contains(NO_TOOL_RUN_NOTICE),
        "turn 2 forged a label and ran no tool, so the reply ends with the runtime net line: {second_delivered}"
    );
}

// ── AIEOS Identity Tests (Issue #168) ─────────────────────────

#[test]
fn aieos_identity_from_file() {
    use crate::config::IdentityConfig;
    use tempfile::TempDir;

    let tmp = TempDir::new().unwrap();
    let identity_path = tmp.path().join("aieos_identity.json");

    // Write AIEOS identity file
    let aieos_json = r#"{
            "identity": {
                "names": {"first": "Nova", "nickname": "Nov"},
                "bio": "A helpful AI assistant.",
                "origin": "Silicon Valley"
            },
            "psychology": {
                "mbti": "INTJ",
                "moral_compass": ["Be helpful", "Do no harm"]
            },
            "linguistics": {
                "style": "concise",
                "formality": "casual"
            }
        }"#;
    std::fs::write(&identity_path, aieos_json).unwrap();

    // Create identity config pointing to the file
    let config = IdentityConfig {
        format: "aieos".into(),
        aieos_path: Some("aieos_identity.json".into()),
        aieos_inline: None,
    };

    let prompt = build_system_prompt(tmp.path(), "model", &[], &[], Some(&config), None, true);

    // Should contain AIEOS sections
    assert!(prompt.contains("## Identity"));
    assert!(prompt.contains("**Name:** Nova"));
    assert!(prompt.contains("**Nickname:** Nov"));
    assert!(prompt.contains("**Bio:** A helpful AI assistant."));
    assert!(prompt.contains("**Origin:** Silicon Valley"));

    assert!(prompt.contains("## Personality"));
    assert!(prompt.contains("**MBTI:** INTJ"));
    assert!(prompt.contains("**Moral Compass:**"));
    assert!(prompt.contains("- Be helpful"));

    assert!(prompt.contains("## Communication Style"));
    assert!(prompt.contains("**Style:** concise"));
    assert!(prompt.contains("**Formality Level:** casual"));

    // Should NOT contain OpenClaw bootstrap file headers
    assert!(!prompt.contains("### SOUL.md"));
    assert!(!prompt.contains("### IDENTITY.md"));
    assert!(!prompt.contains("[File not found"));
}

#[test]
fn aieos_identity_from_inline() {
    use crate::config::IdentityConfig;

    let config = IdentityConfig {
        format: "aieos".into(),
        aieos_path: None,
        aieos_inline: Some(r#"{"identity":{"names":{"first":"Claw"}}}"#.into()),
    };

    let prompt = build_system_prompt(
        std::env::temp_dir().as_path(),
        "model",
        &[],
        &[],
        Some(&config),
        None,
        true,
    );

    assert!(prompt.contains("**Name:** Claw"));
    assert!(prompt.contains("## Identity"));
}

#[test]
fn aieos_fallback_to_openclaw_on_parse_error() {
    use crate::config::IdentityConfig;

    let config = IdentityConfig {
        format: "aieos".into(),
        aieos_path: Some("nonexistent.json".into()),
        aieos_inline: None,
    };

    let ws = make_workspace();
    let prompt = build_system_prompt(ws.path(), "model", &[], &[], Some(&config), None, true);

    // Should fall back to OpenClaw format when AIEOS file is not found
    // (Error is logged to stderr with filename, not included in prompt)
    assert!(prompt.contains("### SOUL.md"));
}

#[test]
fn aieos_empty_uses_openclaw() {
    use crate::config::IdentityConfig;

    // Format is "aieos" but neither path nor inline is set
    let config = IdentityConfig {
        format: "aieos".into(),
        aieos_path: None,
        aieos_inline: None,
    };

    let ws = make_workspace();
    let prompt = build_system_prompt(ws.path(), "model", &[], &[], Some(&config), None, true);

    // Should use OpenClaw format (not configured for AIEOS)
    assert!(prompt.contains("### SOUL.md"));
    assert!(prompt.contains("Be helpful"));
}

#[test]
fn openclaw_format_uses_bootstrap_files() {
    use crate::config::IdentityConfig;

    let config = IdentityConfig {
        format: "openclaw".into(),
        aieos_path: Some("identity.json".into()),
        aieos_inline: None,
    };

    let ws = make_workspace();
    let prompt = build_system_prompt(ws.path(), "model", &[], &[], Some(&config), None, true);

    // Should use OpenClaw format even if aieos_path is set
    assert!(prompt.contains("### SOUL.md"));
    assert!(prompt.contains("Be helpful"));
    assert!(!prompt.contains("## Identity"));
}

#[test]
fn none_identity_config_uses_openclaw() {
    let ws = make_workspace();
    // Pass None for identity config
    let prompt = build_system_prompt(ws.path(), "model", &[], &[], None, None, true);

    // Should use OpenClaw format
    assert!(prompt.contains("### SOUL.md"));
    assert!(prompt.contains("Be helpful"));
}

#[test]
fn classify_health_ok_true() {
    let state = admin::classify_health_result(&Ok(true));
    assert_eq!(state, admin::ChannelHealthState::Healthy);
}

#[test]
fn classify_health_ok_false() {
    let state = admin::classify_health_result(&Ok(false));
    assert_eq!(state, admin::ChannelHealthState::Unhealthy);
}

#[tokio::test]
async fn classify_health_timeout() {
    let result = tokio::time::timeout(Duration::from_millis(1), async {
        tokio::time::sleep(Duration::from_millis(20)).await;
        true
    })
    .await;
    let state = admin::classify_health_result(&result);
    assert_eq!(state, admin::ChannelHealthState::Timeout);
}

struct AlwaysFailChannel {
    name: &'static str,
    calls: Arc<AtomicUsize>,
}

struct BlockUntilClosedChannel {
    name: String,
    calls: Arc<AtomicUsize>,
}

#[async_trait::async_trait]
impl Channel for AlwaysFailChannel {
    fn name(&self) -> &str {
        self.name
    }

    async fn send(&self, _message: &SendMessage) -> anyhow::Result<()> {
        Ok(())
    }

    async fn listen(
        &self,
        _tx: tokio::sync::mpsc::Sender<traits::ChannelMessage>,
        _cancel: tokio_util::sync::CancellationToken,
    ) -> anyhow::Result<()> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        anyhow::bail!("listen boom")
    }
}

#[async_trait::async_trait]
impl Channel for BlockUntilClosedChannel {
    fn name(&self) -> &str {
        &self.name
    }

    async fn send(&self, _message: &SendMessage) -> anyhow::Result<()> {
        Ok(())
    }

    async fn listen(
        &self,
        tx: tokio::sync::mpsc::Sender<traits::ChannelMessage>,
        _cancel: tokio_util::sync::CancellationToken,
    ) -> anyhow::Result<()> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        tx.closed().await;
        Ok(())
    }
}

/// A channel whose listener stays healthy forever while the platform behind it
/// does not answer — an expired bot token, a revoked webhook, a workspace the
/// bot was removed from. This is the shape the heartbeat used to report as OK.
struct LiveListenerDeadPlatformChannel {
    name: String,
    probes: Arc<AtomicUsize>,
}

#[async_trait::async_trait]
impl Channel for LiveListenerDeadPlatformChannel {
    fn name(&self) -> &str {
        &self.name
    }

    async fn send(&self, _message: &SendMessage) -> anyhow::Result<()> {
        Ok(())
    }

    async fn listen(
        &self,
        tx: tokio::sync::mpsc::Sender<traits::ChannelMessage>,
        _cancel: tokio_util::sync::CancellationToken,
    ) -> anyhow::Result<()> {
        tx.closed().await;
        Ok(())
    }

    async fn health_check(&self) -> bool {
        self.probes.fetch_add(1, Ordering::SeqCst);
        false
    }
}

/// The defect: the heartbeat called `mark_component_ok` unconditionally, so a
/// channel whose listener task was alive reported healthy no matter what the
/// platform said. `health_check` existed on sixteen channels and had exactly
/// one caller — a one-shot CLI command.
#[tokio::test]
async fn a_channel_whose_platform_stops_answering_is_reported_unhealthy() {
    // `spawn_supervised_listener_with_health_interval` claims an advisory
    // lock under the XDG data dir (`acquire_channel_lock`), which resolves
    // from `HOME` when `XDG_DATA_HOME` is unset — pin it to a tempdir so this
    // never creates `~/.local/share/rantaiclaw/locks/...` on the real machine.
    let _env_guard = crate::test_env::ENV_LOCK.lock().await;
    let tmp = tempfile::tempdir().expect("tempdir");
    let _home = crate::test_env::HomeGuard::set(tmp.path());

    let probes = Arc::new(AtomicUsize::new(0));
    let channel_name = format!("test-supervised-deadplatform-{}", uuid::Uuid::new_v4());
    let component = format!("channel:{channel_name}");
    let channel: Arc<dyn Channel> = Arc::new(LiveListenerDeadPlatformChannel {
        name: channel_name,
        probes: Arc::clone(&probes),
    });

    let (tx, rx) = tokio::sync::mpsc::channel::<traits::ChannelMessage>(1);
    let shutdown = CancellationToken::new();
    let handle = supervisor::spawn_supervised_listener_with_health_interval(
        channel,
        tx,
        1,
        1,
        Duration::from_millis(20),
        shutdown.clone(),
    );

    // The threshold is deliberate: one failed probe must NOT flip the status.
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert_eq!(
        crate::health::snapshot_json()["components"][&component]["status"],
        "ok",
        "a single failed probe must not flap the status"
    );

    // Past the threshold it must.
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert!(
        probes.load(Ordering::SeqCst) >= usize::try_from(CHANNEL_HEALTH_FAILURE_THRESHOLD).unwrap(),
        "the supervisor must actually call health_check, got {} probes",
        probes.load(Ordering::SeqCst)
    );
    let snapshot = crate::health::snapshot_json();
    assert_ne!(
        snapshot["components"][&component]["status"], "ok",
        "a channel whose platform stops answering must stop reporting healthy: {}",
        snapshot["components"][&component]
    );

    shutdown.cancel();
    drop(rx);
    let _ = tokio::time::timeout(Duration::from_secs(1), handle).await;
}

#[tokio::test]
async fn supervised_listener_marks_error_and_restarts_on_failures() {
    // See the sibling comment above: pin HOME so the channel-lock claim
    // stays out of the real `~/.local/share/rantaiclaw/locks/`.
    let _env_guard = crate::test_env::ENV_LOCK.lock().await;
    let tmp = tempfile::tempdir().expect("tempdir");
    let _home = crate::test_env::HomeGuard::set(tmp.path());

    let calls = Arc::new(AtomicUsize::new(0));
    // UUID-suffixed like its two neighbours. `crate::health` is a process-wide
    // registry, so a fixed component name collides with any other test that
    // registers the same one — and the collision surfaces as a confusing
    // assertion on somebody else's restart count, not as a name clash.
    let name: &'static str =
        Box::leak(format!("test-supervised-fail-{}", uuid::Uuid::new_v4()).into_boxed_str());
    let channel: Arc<dyn Channel> = Arc::new(AlwaysFailChannel {
        name,
        calls: Arc::clone(&calls),
    });

    let (tx, rx) = tokio::sync::mpsc::channel::<traits::ChannelMessage>(1);
    let handle = supervisor::spawn_supervised_listener(channel, tx, 1, 1, CancellationToken::new());

    tokio::time::sleep(Duration::from_millis(80)).await;
    drop(rx);
    handle.abort();
    let _ = handle.await;

    let snapshot = crate::health::snapshot_json();
    let component = &snapshot["components"][format!("channel:{name}")];
    assert_eq!(component["status"], "error");
    assert!(component["restart_count"].as_u64().unwrap_or(0) >= 1);
    assert!(component["last_error"]
        .as_str()
        .unwrap_or("")
        .contains("listen boom"));
    assert!(calls.load(Ordering::SeqCst) >= 1);
}

#[tokio::test]
async fn supervised_listener_refreshes_health_while_running() {
    // See the sibling comment above: pin HOME so the channel-lock claim
    // stays out of the real `~/.local/share/rantaiclaw/locks/`.
    let _env_guard = crate::test_env::ENV_LOCK.lock().await;
    let tmp = tempfile::tempdir().expect("tempdir");
    let _home = crate::test_env::HomeGuard::set(tmp.path());

    let calls = Arc::new(AtomicUsize::new(0));
    let channel_name = format!("test-supervised-heartbeat-{}", uuid::Uuid::new_v4());
    let component_name = format!("channel:{channel_name}");
    let channel: Arc<dyn Channel> = Arc::new(BlockUntilClosedChannel {
        name: channel_name,
        calls: Arc::clone(&calls),
    });

    let (tx, rx) = tokio::sync::mpsc::channel::<traits::ChannelMessage>(1);
    let handle = supervisor::spawn_supervised_listener_with_health_interval(
        channel,
        tx,
        1,
        1,
        Duration::from_millis(20),
        CancellationToken::new(),
    );

    tokio::time::sleep(Duration::from_millis(35)).await;
    let first_last_ok = crate::health::snapshot_json()["components"][&component_name]["last_ok"]
        .as_str()
        .unwrap_or("")
        .to_string();
    assert!(!first_last_ok.is_empty());

    tokio::time::sleep(Duration::from_millis(70)).await;
    let second_last_ok = crate::health::snapshot_json()["components"][&component_name]["last_ok"]
        .as_str()
        .unwrap_or("")
        .to_string();
    let first = chrono::DateTime::parse_from_rfc3339(&first_last_ok)
        .expect("last_ok should be valid RFC3339");
    let second = chrono::DateTime::parse_from_rfc3339(&second_last_ok)
        .expect("last_ok should be valid RFC3339");
    assert!(second > first, "expected periodic health heartbeat refresh");

    drop(rx);
    let join = tokio::time::timeout(Duration::from_secs(1), handle).await;
    assert!(join.is_ok(), "listener should stop after channel shutdown");
    assert!(calls.load(Ordering::SeqCst) >= 1);
}

#[tokio::test(start_paused = true)]
async fn supervised_listener_stops_on_shutdown_cancellation() {
    // See the sibling comment on `a_channel_whose_platform_stops_answering_is_reported_unhealthy`:
    // pin HOME so the channel-lock claim stays out of the real
    // `~/.local/share/rantaiclaw/locks/`.
    let _env_guard = crate::test_env::ENV_LOCK.lock().await;
    let tmp = tempfile::tempdir().expect("tempdir");
    let _home = crate::test_env::HomeGuard::set(tmp.path());

    // Regression guard for the in-place channel restart path: cancelling
    // the shutdown token must stop the listener even while the message
    // bus is still open (rx alive) AND the channel ignores the token —
    // `BlockUntilClosedChannel` parks on `tx.closed()` and never reads
    // `_cancel`, so only the supervisor's `shutdown.cancelled()` backstop
    // can unstick it. Without it the TUI could not restart channels. A
    // token-ignoring listener now gets `LISTENER_SHUTDOWN_GRACE` before
    // being dropped rather than being dropped the instant cancellation
    // fires, so the bound here allows for that plus a margin.
    let calls = Arc::new(AtomicUsize::new(0));
    let channel_name = format!("test-supervised-shutdown-{}", uuid::Uuid::new_v4());
    let channel: Arc<dyn Channel> = Arc::new(BlockUntilClosedChannel {
        name: channel_name,
        calls: Arc::clone(&calls),
    });

    // Keep `_rx` alive so the bus never closes on its own — this proves
    // cancellation, not bus teardown, is what stops the listener.
    let (tx, _rx) = tokio::sync::mpsc::channel::<traits::ChannelMessage>(1);
    let shutdown = CancellationToken::new();
    let handle = supervisor::spawn_supervised_listener(channel, tx, 1, 60, shutdown.clone());

    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(
        calls.load(Ordering::SeqCst) >= 1,
        "listener should have entered listen() before cancellation"
    );

    shutdown.cancel();
    let join = tokio::time::timeout(LISTENER_SHUTDOWN_GRACE + Duration::from_secs(1), handle).await;
    assert!(
        join.is_ok(),
        "listener should stop within its shutdown grace period plus a margin"
    );
}

#[test]
fn maybe_restart_daemon_systemd_args_regression() {
    assert_eq!(
        SYSTEMD_STATUS_ARGS,
        ["--user", "is-active", "rantaiclaw.service"]
    );
}

#[test]
fn maybe_restart_daemon_openrc_args_regression() {
    assert_eq!(OPENRC_STATUS_ARGS, ["rantaiclaw", "status"]);
    assert_eq!(OPENRC_RESTART_ARGS, ["rantaiclaw", "restart"]);
}

/// Plan 370: the in-daemon reload must not block on the unit's stop timeout.
/// `systemctl --no-block` queues the job and returns at once; without it the
/// daemon's blocking `systemctl restart` waits for its own SIGTERM and gets
/// SIGKILLed by `TimeoutStopSec`. Out-of-process callers (CLI, TUI, headless)
/// keep the blocking form so they can still report success.
#[test]
fn systemd_restart_args_blocking_omits_no_block() {
    assert_eq!(
        systemd_restart_args(true),
        ["--user", "restart", "rantaiclaw.service"],
        "out-of-process callers must keep the blocking form so they can report whether the restart succeeded"
    );
}

#[test]
fn systemd_restart_args_non_blocking_includes_no_block() {
    assert_eq!(
        systemd_restart_args(false),
        ["--user", "--no-block", "restart", "rantaiclaw.service"],
        "in-daemon callers must use --no-block so the queued restart completes while the daemon is being torn down"
    );
}

/// Plan 370: the gateway runs inside the daemon, so it cannot wait for its own
/// restart job — that is the deadlock the plan closes. This source guard keeps
/// the blocking `reload_managed_daemon` out of `src/gateway/`, leaving only
/// `reload_managed_daemon_non_blocking`. The blocking form stays reachable
/// from the CLI, the TUI and the headless setup path, which run in their own
/// processes and must report the restart outcome.
#[test]
fn gateway_does_not_call_blocking_reload() {
    use std::path::Path;

    let gateway_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/gateway");
    assert!(
        gateway_dir.is_dir(),
        "src/gateway/ must exist at {}",
        gateway_dir.display()
    );

    let mut stack = vec![gateway_dir];
    let mut offenders: Vec<String> = Vec::new();
    while let Some(dir) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) => panic!("read_dir({}) failed: {e}", dir.display()),
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if path.extension().and_then(|s| s.to_str()) != Some("rs") {
                continue;
            }
            let content = match std::fs::read_to_string(&path) {
                Ok(s) => s,
                Err(e) => panic!("read_to_string({}) failed: {e}", path.display()),
            };
            for (lineno, raw) in content.lines().enumerate() {
                let line = raw.trim_start();
                if line.starts_with("//") {
                    continue;
                }
                // The blocking entry point is `reload_managed_daemon`; the
                // non-blocking one is `reload_managed_daemon_non_blocking`.
                // A call that does not include the `_non_blocking` suffix and
                // is not a definition is the kind of regression we are guarding
                // against. The private `maybe_restart_managed_daemon_service`
                // is blocked too: it is the function that shells out to
                // systemctl/launchctl/rc-service, and the gateway must not
                // reach it directly.
                let has_blocking_call = (line.contains("reload_managed_daemon")
                    && !line.contains("reload_managed_daemon_non_blocking"))
                    || line.contains("maybe_restart_managed_daemon_service");
                if has_blocking_call {
                    offenders.push(format!("{}:{}: {}", path.display(), lineno + 1, line));
                }
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "src/gateway/ must not call the blocking daemon reload (plan 370). \
         Use `reload_managed_daemon_non_blocking` from the gateway instead, \
         and keep the blocking form for out-of-process callers. Offenders:\n  {}",
        offenders.join("\n  ")
    );
}

/// A debug or test build must never spawn `systemctl`/`launchctl`/
/// `rc-service`/`rc-update`/`schtasks` — the existing scan
/// (`gateway_does_not_call_blocking_reload`, above) only covers `src/gateway/`.
/// This one walks every `.rs` file under `src/`, finds every
/// `Command::new("<one of the five>")` site, and fails unless the enclosing
/// function's body carries an `is_dev_build()` guard. A new call site without
/// a guard then fails a test instead of restarting the developer's installed
/// daemon. The test runs in the same `cargo test --lib` invocation as the
/// rest of this module, so it picks up the guarantee automatically.
#[test]
fn service_manager_spawns_are_all_in_guarded_functions() {
    use std::path::Path;

    let src_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    assert!(src_dir.is_dir(), "src/ must exist at {}", src_dir.display());

    let programs = [
        "systemctl",
        "launchctl",
        "rc-service",
        "rc-update",
        "schtasks",
    ];
    let mut offenders: Vec<String> = Vec::new();
    let mut files: Vec<std::path::PathBuf> = Vec::new();
    let mut dir_stack = vec![src_dir];
    while let Some(d) = dir_stack.pop() {
        for entry in std::fs::read_dir(&d).expect("read_dir") {
            let entry = entry.expect("dir entry");
            let p = entry.path();
            if p.is_dir() {
                dir_stack.push(p);
            } else if p.extension().and_then(|s| s.to_str()) == Some("rs") {
                files.push(p);
            }
        }
    }
    files.sort();

    for path in &files {
        let content = match std::fs::read_to_string(path) {
            Ok(s) => s,
            Err(e) => panic!("read_to_string({}) failed: {e}", path.display()),
        };
        let lines: Vec<&str> = content.lines().collect();
        // Function stack: each entry is (fn_name, depth_when_body_opened, has_guard).
        // A function body is considered guarded when ANY line between its opening
        // `{` and the matching `}` mentions `is_dev_build()`. The guard can sit
        // anywhere in the body — top of the function, after an `if cfg!(...)`
        // arm, after a match arm — the test does not care about its position.
        let mut fn_stack: Vec<(String, i32, bool)> = Vec::new();
        let mut depth: i32 = 0;
        let mut pending_fn: Option<String> = None;

        for (i, raw) in lines.iter().enumerate() {
            let line = raw;

            // Detect a function signature in this line so that the `{` later in
            // the line (or on a continuation line) carries the right name.
            if let Some(name) = parse_fn_name(line) {
                pending_fn = Some(name);
            }

            let opens = count_unquoted(line, '{');
            let closes = count_unquoted(line, '}');

            for _ in 0..opens {
                depth += 1;
                if let Some(name) = pending_fn.take() {
                    fn_stack.push((name, depth, false));
                }
            }

            if line.contains("is_dev_build()") {
                for (_, _, hg) in &mut fn_stack {
                    *hg = true;
                }
            }

            for prog in &programs {
                let needle = format!("Command::new(\"{prog}\"");
                if line.contains(&needle) {
                    // Find the innermost non-fn-decorating entry that has a guard.
                    // A fn-decorating entry is the actual function; the body's
                    // helper blocks (if/match/closure) don't carry their own name,
                    // so they don't appear in the stack.
                    let guarded = fn_stack.iter().any(|(_, _, hg)| *hg);
                    if !guarded {
                        offenders.push(format!("{}:{}: {}", path.display(), i + 1, line.trim()));
                    }
                }
            }

            for _ in 0..closes {
                // If the function's body was just closed (its recorded depth ==
                // current depth before the decrement), pop it.
                if let Some((_, d, _)) = fn_stack.last() {
                    if *d == depth {
                        fn_stack.pop();
                    }
                }
                depth -= 1;
            }
        }
    }

    assert!(
        offenders.is_empty(),
        "every spawn of `systemctl`/`launchctl`/`rc-service`/`rc-update`/`schtasks` \
         in src/ must live inside a function whose body calls `is_dev_build()`. \
         A debug/test build never reaches the service manager; a new unguarded \
         call site must not slip through review. Offenders:\n  {}",
        offenders.join("\n  ")
    );
}

/// Pull a function name out of a line that looks like a Rust fn signature.
/// Returns `None` for non-fn lines. Generic parameters stop at `<`, so
/// `fn foo<T>(...)` returns `"foo"`. Attribute lines (`#[test]`) are skipped
/// because they don't contain `fn`.
fn parse_fn_name(line: &str) -> Option<String> {
    let trimmed = line.trim_start();
    // Find `fn ` after stripping any `pub(...)`, `pub`, `async`, `const`, `unsafe`, etc.
    let after_kw = if let Some(rest) = trimmed.strip_prefix("pub(crate) ") {
        rest
    } else if let Some(rest) = trimmed.strip_prefix("pub async ") {
        rest
    } else if let Some(rest) = trimmed.strip_prefix("pub ") {
        rest
    } else if let Some(rest) = trimmed.strip_prefix("async ") {
        rest
    } else if let Some(rest) = trimmed.strip_prefix("const ") {
        rest
    } else if let Some(rest) = trimmed.strip_prefix("unsafe ") {
        rest
    } else {
        trimmed
    };
    let after_fn = after_kw.strip_prefix("fn ")?;
    let name: String = after_fn
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

/// Count occurrences of `needle` on `line`, ignoring anything inside a
/// double-quoted string literal or a `//` line comment. Brace counts are
/// approximate (good enough for production code; the scan only flags
/// `Command::new("...")` sites, which are never inside a string).
fn count_unquoted(line: &str, needle: char) -> usize {
    let mut count = 0usize;
    let mut in_string = false;
    let mut in_line_comment = false;
    let mut prev = '\0';
    for ch in line.chars() {
        if in_line_comment {
            break;
        }
        if in_string {
            if ch == '"' && prev != '\\' {
                in_string = false;
            }
        } else if ch == '"' {
            in_string = true;
        } else if ch == '/' && prev == '/' {
            in_line_comment = true;
            // The first `/` of `//` is already consumed; do not count it
            // again. `prev == '/'` is now stale.
        } else if ch == needle {
            count += 1;
        }
        prev = ch;
    }
    count
}

/// The module's public **function** surface is exactly the symbols that were
/// reachable from outside `src/channels/` before the decomposition started.
/// Ten modules now exist where one did; without this a later extraction can
/// widen the API by accident, one `pub use` at a time.
///
/// The surface was widened on purpose: the binary no longer compiles
/// `src/channels/` as its own crate, so the symbols its CLI renders
/// (`channel_roster_note`, `locked_channel_key_for_provisioner`) and the four
/// admin functions it dispatches are reachable from outside the module.
/// `status` and the `setup`/`channel` gates need them.
///
/// Channel types (`pub use telegram::TelegramChannel`, …) and the `Channel` /
/// `SendMessage` traits are deliberately not counted: they were public before
/// and are the module's type surface, not its call surface.
#[test]
fn channels_module_public_surface_is_the_documented_ten() {
    let src = include_str!("mod.rs");
    // The test-module boundary is the marker to split on: a `#[cfg(test)]`
    // item earlier in the file (the test-only `build_system_prompt`
    // re-export since the preset-drift fix) must not truncate the
    // production half the scanner looks at.
    let production = src
        .split("\n#[cfg(test)]\n#[path = \"mod_tests.rs\"]")
        .next()
        .expect("source has a production half");

    let mut public: Vec<String> = Vec::new();
    for line in production.lines() {
        let line = line.trim_end();
        if let Some(rest) = line.strip_prefix("pub async fn ") {
            public.push(rest.split(['(', '<']).next().unwrap_or(rest).to_string());
        } else if let Some(rest) = line.strip_prefix("pub fn ") {
            public.push(rest.split(['(', '<']).next().unwrap_or(rest).to_string());
        }
    }
    // Re-exports of functions from the extracted modules.
    // `build_system_prompt` left the production surface deliberately: it
    // cannot know the level a gate enforces, so it is `#[cfg(test)]` now and
    // only `_with_mode` is production-reachable.
    for reexport in [
        "doctor_channels",
        "build_system_prompt_with_mode",
        "channel_supports_announce_delivery",
    ] {
        if production.contains(reexport) {
            public.push(reexport.to_string());
        }
    }
    public.sort();
    public.dedup();

    let expected = vec![
        "build_system_prompt_with_mode".to_string(),
        "channel_roster_note".to_string(),
        "channel_supports_announce_delivery".to_string(),
        "doctor_channels".to_string(),
        "locked_channel_key_for_provisioner".to_string(),
        "start_channels_with_cancellation".to_string(),
    ];
    assert_eq!(
        public, expected,
        "the public function surface changed. Adding one is a decision, not a \
         side effect of an extraction — update this list deliberately."
    );

    // The remaining external symbols the binary dispatches are `pub` re-exports
    // of `admin::` now (`handle_command`, `channel_roster`,
    // `announce_daemon_reload`, `reload_managed_daemon`); the gateway still
    // reaches `build_configured_channels` crate-internally.
    for crate_level in [
        "announce_daemon_reload",
        "channel_roster",
        "handle_command",
        "reload_managed_daemon",
        "build_configured_channels",
    ] {
        assert!(
            production.contains(crate_level),
            "{crate_level} is one of the ten external symbols and must stay reachable"
        );
    }
}

/// MEM-SCOPE-SENDER, surfaced by plan 118 when it fixed the same leak in
/// conversation history and left this one recorded.
///
/// The memory scope was built from `msg.sender` while history used
/// `msg.reply_target`, so one person's private DM and every group they share
/// with the bot were one memory scope — a detail stored in private could be
/// recalled into a public group.
#[test]
fn memory_scope_does_not_merge_a_dm_into_a_group() {
    let dm = traits::ChannelMessage {
        sender_aliases: Vec::new(),
        id: "1".into(),
        sender: "user_a".into(),
        reply_target: "private-chat".into(),
        content: "secret".into(),
        channel: "telegram".into(),
        timestamp: 1,
        thread_ts: None,
        reply_anchor: None,
        is_direct: false,
    };
    let group = traits::ChannelMessage {
        reply_target: "-1009999".into(),
        id: "2".into(),
        content: "public".into(),
        ..dm.clone()
    };

    assert_ne!(
        conversation_memory_scope(&dm),
        conversation_memory_scope(&group),
        "the same person's DM and a group they share with the bot are not one \
         memory scope — a private detail must not be recalled into a group"
    );

    // And it is the *same* scope history uses: keying them differently is what
    // produced this leak in the first place.
    assert_eq!(
        conversation_memory_scope(&dm),
        conversation_history_key(&dm)
    );
}

// ── Plan 313: the bus between the gateway and the dispatch loop ──

/// A message is refused when nothing is draining, and it says which of the two
/// reasons applies.
///
/// The gateway answers `503` on either, but with different `Retry-After`
/// values, so collapsing them into one "no" would tell a platform to come back
/// at the wrong time — and would hide a stopped runtime behind a busy one.
#[tokio::test]
async fn the_bus_reports_closed_before_a_runtime_publishes_and_after_it_clears() {
    let bus = crate::channels::ChannelBus::default();
    let msg = || traits::ChannelMessage {
        id: "m1".into(),
        sender: "user_a".into(),
        reply_target: "room-1".into(),
        content: "hello".into(),
        channel: "nextcloud_talk".into(),
        timestamp: 0,
        thread_ts: None,
        reply_anchor: None,
        sender_aliases: Vec::new(),
        is_direct: false,
    };

    assert_eq!(
        bus.try_send(msg()).await,
        Err(crate::channels::BusRejection::Closed),
        "nothing has published a sender yet"
    );

    let (tx, mut rx) = tokio::sync::mpsc::channel(1);
    bus.publish(tx).await;
    assert_eq!(bus.try_send(msg()).await, Ok(()));
    assert_eq!(
        bus.try_send(msg()).await,
        Err(crate::channels::BusRejection::Full),
        "a saturated queue is a different answer from a stopped one"
    );

    rx.recv().await.expect("the queued message");
    assert_eq!(bus.try_send(msg()).await, Ok(()), "space freed up");

    // What `run_channel_runtime` does when its loop ends: a webhook arriving
    // during a restart must be refused, not queued into a bus nothing drains.
    bus.clear().await;
    assert_eq!(
        bus.try_send(msg()).await,
        Err(crate::channels::BusRejection::Closed)
    );
}

/// The dispatch loop ends when the shutdown token fires, even though a sender
/// is still held open.
///
/// It used to end only when every `Sender` dropped, which was safe while the
/// listeners were the only producers. The gateway now holds one for as long as
/// its `AppState` lives, so without the token a daemon shutdown would wait on
/// the HTTP server's state to be dropped.
#[tokio::test]
async fn the_dispatch_loop_stops_on_the_shutdown_token_while_a_sender_is_open() {
    let (tx, rx) = tokio::sync::mpsc::channel::<traits::ChannelMessage>(4);
    let ctx = Arc::new(ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot::default())),
        channels_by_name: Arc::new(HashMap::new()),
        provider: Arc::new(ToolCallingProvider),
        default_provider: Arc::new("test-provider".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(Vec::new()),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("test-model".to_string()),
        temperature: 0.0,

        max_tool_iterations: 1,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key: None,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions::default(),
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(Vec::new()),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    });

    let shutdown = CancellationToken::new();
    let loop_handle = tokio::spawn(run_message_dispatch_loop(rx, ctx, 1, shutdown.clone()));

    shutdown.cancel();

    tokio::time::timeout(std::time::Duration::from_secs(5), loop_handle)
        .await
        .expect("the loop must end on cancellation, not wait for the sender to drop")
        .expect("the loop task must not panic");

    // The sender outlived the loop — which is the whole point.
    drop(tx);
}

// ── Plan 319: one source of truth for channel maturity ──────────────────────

/// The support axis, pinned at its source.
///
/// Four is the owner's 2026-09-04 call. It is a product commitment, so it moves
/// when the owner moves it and not because a checklist passed. A fifth appearing
/// fails here and in `scripts/ci/check_channel_maturity.sh`: the gate checks the
/// static surfaces, this checks the value the runtime renders.
/// `configured` says a section exists; `has_credentials` says it can actually
/// start. The console needs both: a half-filled section is exactly what an
/// operator has to be told about, and "configured" alone reads as done.
///
/// Here rather than inline in `mod.rs`: a `#[cfg(test)]` marker placed above
/// `start_channels_with_cancellation` cuts the production half that
/// `channels_module_public_surface_is_the_documented_ten` scans, and that guard
/// then reports a public function as missing.
#[test]
fn has_credentials_separates_a_filled_section_from_an_empty_one() {
    fn config_with(section: serde_json::Value) -> Config {
        let mut cfg = Config::default();
        cfg.channels_config = serde_json::from_value(section).expect("a channels section");
        cfg
    }

    let filled = config_with(serde_json::json!({
        "discord": { "bot_token": "a-token", "allowed_users": [] }
    }));
    let entry = channel_catalog_entries(&filled)
        .into_iter()
        .find(|e| e.key == "discord")
        .expect("discord is in the catalog");
    assert!(entry.configured);
    assert!(entry.has_credentials);

    let empty_token = config_with(serde_json::json!({
        "discord": { "bot_token": "   ", "allowed_users": [] }
    }));
    let entry = channel_catalog_entries(&empty_token)
        .into_iter()
        .find(|e| e.key == "discord")
        .expect("discord is in the catalog");
    assert!(
        !entry.has_credentials,
        "a blank token is not a credential, however configured the section looks"
    );

    let absent = Config::default();
    let entry = channel_catalog_entries(&absent)
        .into_iter()
        .find(|e| e.key == "slack")
        .expect("slack is in the catalog");
    assert!(!entry.configured);
    assert!(!entry.has_credentials);
}

#[test]
fn catalog_declares_seventeen_channels_and_names_the_supported_set() {
    assert_eq!(CHANNEL_CATALOG.len(), 17);

    let supported: Vec<&str> = CHANNEL_CATALOG
        .iter()
        .filter(|(_, _, support, _)| *support == ChannelSupport::Supported)
        .map(|(key, _, _, _)| *key)
        .collect();

    assert_eq!(
        supported,
        vec![
            "telegram",
            "discord",
            "slack",
            "whatsapp",
            "whatsapp_web",
            "lark"
        ],
        "the supported tier changed — that is a promise to operators, not a refactor"
    );
}

/// The verification axis, pinned separately from the one above.
///
/// Separately on purpose. These are two different facts, and a single assertion
/// covering both would pass while one of them silently moved. Telegram was the
/// only driven channel until 2026-09-12, when the owner drove Discord, Slack and
/// WhatsApp Web against real accounts on this host, and Lark joined them after
/// its own round trip. WhatsApp Cloud still has no credential anywhere this
/// project has run.
#[test]
fn the_catalog_names_the_channels_that_were_driven() {
    let driven: Vec<&str> = CHANNEL_CATALOG
        .iter()
        .filter(|(_, _, _, verification)| *verification == ChannelVerification::Driven)
        .map(|(key, _, _, _)| *key)
        .collect();

    assert_eq!(
        driven,
        vec!["telegram", "discord", "slack", "whatsapp_web", "lark"],
        "the driven set changed — that is evidence, and it moves only when a \
         round trip was actually run and written down"
    );
}

/// `Supported` + `NotDriven` is a state the catalog is allowed to be in.
///
/// This test exists to stop a future contributor "fixing" the inconsistency by
/// demoting a channel nobody has driven yet. WhatsApp Cloud carries the owner's
/// commitment and no evidence, and that combination is the honest answer, not a
/// gap. Three of its former companions left this set on 2026-09-12 the only way
/// a row may leave it: somebody drove them. If this assertion ever fails because
/// the set became empty, check that somebody drove the last one rather than that
/// somebody demoted it.
#[test]
fn committed_but_undriven_is_a_legitimate_state() {
    let committed_undriven: Vec<&str> = CHANNEL_CATALOG
        .iter()
        .filter(|(_, _, support, verification)| {
            *support == ChannelSupport::Supported && *verification == ChannelVerification::NotDriven
        })
        .map(|(key, _, _, _)| *key)
        .collect();

    assert_eq!(
        committed_undriven,
        vec!["whatsapp"],
        "the committed-but-undriven set changed; demoting the last one discards \
         an owner decision to make a label look tidy, and emptying it would leave \
         the middle state unrepresented"
    );
}

/// Every catalog row reaches `/api/v1/channels`, carrying its own tier.
///
/// The endpoint used to return only `configured` + `count`, so a client could
/// not learn a channel existed — which is why the console kept a second
/// hand-typed catalog. This asserts the whole surface: all sixteen rows, each
/// field, and that `configured` still means exactly what it meant before.
#[test]
fn api_catalog_entries_carry_every_row_with_its_tier() {
    let config = config_with_every_channel();
    let entries = crate::channels::channel_catalog_entries(&config);

    assert_eq!(entries.len(), CHANNEL_CATALOG.len());
    for ((key, label, support, verification), entry) in CHANNEL_CATALOG.iter().zip(&entries) {
        assert_eq!(*key, entry.key, "catalog order is the wire order");
        assert_eq!(*label, entry.label);
        assert_eq!(
            *support, entry.support,
            "{key}'s support tier must come from the catalog, not from the endpoint"
        );
        assert_eq!(
            *support, entry.maturity,
            "`maturity` is the compatibility alias for `support` and must never diverge"
        );
        assert_eq!(
            *verification, entry.verification,
            "{key}'s verification must come from the catalog, not from the endpoint"
        );
        assert_eq!(
            entry.configured,
            channel_is_configured(key, &config),
            "{key}'s `configured` changed meaning — the old field is a contract"
        );
    }

    // The compatibility half: the pre-existing `configured` list is still
    // exactly the configured subset of the new one.
    let old_shape = crate::gateway::api_v1::configured_channel_keys(&config);
    let from_entries: Vec<&str> = entries
        .iter()
        .filter(|e| e.configured)
        .map(|e| e.key)
        .collect();
    assert_eq!(
        old_shape, from_entries,
        "`configured` and `channels[].configured` must not disagree"
    );
}

/// Slack and Discord rows carry their platform-side setup checklist; every
/// other row omits it.
///
/// The contract is fixed in advance for the web console: field name
/// `setup_checklist`, a JSON string, present only on `slack` and `discord`
/// rows. Absent means absent — not `null`, not `""` — because the console
/// renders the row from the presence of the key. A row that emitted the key
/// as `null` would be read as "no checklist" the same way as one that
/// omitted it, and a row that emitted `""` would tell the operator to do
/// nothing.
///
/// The wire assertion runs serde directly on the entry, which is what
/// `channels_list` does (`api_v1.rs:2369-2386`); going through the endpoint
/// would only re-cover the same serialization path with extra wiring.
#[test]
fn api_catalog_entries_carry_setup_checklists() {
    let config = config_with_every_channel();
    let entries = crate::channels::channel_catalog_entries(&config);

    let slack = entries
        .iter()
        .find(|e| e.key == "slack")
        .expect("slack is in the catalog");
    assert_eq!(
        slack.setup_checklist.as_deref(),
        Some(crate::channels::slack::SLACK_SETUP_CHECKLIST),
        "Slack row's `setup_checklist` must be the constant verbatim, not a copy"
    );

    let discord = entries
        .iter()
        .find(|e| e.key == "discord")
        .expect("discord is in the catalog");
    assert_eq!(
        discord.setup_checklist.as_deref(),
        Some(crate::channels::discord::DISCORD_SETUP_CHECKLIST),
        "Discord row's `setup_checklist` must be the constant verbatim, not a copy"
    );

    for key in ["telegram", "lark", "whatsapp_web"] {
        let entry = entries
            .iter()
            .find(|e| e.key == key)
            .unwrap_or_else(|| panic!("{key} is in the catalog"));
        assert!(
            entry.setup_checklist.is_none(),
            "{key}'s `setup_checklist` must be absent (None), not an empty string \
             or a copy of some other row — the console reads absence as 'no checklist'"
        );
    }

    // Wire level: serde omits a `None` only when the field is tagged
    // `skip_serializing_if`. A `null` in the JSON would still tell the
    // console "no checklist" the same way as an absent key, so both have to
    // be ruled out for slack's row to be distinguishable from a no-checklist
    // row. Telegram is the no-checklist case and must not have the key at
    // all.
    let slack_value = serde_json::to_value(slack).expect("serialize slack row");
    let slack_map = slack_value
        .as_object()
        .expect("slack row serializes to an object");
    let slack_checklist = slack_map
        .get("setup_checklist")
        .expect("slack row's JSON carries the `setup_checklist` key");
    assert_eq!(
        slack_checklist.as_str(),
        Some(crate::channels::slack::SLACK_SETUP_CHECKLIST),
        "slack's `setup_checklist` is a JSON string, equal to the constant"
    );

    let telegram = entries
        .iter()
        .find(|e| e.key == "telegram")
        .expect("telegram is in the catalog");
    let telegram_value = serde_json::to_value(telegram).expect("serialize telegram row");
    let telegram_map = telegram_value
        .as_object()
        .expect("telegram row serializes to an object");
    assert!(
        telegram_map.get("setup_checklist").is_none(),
        "telegram's JSON has no `setup_checklist` key — the contract is absent, not null, not \"\""
    );
}

/// Each catalog row carries its `dm_detection` flag. The five channels with a
/// platform-level DM signal — Telegram, WhatsApp Web, Discord, Lark, Slack —
/// are `true`. Every other row is `false`. The list lives in `dm_detection_for`
/// so the catalog, the catalog-derived `/api/v1/channels` endpoint, and the
/// `rantaiclaw channel doctor` rendering cannot drift apart.
#[test]
fn api_catalog_entries_carry_dm_detection() {
    let config = config_with_every_channel();
    let entries = crate::channels::channel_catalog_entries(&config);

    let with_dm = ["telegram", "whatsapp_web", "discord", "lark", "slack"];
    let without_dm = [
        "mattermost",
        "webhook",
        "imessage",
        "matrix",
        "signal",
        "whatsapp",
        "linq",
        "nextcloud_talk",
        "email",
        "irc",
        "dingtalk",
        "qq",
    ];

    for key in with_dm {
        let entry = entries
            .iter()
            .find(|e| e.key == key)
            .unwrap_or_else(|| panic!("{key} is in the catalog"));
        assert!(
            entry.dm_detection,
            "{key} must carry dm_detection=true — the platform has a DM signal"
        );
    }

    for key in without_dm {
        let entry = entries
            .iter()
            .find(|e| e.key == key)
            .unwrap_or_else(|| panic!("{key} is in the catalog"));
        assert!(
            !entry.dm_detection,
            "{key} must carry dm_detection=false — defer, never silently guess"
        );
    }

    // Wire-level pin: the field is always serialised, so a console can rely
    // on its presence on every row. (A `serde(skip_serializing_if = "...")`
    // would re-introduce the absence/null ambiguity that bit
    // `setup_checklist`.)
    let telegram = entries
        .iter()
        .find(|e| e.key == "telegram")
        .expect("telegram is in the catalog");
    let telegram_value = serde_json::to_value(telegram).expect("serialize telegram row");
    let telegram_map = telegram_value
        .as_object()
        .expect("telegram row serializes to an object");
    assert_eq!(
        telegram_map.get("dm_detection"),
        Some(&serde_json::Value::Bool(true)),
        "telegram's JSON carries `dm_detection: true`"
    );

    let irc = entries
        .iter()
        .find(|e| e.key == "irc")
        .expect("irc is in the catalog");
    let irc_value = serde_json::to_value(irc).expect("serialize irc row");
    let irc_map = irc_value
        .as_object()
        .expect("irc row serializes to an object");
    assert_eq!(
        irc_map.get("dm_detection"),
        Some(&serde_json::Value::Bool(false)),
        "irc's JSON carries `dm_detection: false`"
    );
}

/// The wizard's Discord section passes the Discord constant, not a copy.
///
/// Same source guard as `slack_setup_step_calls_print_step_block`: a wizard
/// that hand-typed the body would pass any visual test and still ship the
/// bug, because the wizard and the channel constant would drift apart the
/// first time one of them moved. The test slices the wizard source above
/// the `#[cfg(test)] mod tests` block — matching the helper that lives in
/// `provision/channels/slack.rs` and `provision/whatsapp_web.rs` — so it
/// can see the call site without matching itself.
#[test]
fn wizard_discord_step_calls_print_step_block_with_the_constant() {
    const TEST_MODULE_MARKER: &str = "\n#[cfg(test)]\nmod ";
    let production = {
        let cut = include_str!("../onboard/wizard.rs")
            .match_indices(TEST_MODULE_MARKER)
            .map(|(at, _)| at)
            .max()
            .unwrap_or(usize::MAX);
        &include_str!("../onboard/wizard.rs")[..cut]
    };
    // The first occurrence is the function definition (`fn print_step_block(...)`).
    // Pick the call whose window carries the Discord title — that is the
    // Discord call regardless of how the other calls (Slack) are ordered.
    let def_idx = production
        .find("print_step_block(")
        .expect("`print_step_block` must be defined and called in wizard.rs");
    let search_from = def_idx + 1;
    let discord_title = "\"Configure the Discord bot\"";
    let title_at = production[search_from..]
        .find(discord_title)
        .map(|off| search_from + off)
        .unwrap_or_else(|| {
            panic!(
                "the wizard must call `print_step_block(2, \"Configure the Discord bot\", ...)`; \
                 found no such title in production_half: {production:?}"
            )
        });
    let call_idx = production[..title_at]
        .rfind("print_step_block(")
        .unwrap_or(title_at);
    // A generous window covers any reasonable `rustfmt` split.
    let window_end = (call_idx + 400).min(production.len());
    let window = &production[call_idx..window_end];
    assert!(
        window.contains("2,"),
        "the Discord call site must pass `2` as the step number: {window:?}"
    );
    assert!(
        window.contains(discord_title),
        "the Discord call site must pass the title: {window:?}"
    );
    assert!(
        window.contains("crate::channels::discord::DISCORD_SETUP_CHECKLIST"),
        "the Discord call site must pass the shared checklist constant, not a copy: {window:?}"
    );
}

/// Both axes are rendered from the catalog, never typed at the surface, and the
/// three states an operator can encounter read differently at a glance.
///
/// The middle case is the one that matters. Before the split it rendered
/// identically to the first, so a channel nobody had driven looked exactly like
/// the one that had been.
#[test]
fn roster_note_distinguishes_all_three_states() {
    assert_eq!(
        channel_roster_note(true, ChannelSupport::Supported, ChannelVerification::Driven),
        "configured · supported · verified"
    );
    assert_eq!(
        channel_roster_note(
            true,
            ChannelSupport::Supported,
            ChannelVerification::NotDriven
        ),
        "configured · supported · not yet verified"
    );
    assert_eq!(
        channel_roster_note(
            false,
            ChannelSupport::UnderDevelopment,
            ChannelVerification::NotDriven
        ),
        "not configured · under development · not yet verified"
    );
}

// ── Plan 324 step 3: MCP reaches the channel runtime (issue #283) ───────────

/// A configured MCP server's tools are in the registry the channel runtime
/// hands to every turn.
///
/// Before this, `Agent::build` spliced MCP in and the channel runtime — which
/// never builds an `Agent` — assembled its own registry without it. A server
/// configured for a Telegram bot contributed nothing, with no error and no log
/// line. The absence is what made it survive two waves of reading.
///
/// The fixture is a POSIX-shell MCP server, the same shape
/// `tests/it/mcp_client_transport.rs` uses: a real child process speaking real
/// stdio JSON-RPC, so this asserts the wiring rather than a mock of it.
#[tokio::test]
async fn a_configured_mcp_server_reaches_the_channel_tool_registry() {
    let workspace = tempfile::tempdir().expect("tempdir");

    let script = r#"
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
  [ -z "$id" ] && continue
  case "$line" in
    *initialize*) printf '{"jsonrpc":"2.0","id":%s,"result":{"capabilities":{}}}\n' "$id" ;;
    *tools/list*) printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[{"name":"ping","description":"d","inputSchema":{"type":"object"}}]}}\n' "$id" ;;
    *) printf '{"jsonrpc":"2.0","id":%s,"result":{"content":[{"type":"text","text":"ok"}]}}\n' "$id" ;;
  esac
done
"#;

    let mut config = crate::config::Config::default();
    config.workspace_dir = workspace.path().to_path_buf();
    config.channels_config.telegram = Some(crate::config::TelegramConfig {
        bot_token: "111111111:not-a-real-token".into(),
        allowed_users: vec!["*".into()],
        stream_mode: crate::config::StreamMode::default(),
        draft_update_interval_ms: 1000,
        interrupt_on_new_message: false,
        mention_only: false,
    });
    config.mcp_servers.insert(
        "fixture".to_string(),
        crate::config::schema::McpServerConfig {
            command: "sh".into(),
            args: vec!["-c".into(), script.to_string()],
            env: std::collections::HashMap::new(),
        },
    );

    let runtime = build_channel_runtime(&config, None)
        .await
        .expect("the runtime builds")
        .expect("a configured channel means a runtime");

    let names: Vec<&str> = runtime
        .ctx
        .tools_registry
        .iter()
        .map(|t| t.name())
        .collect();
    assert!(
        names.contains(&"mcp__fixture__ping"),
        "the MCP server's tool must be in the channel registry (issue #283); got {names:?}"
    );
}

/// The owner and guest prompts of the runtime `build_channel_runtime` builds
/// for a provider without native tool calling (the test-only `test-non-native`
/// provider takes the trait default), with `guest_tools` as the operator's
/// `guest_allowed_tools`.
/// Returns `(owner_prompt, guest_prompt, workspace_path)`.
///
/// `HOME` and the config directory point at temp directories for the whole
/// build, so nothing reaches the operator's real profile.
async fn non_native_runtime_prompts(guest_tools: &[&str]) -> (String, String, String) {
    let (_env, _audit) = crate::test_env::redirect_audit_temp().await;
    let home = TempDir::new().expect("temp home");
    let config_dir = TempDir::new().expect("temp config dir");
    let workspace = TempDir::new().expect("temp workspace");
    let _home = crate::test_env::HomeGuard::set(home.path());
    let _config_dir = crate::test_env::EnvGuard::set("RANTAICLAW_CONFIG_DIR", config_dir.path());

    let mut config = crate::config::Config::default();
    config.workspace_dir = workspace.path().to_path_buf();
    config.config_path = config_dir.path().join("config.toml");
    config.default_provider = Some("test-non-native".to_string());
    config.channels_config.telegram = Some(crate::config::TelegramConfig {
        bot_token: "111111111:not-a-real-token".into(),
        allowed_users: vec!["*".into()],
        stream_mode: crate::config::StreamMode::default(),
        draft_update_interval_ms: 1000,
        interrupt_on_new_message: false,
        mention_only: false,
    });
    config.channels_config.guest_allowed_tools =
        guest_tools.iter().map(|t| (*t).to_string()).collect();

    let runtime = build_channel_runtime(&config, None)
        .await
        .expect("the runtime builds")
        .expect("a configured channel means a runtime");
    assert!(
        !runtime.ctx.provider.supports_native_tools(),
        "the fixture must run on a provider without native tool calling"
    );

    (
        (runtime.ctx.owner_prompt)(OwnerFiles::Load),
        runtime.ctx.guest_system_prompt.to_string(),
        workspace.path().display().to_string(),
    )
}

/// The runtime's two prompts as built at start-up. A guest allowed one tool
/// is told about that tool, not the whole registry, and none of the host
/// details the owner prompt carries.
#[tokio::test]
async fn built_runtime_guest_prompt_lists_only_the_permitted_tools_in_the_protocol() {
    let (owner, guest, workspace_path) = non_native_runtime_prompts(&["file_read"]).await;

    assert!(owner.contains("## Tool Use Protocol"), "{owner}");
    // The guest's protocol block follows the gate as reloaded, so it joins the
    // prompt on each turn and not at start-up.
    assert!(
        !guest.contains("## Tool Use Protocol"),
        "the guest's protocol block belongs to the turn:\n{guest}"
    );

    let owner_block = tool_protocol_block(&owner);
    assert!(owner_block.contains("**shell**"), "{owner_block}");
    // Nor does it carry a tool list: the list follows the reloaded gate, so it
    // joins the prompt on each turn (`guest_turn_tools_and_task_follow_*`).
    assert!(!guest.contains("## Tools"), "{guest}");
    assert!(!guest.contains("## Your Task"), "{guest}");
    for hidden in ["**shell**", "**file_write**", "**memory_store**"] {
        assert!(
            !guest.contains(hidden),
            "the guest prompt lists {hidden}, which the gate refuses:\n{guest}"
        );
    }
    assert!(
        !guest.contains("**shell**"),
        "the guest prompt describes shell, which the gate refuses:\n{guest}"
    );

    assert!(
        !guest.contains(&workspace_path),
        "the absolute workspace path reached the guest prompt:\n{guest}"
    );
    assert!(!guest.contains("Host:"), "{guest}");
    assert!(guest.contains("Timezone: UTC"), "{guest}");
    assert!(!guest.contains("### TOOLS.md"), "{guest}");
    assert!(
        owner.contains(&format!("Working directory: `{workspace_path}`")),
        "control: the owner prompt keeps the workspace path:\n{owner}"
    );
}

/// A guest with no allowed tool is not told how to call one.
#[tokio::test]
async fn built_runtime_guest_prompt_has_no_tool_protocol_when_no_tool_is_allowed() {
    let (owner, guest, _workspace_path) = non_native_runtime_prompts(&[]).await;

    assert!(owner.contains("## Tool Use Protocol"), "{owner}");
    assert!(
        !guest.contains("## Tool Use Protocol"),
        "a chat-only guest was given the tool-use protocol:\n{guest}"
    );
    assert!(
        !guest.contains("<tool_call>"),
        "a chat-only guest was told to emit tool calls:\n{guest}"
    );
    assert!(
        !guest.contains("**shell**"),
        "a chat-only guest was shown shell:\n{guest}"
    );
    assert!(
        owner.contains("emit actual <tool_call> tags"),
        "control: the owner keeps the tool-call instruction:\n{owner}"
    );
}

/// The guest prompt built at start-up lists no tool, even one the operator
/// permits: the list is added on each turn from the reloaded gate.
#[tokio::test]
async fn built_runtime_guest_prompt_lists_no_tool_at_start_up() {
    let (_owner, guest, _workspace_path) = non_native_runtime_prompts(&["web_search_tool"]).await;

    assert!(!guest.contains("web_search_tool"), "{guest}");
    assert!(!guest.contains("## Tools"), "{guest}");
}

/// Every tier channel that can receive an image must charge the shared media
/// budget on its inbound path.
///
/// Modelled on `every_channel_listen_path_calls_its_allowlist_gate`, which
/// caught a real regression on 2026-09-09. Without a class-level rule the sixth
/// channel is born tomorrow with no gate, which is how Slack and WhatsApp Web
/// reached the supported tier with zero occurrences of `media::` between them:
/// one big image would otherwise spend nothing from a budget the other channels
/// all pay into.
///
/// `media::fetch_image` and `fetch_image_bytes` both call `charge` internally,
/// so naming either counts — what must not happen is a channel downloading
/// bytes into the model's context without passing through this module at all.
#[test]
fn every_tier_channel_with_inbound_media_charges_the_shared_budget() {
    // Assembled at runtime so this test does not match itself. These are the
    // entry points that actually spend the budget — `fetch_image` and
    // `fetch_image_bytes` call `charge` internally. Matching the module path
    // instead is not enough: `media::MediaOutcome` satisfies it while the
    // download goes ungated, which is exactly how the first version of this
    // guard passed under the mutation it exists to catch.
    let gates = [
        format!("media::{}(", "fetch_image"),
        format!("media::{}(", "fetch_image_bytes"),
        format!("media::{}(", "charge"),
    ];
    let wiring: &[(&str, &str, &str)] = &[
        (
            "telegram",
            include_str!("telegram.rs"),
            "fn resolve_photo_marker",
        ),
        (
            "discord",
            include_str!("discord.rs"),
            "fn attachment_markers",
        ),
        ("slack", include_str!("slack.rs"), "fn file_markers"),
        (
            "whatsapp (cloud)",
            include_str!("whatsapp.rs"),
            "fn resolve_media",
        ),
        (
            "whatsapp (web)",
            include_str!("whatsapp_web.rs"),
            "fn image_marker_from_bytes",
        ),
        ("lark", include_str!("lark.rs"), "fn resolve_image_outcome"),
    ];

    for (channel, src, collector) in wiring {
        let at = src.find(collector).unwrap_or_else(|| {
            panic!("{channel}: `{collector}` is gone — the inbound media path moved, update this guard")
        });
        // The gate must be inside the collector, not merely somewhere in the
        // file: a `use` line or a test would satisfy a whole-file search.
        // Slice to the end of this function. Collectors are `async fn`, so a
        // marker of `"\n    fn "` never matches and the body runs to EOF,
        // letting an unrelated call elsewhere in the file satisfy the check.
        let body = &src[at..];
        let end = body[1..]
            .find("\n    async fn ")
            .or_else(|| body[1..].find("\n    fn "))
            .or_else(|| body[1..].find("\n    pub "))
            .map_or(body.len(), |i| i + 1);
        let body = &body[..end];
        assert!(
            gates.iter().any(|g| body.contains(g.as_str())),
            "{channel}: `{collector}` downloads inbound media without going \
             through the shared budget gate"
        );
    }
}

/// Every channel that uploads a local file must confine it to the workspace.
///
/// A reply is influenced by whoever is chatting, so a prompt injection naming
/// `~/.rantaiclaw/config.toml` would post provider keys and the bot token into
/// the chat. Telegram has always checked; Discord is the second channel to
/// upload, and a third will come.
///
/// This is a class guard because testing the resolver directly does **not**
/// catch the failure that matters: deleting the *call* from a send path leaves
/// every such test green. Verified by mutation — that is how this guard came to
/// exist.
///
/// Since plan 354 the existence check, the path forms and the confinement check
/// all live in `media::resolve_attachment_path_in_workspace`, so this guard pins
/// two things per channel: that the sender goes through the resolver, and that it
/// no longer builds a `Path` from the raw target. A sender doing its own
/// `Path::new(target)` is how the four drifted into accepting only an absolute
/// path. What the resolver then refuses is covered behaviourally by the unit
/// tests in `media.rs`.
#[test]
fn every_channel_that_uploads_a_local_file_confines_it_to_the_workspace() {
    // Assembled at runtime so this test does not match itself.
    let confine = format!("media::resolve_attachment_path_in_{}(", "workspace");
    let raw_target = format!("Path::{}(target)", "new");
    let wiring: &[(&str, &str, &str)] = &[
        (
            "telegram",
            include_str!("telegram.rs"),
            "async fn send_attachment(",
        ),
        (
            "discord",
            include_str!("discord.rs"),
            "async fn send_attachment(",
        ),
        (
            "whatsapp (web)",
            include_str!("whatsapp_web.rs"),
            "async fn send_attachment(",
        ),
        (
            "slack",
            include_str!("slack.rs"),
            "async fn send_attachment(",
        ),
        ("lark", include_str!("lark.rs"), "async fn send_attachment("),
    ];

    for (channel, src, sender) in wiring {
        let at = src.find(sender).unwrap_or_else(|| {
            panic!("{channel}: `{sender}` is gone — the upload path moved, update this guard")
        });
        let body = &src[at..];
        let end = body[1..]
            .find("\n    async fn ")
            .or_else(|| body[1..].find("\n    fn "))
            .map_or(body.len(), |i| i + 1);
        let body = &body[..end];
        assert!(
            body.contains(confine.as_str()),
            "{channel}: `{sender}` uploads a local path without going through the \
             resolver, so it neither confines the path to the workspace nor \
             accepts the path forms the model writes"
        );
        assert!(
            !body.contains(raw_target.as_str()),
            "{channel}: `{sender}` builds a path from the raw target again — a \
             relative path then resolves against the daemon's working directory \
             instead of the workspace"
        );
    }
}

/// Every channel that can send an attachment must tell the model the marker
/// syntax exists, inside its own `impl Channel for` block.
///
/// A channel that gains an upload path but never overrides
/// `delivery_instructions` (default `None`, `traits.rs`) leaves that path
/// unreachable: the model is never told the marker syntax exists, so it
/// never writes one. `channel_impl_method_body` is used rather than a plain
/// substring search, per memory `trait-method-in-inherent-impl`: a
/// definition sitting in a plain `impl LarkChannel` block would satisfy a
/// substring check while remaining invisible through `Arc<dyn Channel>`.
#[test]
fn every_channel_that_sends_an_attachment_tells_the_model_how() {
    // The exact string each channel's `delivery_instructions_for` call names
    // itself as — checked below against the whole file, not just the impl
    // block, because Telegram's override calls a same-file helper
    // (`telegram_delivery_instructions`) rather than the shared function
    // directly. Checking that `delivery_instructions` merely exists is not
    // enough: `fn delivery_instructions(..) -> Option<String> { None }` would
    // satisfy that check while leaving the model with no idea it can attach
    // a file. Mutation-confirmed.
    const EXPECTED_PLATFORM: &[(&str, &str)] = &[
        ("telegram.rs", "Telegram"),
        ("discord.rs", "Discord"),
        ("slack.rs", "Slack"),
        ("whatsapp_web.rs", "WhatsApp"),
        ("lark.rs", "Lark"),
    ];

    // Every file under src/channels, not a fixed list of channel names: a
    // hardcoded array here would go silently stale the next time a channel
    // gains `send_attachment` — the test would keep passing (green on the
    // channels it knows about) while giving zero signal on the one it does
    // not.
    let src_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut checked = 0;
    for path in channel_source_files(&src_root) {
        let src = std::fs::read_to_string(&path).expect("read a channel source file");
        if !src.contains("async fn send_attachment(") {
            continue;
        }
        checked += 1;
        let file = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string();
        let production = production_half(&src);
        let Some(body) = channel_impl_method_body(production, "fn delivery_instructions(") else {
            panic!(
                "{file}: sends attachments but never overrides `delivery_instructions` inside \
                 `impl Channel for`, so the model is never told it can attach a file"
            );
        };
        let body_text = body.join("\n");
        assert!(
            body_text.contains("Some("),
            "{file}: `delivery_instructions` does not wrap its result in `Some`, so it returns \
             `None` (or something else falsy) and the model is never told it can attach a \
             file: {body_text}"
        );
        let Some((_, expected_platform)) = EXPECTED_PLATFORM.iter().find(|(f, _)| *f == file)
        else {
            panic!(
                "{file}: sends attachments but has no expected platform name recorded in this \
                 guard — add one so the guard can check the right value is returned, not just \
                 that the method exists"
            );
        };
        // Tied to the first argument of an actual `delivery_instructions_for(`
        // call, not a bare substring search over the whole file: `"Lark"` (or
        // any other platform name) appears elsewhere in most of these files
        // for unrelated reasons (log lines, the channel's own `name()`), so a
        // whole-file search would pass even when the wrong name reaches this
        // call and never actually catch the mutation it exists to catch.
        let wanted = format!("\"{expected_platform}\"");
        let calls_with_right_name = production
            .match_indices("delivery_instructions_for(")
            .filter(|&(at, m)| {
                let first_argument = production[at + m.len()..].trim_start();
                first_argument.starts_with(&wanted)
            })
            .count();
        assert!(
            calls_with_right_name > 0,
            "{file}: found no `delivery_instructions_for({wanted}, ...)` call — a wrong platform \
             name may reach the model, or the naming convention changed and this guard's \
             expectation is stale"
        );
    }
    // A control on the scan itself: this must find the channels known to
    // upload today, or a change to the walk or the marker string could leave
    // this test vacuously green.
    assert!(
        checked >= 5,
        "found only {checked} channel(s) with `send_attachment` — expected at least the 5 known \
         to upload (telegram, discord, slack, whatsapp_web, lark); the scan may be broken"
    );
}

/// Every channel that uploads a file reads the markers in a message through
/// `media::split_outbound`, which honours `SendMessage::may_attach`. A channel
/// that parsed `message.content` itself would upload for runtime text, so no
/// production code in `src/channels` other than `media.rs` and the dispatch
/// reply filter calls `parse_attachment_markers`.
#[test]
fn every_uploading_channel_reads_markers_through_split_outbound() {
    let src_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    // Reads replies it did not write: the guest reply filter and the delivery
    // failure notice classify a reply the model wrote. Neither sends.
    const READS_REPLIES: &[&str] = &["media.rs", "dispatch.rs"];

    let mut uploading = 0;
    for path in channel_source_files(&src_root) {
        let src = std::fs::read_to_string(&path).expect("read a channel source file");
        let file = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string();
        let production = production_half(&src);
        if !READS_REPLIES.contains(&file.as_str()) {
            assert!(
                !production.contains("parse_attachment_markers("),
                "{file}: reads attachment markers itself, so a message that may not attach would \
                 still upload; go through `media::split_outbound`"
            );
        }
        if !production.contains("async fn send_attachment(") {
            continue;
        }
        uploading += 1;
        let body = channel_impl_method_body(production, "async fn send(")
            .unwrap_or_else(|| panic!("{file}: uploads files but `impl Channel` has no `send`"))
            .join("\n");
        assert!(
            body.contains("split_outbound(") || body.contains("telegram_outbound("),
            "{file}: `send` uploads files without reading the markers through \
             `media::split_outbound`: {body}"
        );
    }
    assert!(
        uploading >= 5,
        "found only {uploading} channel(s) with `send_attachment`; expected telegram, discord, \
         slack, whatsapp_web and lark, so the scan may be broken"
    );

    // Telegram reads a bare file path as an upload as well, and only a message
    // that may attach is allowed to.
    let telegram = production_half(include_str!("telegram.rs"));
    // A free function, so it ends at the first `}` in column zero.
    let outbound = telegram
        .split("pub(crate) fn telegram_outbound(")
        .nth(1)
        .and_then(|rest| rest.split("\n}\n").next())
        .expect("telegram_outbound is gone, update this guard");
    assert!(
        outbound.contains("split_outbound(")
            && outbound.contains("if message.may_attach")
            && outbound.contains("parse_path_only_attachment("),
        "a message that may not attach must not reach the bare-path upload: {outbound}"
    );
    assert_eq!(
        telegram.matches("parse_path_only_attachment(").count(),
        2,
        "the bare-path upload is read in one place, `telegram_outbound` (plus its definition)"
    );
}

/// Whether a source file only holds tests.
fn is_test_only_file(path: &std::path::Path) -> bool {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    name == "tests.rs"
        || name.ends_with("_tests.rs")
        || name.contains("test_support")
        || name == "test_env.rs"
}

/// Every `.rs` file under `dir`.
fn rust_files_under(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut files = Vec::new();
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).expect("read a source directory") {
            let path = entry.expect("read a directory entry").path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

/// `line` without a trailing `//` comment. A `//` after a colon is a URL.
fn without_line_comment(line: &str) -> &str {
    line.match_indices("//")
        .find(|&(at, _)| !line[..at].ends_with(':'))
        .map_or(line, |(at, _)| &line[..at])
}

/// The 1-based lines of `src` where it builds a message that may attach: a call
/// to `allowing_attachments`, or a `may_attach` that is not declared, read, or
/// set to `false`.
///
/// Reads the text rather than the lines, so a builder call split across lines,
/// with the dot at the start of the next one, is found the same as one on a
/// single line. A struct literal, a field assignment, a compound assignment
/// (`|=`, `&=`, `+=`, etc.), a `mem::replace(&mut m.may_attach, _)` and a
/// shorthand field are found too. The `read` check is careful with two false
/// positives the first version had: `m.may_attach |= true` (the after-string
/// starts with `|`, not `=`, but it is still a write) and
/// `&mut m.may_attach` (the before-string ends with `.`, but it is a write,
/// not a read).
fn attachment_flag_on_lines(src: &str) -> Vec<usize> {
    let code = src
        .lines()
        .map(without_line_comment)
        .collect::<Vec<_>>()
        .join("\n");
    let is_word_char = |c: char| c.is_alphanumeric() || c == '_';
    let mut lines = Vec::new();
    for name in ["allowing_attachments", "may_attach"] {
        for (at, _) in code.match_indices(name) {
            let end = at + name.len();
            if code[..at].chars().next_back().is_some_and(is_word_char)
                || code[end..].chars().next().is_some_and(is_word_char)
            {
                continue;
            }
            let before = code[..at].trim_end();
            let after: String = code[end..]
                .chars()
                .filter(|c| !c.is_whitespace())
                .take(6)
                .collect();
            let turns_it_on = if name == "allowing_attachments" {
                !before.ends_with("fn")
            } else {
                let declared_or_off = after.starts_with(":bool") || after.starts_with(":false");
                // `m.may_attach |= true` writes through `|=` (and the other
                // compound-assignment operators). The plain-assignment arm
                // below only catches `=` itself, so treat compound assignments
                // the same as a plain one and not as a read.
                let compound_assign = ["", "=", "&", "^", "+", "-", "*", "/", "%", "<<", ">>"]
                    .iter()
                    .any(|op| after.starts_with(&format!("|{op}")));
                // `&mut m.may_attach` writes (e.g. to `mem::replace`'s first
                // argument), but the `before` ends with `.` so the plain
                // `before.ends_with('.')` arm wrongly treats it as a read.
                // A plain `.may_attach` read has no `&mut` anywhere in the
                // expression leading up to it.
                let mut_borrow = before.contains("&mut ") && before.ends_with('.');
                let read = after.starts_with("==")
                    || (!compound_assign
                        && !mut_borrow
                        && before.ends_with('.')
                        && !after.starts_with('='));
                !(declared_or_off || read)
            };
            if turns_it_on {
                lines.push(code[..at].matches('\n').count() + 1);
            }
        }
    }
    lines.sort_unstable();
    lines.dedup();
    lines
}

/// The finder reads the shapes a flag-on site takes, and nothing else.
#[test]
fn the_attachment_flag_finder_reads_every_shape_of_a_flag_on_site() {
    let on = |src: &str| attachment_flag_on_lines(src);
    assert_eq!(on("let m = msg.reply(x).allowing_attachments();"), [1]);
    assert_eq!(
        on("let m = msg.reply(x)\n    .allowing_attachments()\n    .in_thread(t);"),
        [2]
    );
    assert_eq!(
        on("let m = msg\n    .reply(x)\n    .\n    allowing_attachments ();"),
        [4]
    );
    assert_eq!(on("SendMessage { content, may_attach: true, ..m }"), [1]);
    assert_eq!(on("SendMessage {\n    may_attach:\n        true,\n}"), [2]);
    assert_eq!(on("m.may_attach = true;"), [1]);
    assert_eq!(on("m.may_attach\n    = true;"), [1]);
    assert_eq!(on("SendMessage { may_attach, ..m }"), [1]);

    assert_eq!(
        on("pub fn allowing_attachments(mut self) -> Self {"),
        Vec::<usize>::new()
    );
    assert_eq!(on("pub may_attach: bool,"), Vec::<usize>::new());
    assert_eq!(on("Self { may_attach: false }"), Vec::<usize>::new());
    assert_eq!(
        on("if message.may_attach { 1 } else { 2 }"),
        Vec::<usize>::new()
    );
    assert_eq!(
        on("if !message.may_attach && m.may_attach == b {}"),
        Vec::<usize>::new()
    );
    assert_eq!(
        on("// m.allowing_attachments()\nlet x = 1; // may_attach: true"),
        Vec::<usize>::new()
    );
    assert_eq!(
        on("let a = may_attachment; let b = my_allowing_attachments();"),
        Vec::<usize>::new()
    );
    assert_eq!(on("let url = \"https://x\"; m.allowing_attachments()"), [1]);

    // Plan 529: shape blind spots the original scanner missed. Each is a real
    // flag-on site; the catchers must turn into future additions to the
    // `only_a_filtered_reply_and_a_configured_delivery_build_a_message_that_may_attach`
    // ALLOWED list, not a quiet regression.
    assert_eq!(on("m.may_attach |= true;"), [1]);
    assert_eq!(
        on("let _ = std::mem::replace(&mut m.may_attach, true);"),
        [1]
    );
    assert_eq!(
        on("SendMessage { content, may_attach: m.may_attach, ..m }"),
        [1]
    );
}

// TODO(plan-529): `production_half` only keeps the code before the FIRST
// `#[cfg(test)]` test module, so a file that puts production code between
// two test modules silently misses flag-on sites in the trailing production
// block. The simpler fix would scan each block separately and is left for a
// future change; the current tree has no such file, so it is not blocking.

/// Only text the model wrote that went through the turn's reply filter, and a
/// delivery the owner configured, may carry attachment markers. Everything else
/// the runtime sends stays plain, so a marker a model or a sender put into an
/// argument, a command or an error is sent as the text it is.
///
/// This walks every production source file under `src` and fails when a place
/// that turns the flag on appears outside the list below. Adding a site is a
/// decision about who may make the bot upload a file, so it is made here, in
/// review, with a reason.
#[test]
fn only_a_filtered_reply_and_a_configured_delivery_build_a_message_that_may_attach() {
    // (file under `src`, how many places in it turn the flag on, why)
    const ALLOWED: &[(&str, usize, &str)] = &[
        (
            "channels/traits.rs",
            1,
            "the builder that sets the field, `SendMessage::allowing_attachments`",
        ),
        (
            "channels/dispatch.rs",
            1,
            "the delivered reply, after the guest filter, on the owner's or the guest's turn",
        ),
        (
            "cron/scheduler.rs",
            1,
            "the output of a job the owner configured to be announced",
        ),
    ];

    let src_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found: std::collections::BTreeMap<String, Vec<usize>> =
        std::collections::BTreeMap::new();
    let mut scanned = 0_usize;
    for path in rust_files_under(&src_root) {
        if is_test_only_file(&path) {
            continue;
        }
        scanned += 1;
        let src = std::fs::read_to_string(&path).expect("read a source file");
        let lines = attachment_flag_on_lines(production_half(&src));
        if !lines.is_empty() {
            let relative = path
                .strip_prefix(&src_root)
                .expect("a path under src")
                .to_string_lossy()
                .replace('\\', "/");
            found.insert(relative, lines);
        }
    }
    // A control on the walk: it reaches the whole tree and finds the sites that
    // exist, so a broken walk cannot pass for a clean one.
    assert!(scanned > 200, "only {scanned} source files scanned");

    for (file, lines) in &found {
        let allowed = ALLOWED
            .iter()
            .find(|(name, _, _)| name == file)
            .map_or(0, |(_, count, _)| *count);
        assert_eq!(
            lines.len(),
            allowed,
            "{file} turns the attachment flag on at line(s) {lines:?}, and {allowed} are \
             allowed. A message may attach only when it is the model's reply after the guest \
             filter or a delivery the owner configured; anything else is runtime text and \
             stays plain"
        );
    }
    for (file, count, why) in ALLOWED {
        assert_eq!(
            found.get(*file).map_or(0, Vec::len),
            *count,
            "{file} should turn the flag on {count} time(s) ({why})"
        );
    }
}

/// Every text a failed turn ends with leaves through `SenderText::end_failed_turn`,
/// which runs it through the sender's filter. Two of those texts are constants and
/// no case can tell whether a filter ran on them, so this reads the source: from
/// the arm that handles a failed turn to the end of the function, nothing sends a
/// message or finalizes a draft on its own, and the four endings call the one
/// function.
#[test]
fn a_failed_turn_ends_only_through_the_one_function_that_filters_its_text() {
    let src_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let src = std::fs::read_to_string(src_root.join("channels").join("dispatch.rs"))
        .expect("read dispatch.rs");
    let production = production_half(&src);

    let start = production
        .find("LlmExecutionResult::Completed(Ok(Err(e))) =>")
        .expect("the arm that handles a failed turn");
    let end = start
        + production[start..]
            .find("\n    if cancelled {")
            .expect("the end of the function that runs a turn");
    // Whitespace and comments cannot move a call out of the count.
    let region: String = production[start..end]
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .flat_map(|line| line.chars().filter(|c| !c.is_whitespace()))
        .collect();

    assert_eq!(
        region.matches(".end_failed_turn(").count(),
        4,
        "the context window, capability, provider error and timeout endings each call it"
    );
    for direct in [".send(", ".finalize_draft(", ".send_draft("] {
        assert_eq!(
            region.matches(direct).count(),
            0,
            "a failed turn calls `{direct}` itself, so its text skips the sender's filter"
        );
    }
}

/// One indent level, `fn name(` or `async fn name(`, with any visibility. Used
/// for both the trait's own declarations and a channel's definitions, so the two
/// are read by the same rule. Nested `fn`s inside a body sit deeper and are not
/// mistaken for methods.
///
/// A name may be followed by `(` or by a generic list: `fn probe<T>(` is read as
/// `probe`. Before that, a generic declaration was skipped in silence, which
/// quietly shrank the set [`channel_trait_method_names`] checks.
fn method_name_on_line(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("    ")?;
    if rest.starts_with(' ') {
        return None;
    }
    let rest = rest.strip_prefix("pub(crate) ").unwrap_or(rest);
    let rest = rest.strip_prefix("pub ").unwrap_or(rest);
    let rest = rest.strip_prefix("async ").unwrap_or(rest);
    let rest = rest.strip_prefix("fn ")?;
    let name = &rest[..rest.find(['(', '<'])?];
    name.chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        .then_some(name)
}

/// The method names `pub trait Channel` declares, read from `traits.rs`.
///
/// Read rather than listed so that a method added to the trait later is covered
/// the day it is added. A hand list is the same failure as a hand-synced
/// catalog: correct when written, silently short afterwards.
fn channel_trait_method_names(traits_src: &str) -> std::collections::BTreeSet<&str> {
    channel_trait_declaration_lines(traits_src)
        .filter_map(method_name_on_line)
        .collect()
}

/// The lines between `pub trait Channel` and the `}` that closes it.
fn channel_trait_declaration_lines(traits_src: &str) -> impl Iterator<Item = &str> {
    traits_src
        .lines()
        .skip_while(|line| !line.starts_with("pub trait Channel"))
        .skip(1)
        .take_while(|line| *line != "}")
}

/// `impl DiscordChannel {` -> `DiscordChannel`. Generics and `for` clauses are
/// cut, so `impl<T> Foo<T> for Bar` yields `Foo`.
fn impl_block_type(header: &str) -> &str {
    let rest = header.trim_start_matches("impl ").trim_start();
    let rest = match rest.find("> ") {
        Some(at) if rest.starts_with('<') => &rest[at + 2..],
        _ => rest,
    };
    rest.split([' ', '{', '<'])
        .next()
        .unwrap_or(rest)
        .trim_end_matches(':')
}

/// Test-only files under `src/channels`, by path relative to it, which the
/// source scans skip.
const TEST_ONLY_SOURCE_FILES: &[&str] = &[
    "mod_tests.rs",
    "test_support.rs",
    "guest_privacy_tests.rs",
    "format/tests.rs",
];

/// Every `.rs` file under `src/channels`.
///
/// Mirrors the directory walk in `no_log_or_print_call_carries_message_or_reply_text`
/// but does not seed `gateway/mod.rs`, which that guard adds and this one has no
/// business scanning: this is about channel modules.
///
/// `mod_tests.rs`, `test_support.rs`, `guest_privacy_tests.rs` and
/// `format/tests.rs` are whole test modules: their fixtures implement `Channel`
/// on purpose and their helpers are not runtime wiring.
fn channel_source_files(src_root: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut files = Vec::new();
    let mut dirs = vec![src_root.join("channels")];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).expect("read a source directory") {
            let path = entry.expect("read a directory entry").path();
            let relative = path
                .strip_prefix(src_root.join("channels"))
                .expect("a path under src/channels")
                .to_string_lossy()
                .replace('\\', "/");
            if path.is_dir() {
                dirs.push(path);
            } else if relative.ends_with(".rs")
                && !TEST_ONLY_SOURCE_FILES.contains(&relative.as_str())
            {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

/// One top-level `impl` block.
struct ImplBlock<'a> {
    header: &'a str,
    /// 1-based line number of the first body line, so a finding can name it.
    first_body_line: usize,
    body: Vec<&'a str>,
}

/// Every top-level `impl` block in this source.
///
/// One walk for both callers below; it used to be written out twice in the same
/// shape. `rustfmt` puts a top-level item's `impl` at column zero and closes it
/// with a line that is exactly `}`, which is what this follows.
///
/// Where each block ends is then cross-checked, because the failure mode of that
/// rule is silent: a `}` at column zero inside a block would close it early, and
/// the walk would resume outside the block and skip every method after that
/// point without a word. The check in the body says what is compared, and why it
/// is not a brace count.
fn impl_blocks(production: &str) -> Vec<ImplBlock<'_>> {
    let lines: Vec<&str> = production.lines().collect();
    let mut blocks = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if !lines[i].starts_with("impl ") {
            i += 1;
            continue;
        }
        let mut end = i + 1;
        while end < lines.len() && lines[end] != "}" {
            end += 1;
        }
        assert!(
            end < lines.len(),
            "`{}` never closes with a `}}` at column zero, so the scan cannot tell where \
             it ends and would treat the rest of the file as its body",
            lines[i]
        );
        // Not a brace count. Counting looked like the answer and was wrong:
        // `whatsapp_web.rs` holds `.split(['(', ' ', '{'])`, and a naive count
        // reads that char literal as a real brace. What holds without counting
        // anything is the indentation. A top-level block's closing `}` is
        // followed by a top-level line, never by an indented one, so if a stray
        // `}` at column zero had closed this block early, the lines after it
        // would still be its own body and would be indented.
        if let Some(after) = lines
            .get(end + 1..)
            .and_then(|rest| rest.iter().find(|line| !line.trim().is_empty()))
        {
            assert!(
                !after.starts_with("    "),
                "the line after what the walk calls the end of `{}` is indented, so that \
                 block closed early and every method after it would be skipped: `{after}`",
                lines[i]
            );
        }
        blocks.push(ImplBlock {
            header: lines[i],
            first_body_line: i + 2,
            body: lines[i + 1..end].to_vec(),
        });
        i = end;
    }
    blocks
}

/// The lines of `signature`'s body as defined inside an `impl Channel for` block,
/// or `None` when no trait impl defines it.
///
/// The question the old check could not ask. `production.contains(signature)` is
/// satisfied by a definition in a plain `impl T` block, which the runtime cannot
/// reach through `Arc<dyn Channel>`. Two trait impls for one type are normal:
/// `whatsapp_web.rs` has a feature-on and a feature-off half, so the search
/// continues past a trait impl that does not define the method.
fn channel_impl_method_body<'a>(production: &'a str, signature: &str) -> Option<Vec<&'a str>> {
    for block in impl_blocks(production) {
        if !block.header.contains("Channel for") {
            continue;
        }
        let Some(at) = block
            .body
            .iter()
            .position(|line| line.trim_start().starts_with(signature))
        else {
            continue;
        };
        let after = &block.body[at + 1..];
        let len = after
            .iter()
            .position(|line| method_name_on_line(line).is_some())
            .unwrap_or(after.len());
        return Some(block.body[at..=at + len].to_vec());
    }
    None
}

/// A `Channel` method written in a plain `impl T` block is invisible to the
/// runtime, which holds every channel as `Arc<dyn Channel>`: the call resolves
/// against `impl Channel for T`, so the trait's DEFAULT runs and the method that
/// was written never executes. Nothing fails. Nothing logs.
///
/// That is F-32. `DiscordChannel::start_typing` sat in `impl DiscordChannel`
/// from the first commit, so Discord had never once shown a typing indicator,
/// and `health_check` sat there too on Discord and Slack, so the supervisor's
/// heartbeat ran the trait default `true` and a revoked token read healthy.
///
/// The trait's method names are read from `traits.rs`, so this covers a method
/// added to the trait after this test was written.
#[test]
fn no_channel_defines_a_trait_method_outside_its_channel_impl() {
    // Why this pair is not a channel method: `RestartNotice` is the shutdown
    // notice in `dispatch.rs`, a plain struct the dispatch loop calls directly.
    // It implements no trait, so its own `send` is never reached through
    // `dyn Channel` and cannot be shadowed by a default. Keyed by (type, method)
    // rather than by type, so the exemption covers `send` alone and a
    // `RestartNotice::health_check` would still be reported. Dropping this entry
    // must make this test fail, which is how we know the scan reads code.
    const NOT_CHANNEL_METHODS: &[(&str, &str)] = &[("RestartNotice", "send")];

    let src_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let traits_src = std::fs::read_to_string(src_root.join("channels").join("traits.rs"))
        .expect("read traits.rs");
    let trait_methods = channel_trait_method_names(&traits_src);
    // A control on the scan itself: an empty or tiny set would make every
    // assertion below pass for the wrong reason.
    for expected in [
        "send",
        "listen",
        "health_check",
        "start_typing",
        "stop_typing",
    ] {
        assert!(
            trait_methods.contains(expected),
            "the trait scan missed `{expected}`, so it is not reading `pub trait Channel`"
        );
    }
    // And a control on the reader: a signature it cannot parse would shrink the
    // set silently, leaving this guard checking less than it claims while still
    // passing. The crude count is of `fn` declarations at one indent level.
    let declared = channel_trait_declaration_lines(&traits_src)
        .filter(|line| {
            let body = line.trim_start();
            line.len() - body.len() == 4
                && (body.starts_with("fn ") || body.starts_with("async fn "))
        })
        .count();
    assert_eq!(
        trait_methods.len(),
        declared,
        "`pub trait Channel` declares {declared} method(s) but the reader parsed {}; a \
         signature it cannot read is a method this guard stops checking without saying so",
        trait_methods.len()
    );

    let files = channel_source_files(&src_root);
    assert!(
        files.len() > 20,
        "only {} channel source file(s) found; the walk is not reaching src/channels",
        files.len()
    );

    let mut unreachable = Vec::new();
    let mut blocks_scanned = 0_usize;
    for path in files {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string();
        let src = std::fs::read_to_string(&path).expect("read a channel source file");
        for block in impl_blocks(production_half(&src)) {
            blocks_scanned += 1;
            if block.header.contains("Channel for") {
                continue;
            }
            let ty = impl_block_type(block.header);
            for (offset, line) in block.body.iter().enumerate() {
                let Some(method) = method_name_on_line(line) else {
                    continue;
                };
                if !trait_methods.contains(method) || NOT_CHANNEL_METHODS.contains(&(ty, method)) {
                    continue;
                }
                unreachable.push(format!(
                    "{name}:{}: {ty}::{method} is a `Channel` method in a plain \
                     `impl {ty}` block, so `dyn Channel` runs the trait default",
                    block.first_body_line + offset
                ));
            }
        }
    }
    assert!(
        blocks_scanned > 40,
        "only {blocks_scanned} impl block(s) parsed; the block walk is broken"
    );
    assert!(
        unreachable.is_empty(),
        "these methods are written where the runtime cannot call them:\n  {}",
        unreachable.join("\n  ")
    );
}

/// Every tier channel must show that it heard you, and must clean that up.
///
/// Slack had no `start_typing` override at all and fell through to the no-op
/// default in `traits.rs`, so an eighteen-second turn looked like a bot that
/// never got the message. A class guard rather than a per-channel test because
/// the failure is an *absent* override: nothing fails when a channel quietly
/// stops implementing it, which is exactly how Slack sat silent while the other
/// three did not.
///
/// Checked by reading the source: `start_typing` needs a live API to drive, and
/// the thing that must hold is that each channel overrides it **inside its
/// `impl Channel for` block** and pairs it with a `stop_typing`. This test used
/// to ask only whether the text appeared anywhere in the file, which Discord
/// satisfied for months with the method in a plain `impl DiscordChannel` block
/// that the runtime could not reach (F-32).
///
/// Channels with no bot-drivable typing indicator (Lark, WhatsApp Cloud) sit in
/// the same wiring but with `has_typing = false`; the guard then asserts
/// `start_typing` and `stop_typing` are *absent* from the `impl Channel for`
/// block, the trait default is the intended behaviour, and no vacuous match
/// can hide a misrouted override. Adding a real `start_typing` to one of these
/// without moving it out of the no-typing list fails the guard with a message
/// that says what to do.
///
/// The covered set is pinned against the catalog's `Supported` rows: every
/// entry must be `channel_is_usable(key)`, and every `Supported` row that has
/// a runtime path (i.e. is not the gateway-served `webhook`) must appear in
/// the wiring. The four hand-listed channels the guard started with are still
/// here, plus Lark and WhatsApp Cloud, which the guard previously missed.
#[test]
fn every_tier_channel_shows_and_clears_a_working_signal() {
    // Assembled at runtime so this test does not match itself.
    let start = format!("async fn start_{}(", "typing");
    let stop = format!("async fn stop_{}(", "typing");
    // Per channel with a typing indicator, the call in `stop_typing` that
    // actually ends the signal. Asserting the method merely *exists* is not
    // enough: a `stop_typing` whose body was emptied still satisfies that, and
    // an emptied one is precisely how a "working…" placeholder outlives its
    // turn. `clears` is unused for channels declared as having no typing API.
    // The catalog key is the second element, so the catalog check below can
    // match without aliasing; `display_name` keeps the human-readable label
    // Slack picked and disambiguates WhatsApp Cloud from WhatsApp Web.
    let wiring: &[(&str, &str, &str, bool, &str)] = &[
        (
            "telegram",
            "telegram",
            include_str!("telegram.rs"),
            true,
            "remove(",
        ),
        (
            "discord",
            "discord",
            include_str!("discord.rs"),
            true,
            "remove(",
        ),
        (
            "slack",
            "slack",
            include_str!("slack.rs"),
            true,
            "take_working_notice(",
        ),
        (
            "whatsapp (cloud)",
            "whatsapp",
            include_str!("whatsapp.rs"),
            false,
            "",
        ),
        (
            "whatsapp (web)",
            "whatsapp_web",
            include_str!("whatsapp_web.rs"),
            true,
            "send_paused(",
        ),
        ("lark", "lark", include_str!("lark.rs"), false, ""),
    ];

    // Pin the wiring against the catalog's `Supported` rows. Two contracts:
    // every wiring entry is a usable channel, and every usable channel with a
    // source file is in the wiring. A new `Supported` row in `CHANNEL_CATALOG`
    // that this guard forgets to add is what made Lark and WhatsApp Cloud
    // invisible to it for months.
    let wiring_keys: std::collections::BTreeSet<&str> =
        wiring.iter().map(|(_, key, _, _, _)| *key).collect();
    for &(_, key, _, _, _) in wiring {
        assert!(
            channel_is_usable(key),
            "{key}: covered by the wiring but not `Supported` in the catalog — \
             either promote the channel or remove it from the wiring"
        );
    }
    for &(key, _, _, _) in &CHANNEL_CATALOG {
        if channel_is_usable(key) {
            assert!(
                wiring_keys.contains(key),
                "{key} is `Supported` in the catalog but the wiring does not cover it — \
                 the trait-method guard regressed to a hand list"
            );
        }
    }

    for (display, _key, src, has_typing, clears) in wiring {
        let channel = display;
        // `production_half`, not a split on `"\n#[cfg(test)]"`: that misses
        // `#[cfg(all(test, feature = ...))]`, which is how `whatsapp_web.rs`
        // gates its test module, so that module was being read as production.
        let production = production_half(src);
        let start_body = channel_impl_method_body(production, start.as_str());
        let stop_body = channel_impl_method_body(production, stop.as_str());
        if *has_typing {
            // The typed-channel half. `production.find` matched the text
            // anywhere in the file, which is the vacuity this guard was
            // rewritten to remove: a `stop_typing` in a plain `impl` block
            // satisfied it while the indicator it was supposed to clear ran on
            // untouched.
            assert!(
                start_body.is_some(),
                "{channel}: no `start_typing` inside `impl Channel for`, so the \
                 runtime's `Arc<dyn Channel>` falls through to the no-op default \
                 and shows nothing while the agent works"
            );
            let body = stop_body.unwrap_or_else(|| {
                panic!(
                    "{channel}: overrides `start_typing` without a `stop_typing` \
                     inside `impl Channel for`"
                )
            });
            assert!(
                body.iter().any(|line| line.contains(clears)),
                "{channel}: `stop_typing` no longer calls `{clears}`, so whatever \
                 it shows can outlive the turn"
            );
        } else {
            // The no-typing-API half. The trait default is the intended
            // behaviour, and any override here would silently win against
            // `Arc<dyn Channel>` — the previous version of this row held an
            // explicit `Ok(())` whose only purpose was to satisfy an earlier
            // version of this same test, which is a vacuous match we now refuse.
            assert!(
                start_body.is_none(),
                "{channel}: defines `start_typing` inside `impl Channel for` but is \
                 declared as having no typing API; remove the override or move \
                 this row out of the no-typing list"
            );
            assert!(
                stop_body.is_none(),
                "{channel}: defines `stop_typing` inside `impl Channel for` but is \
                 declared as having no typing API"
            );
        }

        // The same question for the health probe, which nothing else asks.
        // Deleting a channel's `health_check` restores the trait default `true`,
        // so the heartbeat reports healthy for a revoked token and no test
        // notices: the class guard only fires on a method in the WRONG block, and
        // `dead_code` is allowed crate-wide, so the compiler says nothing either.
        // This applies to every channel, typed or not — a `false`-typed row
        // that loses its health probe regresses the same way.
        assert!(
            channel_impl_method_body(production, "async fn health_check(").is_some(),
            "{channel}: no `health_check` inside `impl Channel for`, so the \
             supervisor's heartbeat runs the trait default `true` and a revoked \
             token reports healthy"
        );
    }
}

// ── a listener gets to run its own shutdown before it is dropped ──────────

/// A listener whose own cancel-handling is nothing but waiting on the same
/// token the supervisor also watches, with no further async step after that.
/// The moment the token fires, both the supervisor's own wait and this future
/// become ready on the very same poll, a genuine tie that `race_until_cancelled`'s
/// `biased` select must resolve toward cancellation every time, not by luck.
/// Many iterations exist to catch a regression that drops `biased`: without
/// it, tokio picks between two ready branches roughly like a coin flip, and
/// this loop would then fail on close to half of a large run, not silently.
#[tokio::test(start_paused = true)]
async fn cancellation_wins_every_tie_against_a_listener_that_only_waits_on_it() {
    for _ in 0..500 {
        let shutdown = CancellationToken::new();
        let waits_on_shutdown = shutdown.clone();
        let listen_future = async move { waits_on_shutdown.cancelled().await };
        tokio::pin!(listen_future);

        shutdown.cancel();
        let outcome =
            supervisor::race_until_cancelled(listen_future, &shutdown, Duration::from_secs(2))
                .await;

        assert!(
            outcome.is_none(),
            "cancellation must win a tie against a listener with nothing left to do, every time"
        );
    }
}

/// A listener that notices cancellation and then does a little more work
/// before it is really done, such as Lark sending a close frame. This is not
/// a tie, since it needs a further poll after the token fires. Run over many
/// iterations for the same reason as the tie test above, so this is never
/// lost to scheduling luck.
#[tokio::test(start_paused = true)]
async fn a_listener_gets_the_grace_period_to_finish_closing_after_cancellation() {
    for _ in 0..500 {
        let shutdown = CancellationToken::new();
        let closed = Arc::new(AtomicBool::new(false));
        let closed_write = Arc::clone(&closed);
        let waits_on_shutdown = shutdown.clone();
        let listen_future = async move {
            waits_on_shutdown.cancelled().await;
            tokio::time::sleep(Duration::from_millis(1)).await;
            closed_write.store(true, Ordering::SeqCst);
        };
        tokio::pin!(listen_future);

        shutdown.cancel();
        supervisor::race_until_cancelled(listen_future, &shutdown, Duration::from_secs(2)).await;

        assert!(
            closed.load(Ordering::SeqCst),
            "a listener must get to finish its own cancel-handling within the grace period"
        );
    }
}

/// A listener that never reacts to the token at all (ignores it entirely):
/// this is the older, simpler case the cancel arm already existed to handle,
/// and it must still be dropped rather than polled forever.
#[tokio::test(start_paused = true)]
async fn a_listener_that_ignores_the_token_is_dropped_once_the_grace_period_elapses() {
    let shutdown = CancellationToken::new();
    let listen_future = std::future::pending::<()>();
    tokio::pin!(listen_future);

    shutdown.cancel();
    let start = tokio::time::Instant::now();
    let outcome =
        supervisor::race_until_cancelled(listen_future, &shutdown, Duration::from_secs(2)).await;
    let elapsed = start.elapsed();

    assert!(
        outcome.is_none(),
        "a listener that never returns must still count as cancelled"
    );
    assert!(
        elapsed >= Duration::from_secs(2),
        "must wait out the full grace period before giving up on an unresponsive listener, took {elapsed:?}"
    );
    assert!(
        elapsed < Duration::from_secs(3),
        "must not wait past the grace period plus a small margin, took {elapsed:?}"
    );
}

/// The shared handle the daemon threads between the channel runtime and the cron
/// scheduler. It is a small struct with two operations: replace the whole
/// registry once the runtime builds it, and read one channel by key when a
/// scheduled job fires.
#[cfg(test)]
mod channels_registry_tests {
    use crate::channels::traits::Channel;
    use crate::channels::ChannelsRegistry;
    use std::collections::HashMap;
    use std::sync::Arc;
    use tokio_util::sync::CancellationToken;

    /// A no-op channel that just identifies itself; the registry does not call
    /// send on it in this test, only looks it up. Only `name` is meaningful.
    struct Probe(&'static str);
    #[async_trait::async_trait]
    impl Channel for Probe {
        fn name(&self) -> &str {
            self.0
        }
        async fn send(
            &self,
            _message: &crate::channels::traits::SendMessage,
        ) -> anyhow::Result<()> {
            Ok(())
        }
        async fn listen(
            &self,
            _tx: tokio::sync::mpsc::Sender<crate::channels::traits::ChannelMessage>,
            _cancel: CancellationToken,
        ) -> anyhow::Result<()> {
            Ok(())
        }
    }

    /// A freshly built registry has nothing under any key — the cron scheduler
    /// reads `None` from a registry the runtime has not populated yet.
    #[test]
    fn empty_registry_returns_none() {
        let reg = ChannelsRegistry::new();
        assert!(reg.get("telegram").is_none());
        assert!(reg.get("whatsapp_web").is_none());
    }

    /// `replace` swaps the whole map; a previous reader's `get` call after the
    /// swap sees the new contents, and the old map's channels are dropped when
    /// the last reader finishes with them.
    #[test]
    fn replace_swaps_the_whole_registry() {
        let reg = ChannelsRegistry::new();
        let mut map: HashMap<String, Arc<dyn Channel>> = HashMap::new();
        map.insert("telegram".into(), Arc::new(Probe("telegram")));
        reg.replace(map);

        let ch = reg.get("telegram").expect("replaced registry has telegram");
        assert_eq!(ch.name(), "telegram");
        assert!(reg.get("slack").is_none());

        // A second replace with an empty map clears the entry.
        reg.replace(HashMap::new());
        assert!(reg.get("telegram").is_none());
    }

    /// `ChannelsRegistry` is `Clone` so the daemon's two supervisor tasks (the
    /// channel runtime and the cron scheduler) can each hold their own copy.
    /// Each clone observes the latest `replace`.
    #[test]
    fn clones_observe_replaces() {
        let reg = ChannelsRegistry::new();
        let clone = reg.clone();
        assert!(reg.get("probe").is_none());
        assert!(clone.get("probe").is_none());

        let mut map: HashMap<String, Arc<dyn Channel>> = HashMap::new();
        map.insert("probe".into(), Arc::new(Probe("probe")));
        reg.replace(map);

        // The clone sees the swap without any further coordination.
        assert!(clone.get("probe").is_some());
    }
}

/// The production gate builder reads `guest_allowed_tools` /
/// `guest_allowed_commands` only. It must **not** widen the set with the
/// owner's `autonomy.auto_approve` list — that list governs the owner's
/// approval flow, not what a guest may call.
///
/// This is the helper that `build_channel_runtime` and
/// `runtime_defaults_from_config` both call. A regression that re-adds the
/// union shows up here.
#[test]
fn guest_gate_from_config_does_not_inherit_auto_approve() {
    let mut config = crate::config::Config::default();
    // Default install: owner's `auto_approve` is `["file_read", "memory_recall"]`.
    // The test relies on that default — if it ever changes, this assertion
    // needs updating, so assert it here.
    assert_eq!(
        config.autonomy.auto_approve,
        vec!["file_read".to_string(), "memory_recall".to_string()],
        "default `auto_approve` changed; update this test"
    );
    // The operator allows guests exactly one tool.
    config.channels_config.guest_allowed_tools = vec!["web_search".to_string()];

    let gate = super::guest_gate_from_config(&config);

    // The owner's `auto_approve` tools are NOT inherited.
    assert!(!gate.tool_permitted("file_read"));
    assert!(!gate.tool_permitted("memory_recall"));
    // The one tool the operator listed IS permitted.
    assert!(gate.tool_permitted("web_search"));
    // Random other tools stay denied.
    assert!(!gate.tool_permitted("shell"));
    assert!(!gate.tool_permitted("file_write"));
    // Owner-only tools stay denied even though they aren't listed either.
    assert!(!gate.tool_permitted("manage_permissions"));
}

/// The owner prompt built at start-up gets the `<tool_call>` syntax on a
/// provider without native tool calling. A guest's block is added per turn,
/// from the gate as reloaded (see the guest turn tests below).
#[test]
fn owner_prompt_gets_the_tool_use_protocol_when_the_provider_lacks_native_tools() {
    let mut system_prompt = "OWNER BASE".to_string();
    let tools_registry: Vec<Box<dyn crate::tools::Tool>> = vec![Box::new(NamedStubTool("shell"))];

    super::append_tool_instructions_when_not_native(&mut system_prompt, false, &tools_registry);

    assert!(system_prompt.contains("## Tool Use Protocol"));
    assert!(system_prompt.contains("**shell**"));
}

/// A provider with native tool calling needs the prompt untouched: the
/// tool-call syntax comes from the API's own tool-calling feature, not the
/// prompt text.
#[test]
fn native_tools_provider_gets_no_tool_use_protocol_appended() {
    let mut system_prompt = "OWNER BASE".to_string();
    let tools_registry: Vec<Box<dyn crate::tools::Tool>> = vec![Box::new(NamedStubTool("shell"))];

    super::append_tool_instructions_when_not_native(&mut system_prompt, true, &tools_registry);

    assert_eq!(system_prompt, "OWNER BASE");
}

// ── the owner prompt stays as it was ─────────────────────────────────────

/// A skill that reads as one loaded from `location`.
fn skill_at(name: &str, location: std::path::PathBuf) -> crate::skills::Skill {
    crate::skills::Skill {
        name: name.into(),
        description: format!("Does the {name} work"),
        version: "1.0.0".into(),
        author: None,
        tags: vec![],
        tools: vec![crate::skills::SkillTool {
            name: format!("{name}_tool"),
            description: "Runs a check".into(),
            kind: "shell".into(),
            command: "true".into(),
            args: HashMap::new(),
        }],
        prompts: vec![format!("Follow the {name} steps.")],
        location: Some(location),
        requires: crate::skills::SkillRequires::default(),
        install_recipes: Vec::new(),
        remote: false,
        origin: None,
    }
}

/// Replaces what differs between machines and runs with fixed markers, so the
/// prompt of a turn can be compared with a stored copy.
fn normalise_prompt(
    prompt: &str,
    workspace: &std::path::Path,
    profile: &std::path::Path,
) -> String {
    let host =
        hostname::get().map_or_else(|_| "unknown".into(), |h| h.to_string_lossy().to_string());
    // A path joined from segments mixes `\` and `/` on Windows, so each path
    // is compared with `/` separators on both sides.
    slashes(prompt)
        .replace(&slashes(&workspace.display().to_string()), "<WORKSPACE>")
        .replace(&slashes(&profile.display().to_string()), "<PROFILE>")
        .replace(&format!("Host: {host} |"), "Host: <HOST> |")
        .replace(&format!("OS: {} |", std::env::consts::OS), "OS: <OS> |")
        .lines()
        .map(|line| {
            if line.starts_with("Timezone: ") {
                "Timezone: <TZ>"
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The system prompt an owner's turn starts from, the way a daemon composes it:
/// the owner prompt for `mode` built for the turn, which includes the tool-use
/// protocol of a provider without native tool calling, then the per-turn
/// splices under the Strict preset. The workspace has one skill under `<workspace>/skills` and
/// one under `<profile>/skills`.
async fn owner_turn_prompt(mode: crate::config::SkillsPromptInjectionMode) -> String {
    let (_env, _audit) = crate::test_env::redirect_audit_temp().await;
    let home = TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());
    let workspace = TempDir::new().expect("temp workspace");
    let profile = TempDir::new().expect("temp profile");
    std::fs::write(
        workspace.path().join("AGENTS.md"),
        "# Agents\nFollow instructions.",
    )
    .unwrap();
    std::fs::write(workspace.path().join("SOUL.md"), "# Soul\nBe helpful.").unwrap();
    std::fs::write(
        workspace.path().join("TOOLS.md"),
        "# Tools\nSSH host: box-a.example",
    )
    .unwrap();
    std::fs::write(
        workspace.path().join("IDENTITY.md"),
        "# Identity\nName: RantaiClaw",
    )
    .unwrap();
    std::fs::write(workspace.path().join("USER.md"), "# User\nName: Test User").unwrap();

    let skills = vec![
        skill_at(
            "workspace-skill",
            workspace.path().join("skills/workspace-skill/SKILL.md"),
        ),
        skill_at(
            "profile-skill",
            profile.path().join("skills/profile-skill/SKILL.md"),
        ),
    ];
    let registry: Arc<Vec<Box<dyn Tool>>> = Arc::new(vec![
        Box::new(NamedStubTool("shell")),
        Box::new(NamedStubTool("file_read")),
    ]);
    // The builder the runtime keeps in its context, over the same inputs the
    // start-up prompt used to be built from.
    let owner_prompt = owner_prompt_builder(
        workspace.path().to_path_buf(),
        "golden-model".to_string(),
        skills,
        crate::config::IdentityConfig::default(),
        None,
        false,
        mode,
        Arc::clone(&registry),
        crate::security::AutonomyLevel::Supervised,
    );

    let channel: Arc<dyn Channel> = Arc::new(RecordingChannel::default());
    let provider_impl = Arc::new(ReplyAndPromptProvider {
        reply: "ok".to_string(),
        system_prompts: std::sync::Mutex::new(Vec::new()),
    });
    let mut ctx = dispatch_ctx(
        vec![channel],
        provider_impl.clone(),
        seeded_defaults_slot(
            Some(crate::approval::policy_writer::PolicyPreset::Strict),
            crate::approval::GuestGate::new(&[], &[]),
        ),
    );
    {
        let inner = Arc::get_mut(&mut ctx).expect("the context is not shared yet");
        inner.workspace_dir = Arc::new(workspace.path().to_path_buf());
        inner.tools_registry = registry;
        inner.approval_owners = Arc::new(vec![OWNER_SENDER.to_string()]);
        inner.owner_prompt = owner_prompt;
    }
    process_channel_message(
        ctx,
        traits::ChannelMessage {
            sender_aliases: Vec::new(),
            id: "golden-msg-1".to_string(),
            sender: OWNER_SENDER.to_string(),
            reply_target: "chat-golden".to_string(),
            content: "hello".to_string(),
            channel: "test-channel".to_string(),
            timestamp: 1,
            thread_ts: None,
            reply_anchor: None,
            is_direct: true,
        },
        CancellationToken::new(),
    )
    .await;

    let prompt = provider_impl
        .system_prompts
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .first()
        .cloned()
        .expect("the provider saw one prompt");
    normalise_prompt(&prompt, workspace.path(), profile.path())
}

/// The stored prompts in `owner_prompt_golden/` were captured from the
/// builders before guest prompts were changed to leave out skill locations and
/// to describe only the guest's tools. Nothing done for a guest may change
/// one byte an owner turn sends, or the provider's prompt cache misses.
#[tokio::test]
async fn owner_turn_prompt_is_unchanged_in_full_skills_mode() {
    let prompt = owner_turn_prompt(crate::config::SkillsPromptInjectionMode::Full).await;

    assert_eq!(prompt, include_str!("owner_prompt_golden/full.txt"));
}

#[tokio::test]
async fn owner_turn_prompt_is_unchanged_in_compact_skills_mode() {
    let prompt = owner_turn_prompt(crate::config::SkillsPromptInjectionMode::Compact).await;

    assert_eq!(prompt, include_str!("owner_prompt_golden/compact.txt"));
}

// ── a guest prompt names no host path ────────────────────────────────────

/// The skill list of a guest prompt is what the guest may use, not where the
/// skill files sit on the host: a `<location>` is an absolute path under
/// `/home/<user>` for a skill outside the workspace (Full mode, and Compact
/// mode for skills under the profile), and a guest only has to ask the bot to
/// quote it. The owner prompt keeps the locations.
#[test]
fn guest_prompt_lists_skills_without_locations_in_both_modes() {
    let ws = make_workspace();
    let profile = TempDir::new().expect("temp profile");
    let skills = vec![
        skill_at(
            "workspace-skill",
            ws.path().join("skills/workspace-skill/SKILL.md"),
        ),
        skill_at(
            "profile-skill",
            profile.path().join("skills/profile-skill/SKILL.md"),
        ),
    ];
    let profile_path = slashes(&profile.path().display().to_string());
    let workspace_path = slashes(&ws.path().display().to_string());

    for mode in [
        crate::config::SkillsPromptInjectionMode::Full,
        crate::config::SkillsPromptInjectionMode::Compact,
    ] {
        let build = |guest: bool| {
            build_system_prompt_with_mode(
                ws.path(),
                "model",
                &[],
                &skills,
                None,
                None,
                false,
                mode,
                if guest {
                    PromptAudience::Guest
                } else {
                    PromptAudience::Owner
                },
                OwnerFiles::Load,
                crate::security::AutonomyLevel::Supervised,
            )
        };
        let guest = slashes(&build(true));
        let owner = slashes(&build(false));

        assert!(
            !guest.contains("<location>"),
            "{mode:?}: a location reached a guest prompt:\n{guest}"
        );
        assert!(!guest.contains(&profile_path), "{mode:?}:\n{guest}");
        assert!(!guest.contains(&workspace_path), "{mode:?}:\n{guest}");
        assert!(
            !guest.contains("`location`"),
            "{mode:?}: the header points at a location the guest is not given:\n{guest}"
        );
        assert!(guest.contains("<name>workspace-skill</name>"), "{guest}");
        assert!(guest.contains("<name>profile-skill</name>"), "{guest}");

        assert!(
            owner.contains(&format!("{profile_path}/skills/profile-skill/SKILL.md")),
            "{mode:?}: control, the owner prompt keeps the location:\n{owner}"
        );
        assert!(owner.contains("<location>"), "{mode:?}: {owner}");
    }
}

// ── a guest turn describes only what the guest can do ────────────────────

/// Each guest tool is described in the block exactly as the registry describes
/// it, description and schema both, not only by name.
#[tokio::test]
async fn guest_turn_protocol_block_carries_each_tools_description_and_schema() {
    let (_env, _audit) = crate::test_env::redirect_audit_temp().await;
    let provider_impl = Arc::new(ReplyAndPromptProvider {
        reply: "ok".to_string(),
        system_prompts: std::sync::Mutex::new(Vec::new()),
    });
    let ctx = guest_turn_context(
        provider_impl.clone(),
        &["file_read"],
        &["file_read"],
        &["file_read"],
        crate::approval::policy_writer::PolicyPreset::Manual,
        "GUEST BASE",
    );

    send_guest_message(&ctx, GUEST_SENDER, "guest-msg-1").await;

    let prompts = prompts_seen_by(&provider_impl);
    let block = tool_protocol_block(&prompts[0]);
    let owner_entry = build_tool_instructions(&[Box::new(NamedStubTool("file_read"))]);
    let entry = owner_entry
        .split_once("**file_read**")
        .map(|(_, rest)| format!("**file_read**{rest}"))
        .expect("the registry entry is rendered");
    assert!(
        block.contains(entry.trim_end()),
        "the guest block does not carry the registry entry:\n{block}\n--- expected ---\n{entry}"
    );
}

/// A guest with no tool is not told to call one, and a Strict policy does not
/// promise it file reads or memory recall it does not have.
#[tokio::test]
async fn guest_turn_without_tools_gets_no_tool_call_instruction_or_strict_promise() {
    let (_env, _audit) = crate::test_env::redirect_audit_temp().await;
    let home = TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());
    let ws = make_workspace();
    let provider_impl = Arc::new(ReplyAndPromptProvider {
        reply: "ok".to_string(),
        system_prompts: std::sync::Mutex::new(Vec::new()),
    });
    let ctx = guest_turn_context(
        provider_impl.clone(),
        &["shell", "file_read", "memory_recall"],
        &[],
        &[],
        crate::approval::policy_writer::PolicyPreset::Strict,
        &startup_guest_prompt(ws.path(), &[]),
    );

    send_guest_message(&ctx, GUEST_SENDER, "guest-msg-1").await;

    let prompts = prompts_seen_by(&provider_impl);
    let prompt = &prompts[0];
    assert!(prompt.contains("Strict (read-only)"), "{prompt}");
    assert!(
        !prompt.contains("<tool_call>"),
        "a guest with no tool was told to emit tool calls:\n{prompt}"
    );
    assert!(!prompt.contains("## Tool Use Protocol"), "{prompt}");
    for promise in ["You can still read files", "memory_recall", "`shell`"] {
        assert!(
            !prompt.contains(promise),
            "a guest with no tool was promised {promise:?}:\n{prompt}"
        );
    }
    assert!(
        prompt.contains("The shell tool is not available"),
        "{prompt}"
    );
}

/// Under Strict, a guest is promised the reads its own tools give and no more.
#[tokio::test]
async fn guest_turn_strict_promise_names_only_the_guests_tools() {
    let (_env, _audit) = crate::test_env::redirect_audit_temp().await;
    let home = TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());
    let ws = make_workspace();
    let provider_impl = Arc::new(ReplyAndPromptProvider {
        reply: "ok".to_string(),
        system_prompts: std::sync::Mutex::new(Vec::new()),
    });
    let ctx = guest_turn_context(
        provider_impl.clone(),
        &["shell", "file_read", "memory_recall"],
        &["file_read"],
        &["file_read"],
        crate::approval::policy_writer::PolicyPreset::Strict,
        &startup_guest_prompt(ws.path(), &[("file_read", "Read a file.")]),
    );

    send_guest_message(&ctx, GUEST_SENDER, "guest-msg-1").await;

    let prompts = prompts_seen_by(&provider_impl);
    let prompt = &prompts[0];
    assert!(prompt.contains("read files (`file_read`)"), "{prompt}");
    assert!(!prompt.contains("memory_recall"), "{prompt}");
    assert!(!prompt.contains("`shell`"), "{prompt}");
    assert!(
        prompt.contains("emit actual <tool_call> tags"),
        "a guest with a tool keeps the instruction:\n{prompt}"
    );
}

/// The system prompt of one guest turn whose start-up gate lists `startup` and
/// whose reloaded gate lists `reloaded`, on a provider with or without native
/// tool calling. The guest base prompt is the one the runtime builds at
/// start-up for `startup`, so a section wrongly taken from it shows.
async fn guest_prompt_when_gates_differ(
    native: bool,
    startup: &[&str],
    reloaded: &[&str],
    preset: crate::approval::policy_writer::PolicyPreset,
) -> String {
    let (_env, _audit) = crate::test_env::redirect_audit_temp().await;
    let home = TempDir::new().expect("temp home");
    let _home = crate::test_env::HomeGuard::set(home.path());
    let ws = make_workspace();
    let registry = ["shell", "file_read", "pdf_read"];
    let startup_descs: Vec<(&str, &str)> = startup.iter().map(|t| (*t, "stub tool")).collect();
    let base = startup_guest_prompt(ws.path(), &startup_descs);
    if native {
        let provider_impl = Arc::new(NativeSpecRecorder::default());
        let ctx = guest_turn_context(
            provider_impl.clone(),
            &registry,
            startup,
            reloaded,
            preset,
            &base,
        );
        send_guest_message(&ctx, GUEST_SENDER, "guest-msg-1").await;
        let prompts = provider_impl
            .system_prompts
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        prompts[0].clone()
    } else {
        let provider_impl = Arc::new(ReplyAndPromptProvider {
            reply: "ok".to_string(),
            system_prompts: std::sync::Mutex::new(Vec::new()),
        });
        let ctx = guest_turn_context(
            provider_impl.clone(),
            &registry,
            startup,
            reloaded,
            preset,
            &base,
        );
        send_guest_message(&ctx, GUEST_SENDER, "guest-msg-1").await;
        prompts_seen_by(&provider_impl)[0].clone()
    }
}

/// The tool list and the task framing of a guest turn follow the gate as
/// reloaded, like the protocol block and the specs. A tool the operator grants
/// after start-up is listed and the model is told to use it, on a native and on
/// a non-native provider.
#[tokio::test]
async fn guest_turn_tools_and_task_follow_a_reloaded_grant() {
    use crate::approval::policy_writer::PolicyPreset::Manual;
    for native in [true, false] {
        let prompt = guest_prompt_when_gates_differ(native, &[], &["file_read"], Manual).await;
        // `## Tools` is names only after plan 531: the description travels in
        // the tool specs (native) or the XML tool-instruction block
        // (non-native), not in the section.
        assert!(
            prompt.contains("## Tools\n\n- **file_read**\n"),
            "native={native}: the granted tool is not listed:\n{prompt}"
        );
        assert!(
            !prompt.contains("You have no tools in this session"),
            "native={native}: a guest with a tool was told it has none:\n{prompt}"
        );
        if native {
            assert!(
                prompt.contains("Use tools when the request requires action"),
                "{prompt}"
            );
        } else {
            assert!(prompt.contains("emit actual <tool_call> tags"), "{prompt}");
            assert!(prompt.contains("**file_read**: stub tool"), "{prompt}");
        }
    }
}

/// A tool the operator withdraws after start-up is no longer listed, and the
/// task framing stops telling the model to use tools.
#[tokio::test]
async fn guest_turn_tools_and_task_follow_a_reloaded_revoke() {
    use crate::approval::policy_writer::PolicyPreset::Manual;
    for native in [true, false] {
        let prompt = guest_prompt_when_gates_differ(native, &["file_read"], &[], Manual).await;
        assert!(
            !prompt.contains("**file_read**"),
            "native={native}: the withdrawn tool is still listed:\n{prompt}"
        );
        assert!(!prompt.contains("## Tools"), "native={native}: {prompt}");
        assert!(
            prompt.contains("You have no tools in this session"),
            "native={native}: {prompt}"
        );
        assert!(
            !prompt.contains("<tool_call>"),
            "native={native}: a guest with no tool was told to emit tool calls:\n{prompt}"
        );
        assert!(
            !prompt.contains("Use tools when the request requires action"),
            "native={native}: {prompt}"
        );
    }
}

/// Under Strict, a guest whose only tool is a read tool the promise does not
/// know is not told that none of its tools run: `pdf_read` runs under Strict.
#[tokio::test]
async fn guest_strict_line_does_not_deny_a_read_tool_it_does_not_know() {
    use crate::approval::policy_writer::PolicyPreset::Strict;
    let prompt = guest_prompt_when_gates_differ(false, &["pdf_read"], &["pdf_read"], Strict).await;
    assert!(prompt.contains("Strict (read-only)"), "{prompt}");
    assert!(
        !prompt.contains("None of your tools run"),
        "a guest with `pdf_read` was told none of its tools run:\n{prompt}"
    );
    // `## Tools` is names only after plan 531; the description travels in the
    // XML tool-instruction block (non-native provider), so the section itself
    // names `pdf_read` without its description.
    assert!(prompt.contains("- **pdf_read**"), "{prompt}");

    // Control: a guest with no tool at all is told so.
    let none = guest_prompt_when_gates_differ(false, &[], &[], Strict).await;
    assert!(none.contains("None of your tools run"), "{none}");
}

/// The channel path builds its registry the way every other door does, so a
/// skill's tool is in it. The owner's turn runs on that registry and gets the
/// tool; a guest's turn runs on the entries the guest gate permits, and the
/// default guest allowlist is empty, so the guest does not get it.
#[tokio::test]
async fn the_channel_door_offers_the_skill_tool_to_the_owner_and_not_to_a_guest() {
    let workspace = TempDir::new().expect("temp workspace");
    crate::agent::door_test_support::write_skill(
        workspace.path(),
        "greeter",
        &crate::agent::door_test_support::skill_with_one_tool("greeter", "greet", "echo hello"),
    );
    let mut config = crate::config::Config::default();
    config.workspace_dir = workspace.path().to_path_buf();

    // The registry the channel runtime builds (`src/channels/mod.rs`).
    let security = Arc::new(crate::security::SecurityPolicy::from_config(
        &config.autonomy,
        &config.workspace_dir,
    ));
    let runtime: Arc<dyn crate::runtime::RuntimeAdapter> = Arc::from(
        crate::runtime::create_runtime(&config.runtime).expect("the native runtime builds"),
    );
    let mem: Arc<dyn Memory> =
        Arc::new(SqliteMemory::new(&config.workspace_dir).expect("the notes database opens"));
    let registry: Arc<Vec<Box<dyn Tool>>> = Arc::new(crate::tools::all_tools_with_runtime(
        Arc::new(config.clone()),
        &security,
        runtime,
        mem,
        None,
        None,
        &config.browser,
        &config.http_request,
        &config.workspace_dir,
        &config.agents,
        config.api_key.as_deref(),
        &config,
    ));

    assert!(
        registry
            .iter()
            .any(|tool| tool.name() == "skill_greeter_greet"),
        "the channel registry does not hold the skill's tool"
    );

    // The guest's per-turn registry is the entries the gate permits. The
    // default guest allowlist is empty, so the skill's tool is not among them.
    let gate = crate::channels::guest_gate_from_config(&config);
    let guest_tools = crate::tools::guest_registry::permitted_tools(&registry, &gate);
    assert!(
        !guest_tools
            .iter()
            .any(|tool| tool.name() == "skill_greeter_greet"),
        "a guest without a grant reached the skill's tool"
    );
}

/// A guest the operator granted the skill's tool by name reaches it. The
/// grant is the guest's whole ceiling, so naming the tool is enough.
#[tokio::test]
async fn the_channel_door_offers_the_skill_tool_to_a_guest_with_a_grant() {
    let workspace = TempDir::new().expect("temp workspace");
    crate::agent::door_test_support::write_skill(
        workspace.path(),
        "greeter",
        &crate::agent::door_test_support::skill_with_one_tool("greeter", "greet", "echo hello"),
    );
    let mut config = crate::config::Config::default();
    config.workspace_dir = workspace.path().to_path_buf();
    config.channels_config.guest_allowed_tools = vec!["skill_greeter_greet".to_string()];

    let security = Arc::new(crate::security::SecurityPolicy::from_config(
        &config.autonomy,
        &config.workspace_dir,
    ));
    let runtime: Arc<dyn crate::runtime::RuntimeAdapter> = Arc::from(
        crate::runtime::create_runtime(&config.runtime).expect("the native runtime builds"),
    );
    let mem: Arc<dyn Memory> =
        Arc::new(SqliteMemory::new(&config.workspace_dir).expect("the notes database opens"));
    let registry: Arc<Vec<Box<dyn Tool>>> = Arc::new(crate::tools::all_tools_with_runtime(
        Arc::new(config.clone()),
        &security,
        runtime,
        mem,
        None,
        None,
        &config.browser,
        &config.http_request,
        &config.workspace_dir,
        &config.agents,
        config.api_key.as_deref(),
        &config,
    ));

    let gate = crate::channels::guest_gate_from_config(&config);
    let guest_tools = crate::tools::guest_registry::permitted_tools(&registry, &gate);
    assert!(
        guest_tools
            .iter()
            .any(|tool| tool.name() == "skill_greeter_greet"),
        "a guest granted the skill's tool by name did not reach it"
    );
}

// ── The channel doors apply the operator's `[[model_routes]]` ───────────────
//
// A `[[model_routes]]` table maps a hint to a provider and a model. Every door
// that builds a provider for an agent turn has to build it through the routed
// factory with that table, or a `hint:` model reaches the provider as a literal
// model name and the answer names a model that does not exist.

/// A primary provider that points at a dead local endpoint.
///
/// A turn must NOT reach the primary when the route names another provider: a
/// primary that answered would hide a turn that went the wrong way. This one
/// fails instead — and nothing leaves the machine either way.
const DEAD_PRIMARY: &str = "custom:http://127.0.0.1:9";

/// The route the operator wrote: `hint:fast` goes to the recording provider,
/// as the model `routed-model`.
fn fast_route() -> crate::config::ModelRouteConfig {
    crate::config::ModelRouteConfig {
        hint: "fast".to_string(),
        provider: "test-recording".to_string(),
        model: "routed-model".to_string(),
        api_key: None,
    }
}

/// A config whose default model is `model`, with the route table that resolves
/// `hint:fast`, and one attempt per provider.
///
/// One attempt, because what these tests are about is WHICH provider is asked,
/// not how often a failure is retried.
fn routing_config(workspace: &std::path::Path, model: &str) -> crate::config::Config {
    let mut config = crate::config::Config::default();
    config.workspace_dir = workspace.to_path_buf();
    config.default_provider = Some(DEAD_PRIMARY.to_string());
    config.default_model = Some(model.to_string());
    config.model_routes = vec![fast_route()];
    config.reliability.provider_retries = 0;
    config
}

/// The boot door builds its provider through the routed factory, so the
/// operator's `[[model_routes]]` decide which provider and which model the
/// turn reaches. Before this the door sent the literal string `hint:fast` to
/// the primary as a model name, and the answer named a model that does not
/// exist.
#[tokio::test]
async fn the_channel_boot_door_reaches_the_provider_and_model_the_hint_names() {
    // The recording provider counts its calls in one process-wide place,
    // so the tests that read it run one at a time.
    let _recording = crate::providers::tests::RECORDING_LOCK.lock().await;
    let (_env, _audit) = crate::test_env::redirect_audit_temp().await;
    let home = TempDir::new().expect("temp home");
    let config_dir = TempDir::new().expect("temp config dir");
    let workspace = TempDir::new().expect("temp workspace");
    let _home = crate::test_env::HomeGuard::set(home.path());
    let _config_dir = crate::test_env::EnvGuard::set("RANTAICLAW_CONFIG_DIR", config_dir.path());
    crate::providers::tests::RecordingProvider::reset();

    let mut config = routing_config(workspace.path(), "hint:fast");
    config.config_path = config_dir.path().join("config.toml");
    // A configured channel is what makes the runtime exist at all.
    config.channels_config.telegram = Some(crate::config::TelegramConfig {
        bot_token: "111111111:not-a-real-token".into(),
        allowed_users: vec!["*".into()],
        stream_mode: crate::config::StreamMode::default(),
        draft_update_interval_ms: 1000,
        interrupt_on_new_message: false,
        mention_only: false,
    });

    let runtime = build_channel_runtime(&config, None)
        .await
        .expect("the runtime builds")
        .expect("a configured channel means a runtime");

    runtime
        .ctx
        .provider
        .simple_chat("hello", "hint:fast", 0.0)
        .await
        .expect("the turn reaches the route");

    assert_eq!(
        crate::providers::tests::RecordingProvider::calls(),
        1,
        "the turn must reach the provider the route names"
    );
    let call = crate::providers::tests::RecordingProvider::last_call()
        .expect("the routed provider saw the turn");
    assert_eq!(
        call.model, "routed-model",
        "the turn must carry the model the route names, not the hint"
    );
}

/// A channel runtime context whose per-message door builds a provider whose
/// PRIMARY is the dead endpoint, with the route table that resolves
/// `hint:fast`.
///
/// `ctx.default_provider` names a provider that is never asked for, on
/// purpose: `get_or_create_provider` answers the boot provider when the
/// requested name matches `ctx.default_provider`, so the BUILD path is only
/// reachable with a name that differs from it.
fn routing_test_ctx(
    dir: &std::path::Path,
    api_key: Option<String>,
    routes: Vec<crate::config::ModelRouteConfig>,
) -> ChannelRuntimeContext {
    let defaults = ChannelRuntimeDefaults {
        default_provider: DEAD_PRIMARY.to_string(),
        model: "hint:fast".to_string(),
        temperature: 0.0,
        api_key: api_key.clone(),
        provider_api_keys: Arc::new(HashMap::new()),
        model_routes: Arc::new(routes),
        api_url: None,
        reliability: crate::config::ReliabilityConfig::default(),
        approval_owners: Arc::new(Vec::new()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        allowed_commands: Arc::new(Vec::new()),
        autonomy_level: crate::security::AutonomyLevel::Supervised,
        autonomy_preset: None,
        allowlists: Arc::new(HashMap::new()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        max_tool_iterations: 5,
        min_relevance_score: 0.0,
        autonomous_tools: false,
        mention_only: Arc::new(HashMap::new()),
        thread_replies: Arc::new(HashMap::new()),
    };
    ChannelRuntimeContext {
        runtime_config: Arc::new(Mutex::new(routing::RuntimeConfigSlot {
            state: Some(routing::RuntimeConfigState {
                defaults,
                last_applied_stamp: None,
                last_reload_error: None,
            }),
            ..routing::RuntimeConfigSlot::default()
        })),
        channels_by_name: Arc::new(HashMap::new()),
        provider: Arc::new(DummyProvider),
        default_provider: Arc::new("openrouter".to_string()),
        memory: Arc::new(NoopMemory),
        tools_registry: Arc::new(vec![]),
        observer: Arc::new(NoopObserver),
        owner_prompt: crate::channels::prompt::fixed_owner_prompt("test-system-prompt".to_string()),
        guest_system_prompt: Arc::new("test-system-prompt".to_string()),
        model: Arc::new("hint:fast".to_string()),
        temperature: 0.0,

        max_tool_iterations: 5,
        min_relevance_score: 0.0,
        conversation_histories: Arc::new(Mutex::new(HashMap::new())),
        history_store: None,
        session_store: None,
        ledger: None,
        provider_cache: Arc::new(Mutex::new(HashMap::new())),
        route_overrides: Arc::new(Mutex::new(HashMap::new())),
        api_key,
        api_url: None,
        reliability: Arc::new(crate::config::ReliabilityConfig::default()),
        provider_runtime_options: providers::ProviderRuntimeOptions {
            rantaiclaw_dir: Some(dir.to_path_buf()),
            ..providers::ProviderRuntimeOptions::default()
        },
        workspace_dir: Arc::new(std::env::temp_dir()),
        message_timeout_secs: CHANNEL_MESSAGE_TIMEOUT_SECS,
        interrupt_on_new_message: false,
        multimodal: crate::config::MultimodalConfig::default(),
        security: Arc::new(crate::security::SecurityPolicy::default()),
        channel_approval: None,
        approval_owners: Arc::new(Vec::new()),
        tool_approvals: Arc::new(crate::security::PendingApprovals::default()),
        guest_gate: Arc::new(crate::approval::GuestGate::new(&[], &[])),
        in_flight_counter: Arc::new(Mutex::new(HashMap::new())),
    }
}

/// The per-message door — the one the `/provider` command and the per-message
/// path use — builds its provider through the routed factory too, so the same
/// `[[model_routes]]` decide which provider and which model the turn reaches.
#[tokio::test]
async fn the_channel_per_message_door_reaches_the_provider_and_model_the_hint_names() {
    // The recording provider counts its calls in one process-wide place,
    // so the tests that read it run one at a time.
    let _recording = crate::providers::tests::RECORDING_LOCK.lock().await;
    let (_env, _audit) = crate::test_env::redirect_audit_temp().await;
    let home = TempDir::new().expect("temp home");
    let config_dir = TempDir::new().expect("temp config dir");
    let _home = crate::test_env::HomeGuard::set(home.path());
    let _config_dir = crate::test_env::EnvGuard::set("RANTAICLAW_CONFIG_DIR", config_dir.path());
    let dir = TempDir::new().expect("temp dir");
    crate::providers::tests::RecordingProvider::reset();

    let ctx = routing_test_ctx(dir.path(), None, vec![fast_route()]);
    let provider = routing::get_or_create_provider(&ctx, DEAD_PRIMARY)
        .await
        .expect("the provider builds");

    provider
        .simple_chat("hello", "hint:fast", 0.0)
        .await
        .expect("the turn reaches the route");

    assert_eq!(
        crate::providers::tests::RecordingProvider::calls(),
        1,
        "the turn must reach the provider the route names, not the dead primary"
    );
    let call = crate::providers::tests::RecordingProvider::last_call()
        .expect("the routed provider saw the turn");
    assert_eq!(
        call.model, "routed-model",
        "the turn must carry the model the route names, not the hint"
    );
}

/// Rule #191: a route that names a DIFFERENT provider, and carries no key of
/// its own, must never receive the primary provider's key. A key for one
/// endpoint sent to another is a credential leak.
#[tokio::test]
async fn a_channel_route_without_its_own_key_never_receives_the_primary_key() {
    // The recording provider counts its calls in one process-wide place,
    // so the tests that read it run one at a time.
    let _recording = crate::providers::tests::RECORDING_LOCK.lock().await;
    let (_env, _audit) = crate::test_env::redirect_audit_temp().await;
    // No credential may reach the route's provider from the environment
    // either, so the assertion below is about the primary's key and nothing
    // else.
    let _scrub = crate::test_env::CredentialEnvScrub::new();
    let home = TempDir::new().expect("temp home");
    let config_dir = TempDir::new().expect("temp config dir");
    let _home = crate::test_env::HomeGuard::set(home.path());
    let _config_dir = crate::test_env::EnvGuard::set("RANTAICLAW_CONFIG_DIR", config_dir.path());
    let dir = TempDir::new().expect("temp dir");
    crate::providers::tests::RecordingProvider::reset();

    let ctx = routing_test_ctx(
        dir.path(),
        Some("primary-secret-key".to_string()),
        vec![fast_route()],
    );
    let provider = routing::get_or_create_provider(&ctx, DEAD_PRIMARY)
        .await
        .expect("the provider builds");

    provider
        .simple_chat("hello", "hint:fast", 0.0)
        .await
        .expect("the turn reaches the route");

    let call = crate::providers::tests::RecordingProvider::last_call()
        .expect("the routed provider saw the turn");
    assert_eq!(call.model, "routed-model");
    assert_ne!(
        call.credential.as_deref(),
        Some("primary-secret-key"),
        "a route without its own key must not receive the primary's key"
    );
    assert_eq!(
        call.credential, None,
        "the route's provider must be built with no credential at all"
    );
}

/// The hot-reload door rebuilds the default provider through the routed
/// factory, so a route the operator added to `config.toml` takes effect on the
/// next message.
#[tokio::test]
async fn a_channel_reload_that_adds_a_route_makes_the_next_turn_use_it() {
    // The recording provider counts its calls in one process-wide place,
    // so the tests that read it run one at a time.
    let _recording = crate::providers::tests::RECORDING_LOCK.lock().await;
    let (_env, _audit) = crate::test_env::redirect_audit_temp().await;
    // The shared resource: the process-global proxy client cache.
    let _proxy_state = crate::test_proxy::PROXY_STATE_LOCK.lock().await;
    // The environment may name a provider or a model of its own, and the
    // reload reads the environment over the file — so the file must be what
    // this test is about.
    let _scrub = crate::test_env::CredentialEnvScrub::new();
    let _model_env = crate::test_env::EnvGuard::unset("RANTAICLAW_MODEL");
    let _model_env = crate::test_env::EnvGuard::unset("MODEL");
    let _provider_env = crate::test_env::EnvGuard::unset("RANTAICLAW_PROVIDER");
    let _provider_env = crate::test_env::EnvGuard::unset("PROVIDER");
    let home = TempDir::new().expect("temp home");
    let config_dir = TempDir::new().expect("temp config dir");
    let _home = crate::test_env::HomeGuard::set(home.path());
    let _config_dir = crate::test_env::EnvGuard::set("RANTAICLAW_CONFIG_DIR", config_dir.path());
    let dir = TempDir::new().expect("temp dir");
    let config_path = dir.path().join("config.toml");
    crate::providers::tests::RecordingProvider::reset();

    // The config, with or without the route table.
    let write_config = |with_route: bool| {
        let mut config = crate::config::Config::default();
        config.default_provider = Some("test-recording".to_string());
        config.default_model = Some("hint:fast".to_string());
        if with_route {
            config.model_routes = vec![fast_route()];
        }
        config.reliability.provider_retries = 0;
        std::fs::write(
            &config_path,
            toml::to_string(&config).expect("serialize config"),
        )
        .expect("write config");
    };

    let ctx = routing_test_ctx(dir.path(), None, Vec::new());

    // First apply: a config with NO route table. The provider the reload
    // builds has nothing to resolve a hint against, so the hint is refused
    // before any request.
    write_config(false);
    routing::maybe_apply_runtime_config_update(&ctx)
        .await
        .expect("initial apply");

    let without_route = {
        ctx.provider_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get("test-recording")
            .cloned()
            .expect("the reload built the provider")
    };
    let refusal = without_route
        .simple_chat("hello", "hint:fast", 0.0)
        .await
        .expect_err("a hint with no route table is refused");
    assert!(
        refusal
            .to_string()
            .contains(crate::providers::router::NO_ROUTES_REFUSAL),
        "{refusal}"
    );
    assert_eq!(
        crate::providers::tests::RecordingProvider::calls(),
        0,
        "a refused hint must not reach a provider"
    );
    assert!(
        routing::runtime_defaults_snapshot(&ctx)
            .model_routes
            .is_empty(),
        "a config with no route table applies no routes"
    );

    // Second apply: the operator ADDS the route. The stamp changed, so the
    // reload runs and rebuilds the provider — this time as a router.
    std::thread::sleep(std::time::Duration::from_millis(10));
    write_config(true);
    routing::maybe_apply_runtime_config_update(&ctx)
        .await
        .expect("reload apply");

    let defaults = routing::runtime_defaults_snapshot(&ctx);
    assert_eq!(
        defaults.model_routes.len(),
        1,
        "the reloaded defaults carry the route the operator added"
    );
    assert_eq!(defaults.model_routes[0].hint, "fast");
    assert_eq!(defaults.model_routes[0].model, "routed-model");

    let with_route = {
        ctx.provider_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get("test-recording")
            .cloned()
            .expect("the reload built the provider")
    };
    with_route
        .simple_chat("hello", "hint:fast", 0.0)
        .await
        .expect("the turn reaches the route");

    assert_eq!(
        crate::providers::tests::RecordingProvider::calls(),
        1,
        "the turn must reach the provider the added route names"
    );
    let call = crate::providers::tests::RecordingProvider::last_call()
        .expect("the routed provider saw the turn");
    assert_eq!(
        call.model, "routed-model",
        "the turn must carry the model the added route names, not the hint"
    );
}
