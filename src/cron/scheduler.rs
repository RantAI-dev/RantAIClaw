use crate::channels::conversation::ConversationKey;
use crate::channels::SendMessage;
use crate::config::Config;
use crate::cron::{
    due_jobs, next_run_for_schedule, record_last_run, remove_job_by_scheduler,
    reschedule_after_run, update_job_by_scheduler, CronJob, CronJobPatch, DeliveryConfig, JobType,
    Schedule,
};
use crate::memory::MemoryView;
use crate::security::SecurityPolicy;
use anyhow::Result;
use chrono::{DateTime, Utc};
use futures_util::{stream, StreamExt};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use tokio::process::Command;
use tokio::time::{self, Duration};

const MIN_POLL_SECONDS: u64 = 5;
const SHELL_JOB_TIMEOUT_SECS: u64 = 120;
const AGENT_JOB_TIMEOUT_SECS: u64 = 600;
const SCHEDULER_COMPONENT: &str = "scheduler";

/// Process-wide set of cron job ids currently executing, shared by BOTH the
/// scheduled poll loop and every manual force-run entry point. A single registry
/// lets a manual "run now" see that a scheduled tick (or a second click) is
/// already running the same job, and refuse to double-execute.
fn in_flight_registry() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static REGISTRY: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> =
        std::sync::OnceLock::new();
    REGISTRY.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()))
}

/// RAII claim on the in-flight registry. Removing the id on `Drop` releases the
/// claim even if the job panics or is cancelled — a post-`await` `remove()` would
/// leak it on any early exit.
struct InFlightGuard {
    id: String,
}

impl InFlightGuard {
    /// Claim `id`. Returns `None` if it is already claimed (still running).
    fn claim(id: &str) -> Option<Self> {
        let mut set = in_flight_registry()
            .lock()
            .expect("in-flight lock poisoned");
        if set.insert(id.to_string()) {
            Some(Self { id: id.to_string() })
        } else {
            None
        }
    }
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        if let Ok(mut set) = in_flight_registry().lock() {
            set.remove(&self.id);
        }
    }
}

pub async fn run(
    config: Config,
    // The process's observer in daemon mode. Cron jobs are agent runs, and an
    // agent run that builds its own registry reports into one nothing scrapes.
    observer: Option<Arc<dyn crate::observability::Observer>>,
    // The daemon's live channel registry, populated by `start_channels_with_cancellation`
    // after the channel runtime is up. Cron delivery prefers the live channel so
    // WhatsApp Web can send through the wa-rs client `listen` already opened and
    // HTTP senders reuse the listener's connection state. `None` when no daemon
    // runtime is around (a `rantaiclaw cron run` from a script) — the HTTP
    // senders fall back to `factory::build_one`; WhatsApp Web has no fallback.
    channels: crate::channels::ChannelsRegistry,
) -> Result<()> {
    let poll_secs = config.reliability.scheduler_poll_secs.max(MIN_POLL_SECONDS);
    let mut interval = time::interval(Duration::from_secs(poll_secs));
    interval.set_missed_tick_behavior(time::MissedTickBehavior::Skip);
    let security = Arc::new(SecurityPolicy::from_config(
        &config.autonomy,
        &config.workspace_dir,
    ));

    // One MCP pool for the scheduler's whole life. Every job that needs an MCP
    // tool shares these server processes; connecting per job would spawn a
    // child process per scheduled run, which is the mistake #697 fixed for the
    // gateway. The pool reconnects itself when `mcp_servers` changes, so a
    // config edit mid-cycle is picked up without restarting the daemon.
    let mcp = Arc::new(crate::mcp::discover::McpPoolHandle::default());

    crate::health::mark_component_ok(SCHEDULER_COMPONENT);

    // Due-job batches run on their own tasks so a slow or hung job can never
    // stall interval.tick(). The JoinSet is owned by `run`: when the daemon
    // aborts the scheduler task the set drops and all batch tasks abort with it
    // (a bare tokio::spawn would detach them and leak across shutdown).
    let mut batches: tokio::task::JoinSet<()> = tokio::task::JoinSet::new();

    // The tick works against `working`, refreshed from disk each cycle so an
    // operator editing scheduler/cron/channel config (or rotating a delivery
    // token) reaches scheduled jobs without a daemon restart — the same reload
    // that already keeps `security` (autonomy) current. Only the poll interval
    // stays fixed at its boot value.
    let mut working = config;

    // Seed the reload gate from the boot config: the path the daemon loaded
    // and that path's fingerprint. The first tick is therefore quiet when
    // nothing has changed since boot; a real edit before the first tick still
    // reloads because the fingerprint (or, with a workspace marker switched,
    // the resolved path) has moved.
    let mut last_loaded_path = working.config_path.clone();
    let mut last_fingerprint = crate::config::fingerprint::fingerprint_file(&last_loaded_path);

    loop {
        interval.tick().await;
        // Keep scheduler liveness fresh even when there are no due jobs, and even
        // while a previous batch is still running on its own task.
        crate::health::mark_component_ok(SCHEDULER_COMPONENT);

        // Reap finished batch tasks so the set doesn't grow unbounded.
        while let Some(res) = batches.try_join_next() {
            if let Err(e) = res {
                if e.is_panic() {
                    tracing::error!("Scheduler batch task panicked: {e}");
                }
            }
        }

        // Refresh the config half once per poll tick. The scheduler is a
        // long-lived task built at daemon start, so without this an operator
        // tightening autonomy would not reach scheduled jobs until a restart —
        // exactly the surface where nobody is watching. Cost is one fingerprint
        // read on a quiet host, one full load on an edited config.
        refresh_working_config(
            &security,
            &mut working,
            &mut last_loaded_path,
            &mut last_fingerprint,
        )
        .await;

        // One `now` for the whole tick — the poll query and the staleness gate
        // must agree on the current instant.
        let now = Utc::now();

        // rusqlite is blocking file I/O; run the poll query off the async worker
        // so a lock stall can't park a runtime thread shared with gateway/channel
        // work. Clone `working` in — it is reused below to spawn the batch.
        let jobs = {
            let cfg = working.clone();
            match tokio::task::spawn_blocking(move || due_jobs(&cfg, now)).await {
                Ok(Ok(jobs)) => jobs,
                Ok(Err(e)) => {
                    crate::health::mark_component_error(SCHEDULER_COMPONENT, e.to_string());
                    tracing::warn!("Scheduler query failed: {e}");
                    continue;
                }
                Err(e) => {
                    crate::health::mark_component_error(SCHEDULER_COMPONENT, e.to_string());
                    tracing::warn!("Scheduler due_jobs task failed: {e}");
                    continue;
                }
            }
        };

        // Coalesce catch-up: a due job fires at most once (reschedule re-anchors
        // forward). But a job whose `next_run` is older than max_catchup_age_secs
        // is stale — skip it (don't fire "late" on restart), re-anchoring forward
        // and logging. These are cheap single-row writes and only occur after a
        // downtime, so they run inline on the poll task.
        let max_age = working.cron.max_catchup_age_secs;
        let (jobs, stale): (Vec<CronJob>, Vec<CronJob>) = jobs
            .into_iter()
            .partition(|j| !crate::cron::is_run_stale(j.next_run, now, max_age));
        for job in &stale {
            tracing::warn!(
                target: "scheduler",
                job_id = %job.id,
                next_run = %job.next_run.to_rfc3339(),
                "skipping stale cron run (older than max_catchup_age_secs); re-anchoring, not firing"
            );
            if let Err(e) = crate::cron::skip_stale_run(&working, job, now) {
                tracing::warn!(
                    target: "scheduler",
                    job_id = %job.id,
                    error = %e,
                    "failed to re-anchor stale cron job"
                );
            }
        }

        if jobs.is_empty() {
            continue;
        }

        // Spawn the batch so a slow/hung job can never stall the poll cadence.
        // The process-wide in-flight registry still prevents a job from a
        // still-running earlier batch from being run again. The batch carries the
        // freshly reloaded `working` config, so scheduler/cron/channel edits reach
        // this cycle's jobs.
        let config = working.clone();
        let security = Arc::clone(&security);
        let batch_observer = observer.clone();
        let batch_mcp = Arc::clone(&mcp);
        let batch_channels = channels.clone();
        batches.spawn(async move {
            process_due_jobs(
                &config,
                &security,
                jobs,
                SCHEDULER_COMPONENT,
                batch_observer.as_ref(),
                Some(&batch_mcp),
                &batch_channels,
            )
            .await;
        });
    }
}

pub async fn execute_job_now(
    config: &Config,
    security: &SecurityPolicy,
    job: &CronJob,
    observer: Option<&Arc<dyn crate::observability::Observer>>,
    mcp: Option<&Arc<crate::mcp::discover::McpPoolHandle>>,
) -> (bool, String, Vec<AttemptOutcome>) {
    execute_job_with_retry(config, security, job, observer, mcp).await
}

/// Force-run a job now: execute + record run history + update
/// `last_run`/`last_status`/`last_output`. Unlike the scheduled path this does
/// NOT reschedule, auto-delete one-shots, or run delivery — a manual run is for
/// testing and must not shift the schedule or consume a one-shot. Callers must
/// enforce their own security/approval gate before calling.
pub async fn run_job_manual(
    config: &Config,
    security: &SecurityPolicy,
    job: &CronJob,
    observer: Option<&Arc<dyn crate::observability::Observer>>,
    mcp: Option<&Arc<crate::mcp::discover::McpPoolHandle>>,
) -> (bool, String) {
    let outcome = run_job_manual_outcome(config, security, job, observer, mcp).await;
    (outcome.success, outcome.output)
}

/// What a manual run reports to a caller that answers over HTTP. `success` and
/// `output` are the same pair `run_job_manual` returns. The extra field lets
/// the caller tell a rejected provider credential from any other failure.
pub struct ManualRunOutcome {
    pub success: bool,
    pub output: String,
    /// `Some` when the run's last attempt failed because the provider rejected
    /// the credential: the sentence naming the provider and the status. It comes
    /// from the typed error, never from `output`.
    pub provider_auth_sentence: Option<String>,
    /// `Some` when the run's last attempt failed because the provider has no
    /// key configured: the sentence naming the provider and the setting to
    /// fill in. It comes from the typed error, never from `output`.
    pub provider_key_missing_sentence: Option<String>,
}

/// The manual run behind `run_job_manual`, with the typed failure kept.
/// Records the run exactly as `run_job_manual` does.
pub async fn run_job_manual_outcome(
    config: &Config,
    security: &SecurityPolicy,
    job: &CronJob,
    observer: Option<&Arc<dyn crate::observability::Observer>>,
    mcp: Option<&Arc<crate::mcp::discover::McpPoolHandle>>,
) -> ManualRunOutcome {
    // Claim the shared in-flight registry so a second "run now" (or an overlapping
    // scheduled tick) can't double-execute the same job. The guard releases the
    // claim on drop, including on panic/cancel. An already-running job returns a
    // clear message and records no run row (it never executed).
    let Some(_guard) = InFlightGuard::claim(&job.id) else {
        return ManualRunOutcome {
            success: false,
            output: format!("cron job '{}' is already running", job.id),
            provider_auth_sentence: None,
            provider_key_missing_sentence: None,
        };
    };
    let (success, output, attempts) = execute_job_now(config, security, job, observer, mcp).await;
    // Record each attempt as its own row (a manual run does not deliver).
    for a in &attempts {
        record_attempt(config, &job.id, a).await;
    }
    let finished_at = attempts.last().map_or_else(Utc::now, |a| a.finished_at);
    if let Err(e) = record_last_run(config, &job.id, finished_at, success, &output) {
        tracing::warn!(job_id = %job.id, error = %e, "failed to record cron last-run fields");
    }
    // The last attempt is the run's answer, so only its failure can name a
    // rejected credential or a missing key. An earlier attempt that failed
    // does not.
    let provider_auth_sentence = if success {
        None
    } else {
        attempts
            .last()
            .and_then(|a| a.provider_auth_sentence.clone())
    };
    let provider_key_missing_sentence = if success {
        None
    } else {
        attempts
            .last()
            .and_then(|a| a.provider_key_missing_sentence.clone())
    };
    ManualRunOutcome {
        success,
        output,
        provider_auth_sentence,
        provider_key_missing_sentence,
    }
}

/// One execution attempt of a cron job, with its own timing and outcome. The
/// scheduler records each as a separate run-history row so a retried job shows
/// the real `error, error, ok` sequence and each `duration_ms` reflects only
/// that attempt's execution — not the backoff sleeps between attempts. `pub`
/// because it appears in the return type of the `pub` `execute_job_now`.
pub struct AttemptOutcome {
    attempt: u32,
    started_at: DateTime<Utc>,
    finished_at: DateTime<Utc>,
    success: bool,
    output: String,
    /// Set when this attempt failed because the provider rejected the
    /// credential: the sentence naming the provider and the status, taken from
    /// the typed error. `None` for every other attempt.
    provider_auth_sentence: Option<String>,
    /// Set when this attempt failed because the provider has no key
    /// configured: the sentence naming the provider and the setting to fill
    /// in, taken from the typed error. `None` for every other attempt.
    provider_key_missing_sentence: Option<String>,
}

async fn execute_job_with_retry(
    config: &Config,
    security: &SecurityPolicy,
    job: &CronJob,
    observer: Option<&Arc<dyn crate::observability::Observer>>,
    mcp: Option<&Arc<crate::mcp::discover::McpPoolHandle>>,
) -> (bool, String, Vec<AttemptOutcome>) {
    let mut attempts = Vec::new();
    let mut last_output = String::new();
    let retries = config.reliability.scheduler_retries;
    let mut backoff_ms = config.reliability.provider_backoff_ms.max(200);

    for attempt in 0..=retries {
        let started_at = Utc::now();
        let (success, output, provider_auth_sentence, provider_key_missing_sentence) =
            match job.job_type {
                JobType::Shell => {
                    let (success, output) = run_job_command(config, security, job).await;
                    (success, output, None, None)
                }
                JobType::Agent => {
                    with_timeout(
                        Duration::from_secs(AGENT_JOB_TIMEOUT_SECS),
                        run_agent_job(config, security, job, observer, mcp),
                    )
                    .await
                }
            };
        let finished_at = Utc::now();
        // A rejected credential or a missing key cannot change on a retry, so
        // neither is retried.
        let auth_rejected =
            provider_auth_sentence.is_some() || provider_key_missing_sentence.is_some();
        attempts.push(AttemptOutcome {
            attempt: attempt + 1,
            started_at,
            finished_at,
            success,
            output: output.clone(),
            provider_auth_sentence,
            provider_key_missing_sentence,
        });
        last_output = output;

        if success {
            return (true, last_output, attempts);
        }

        if last_output.starts_with("blocked by security policy:") {
            // Deterministic policy violations are not retryable.
            return (false, last_output, attempts);
        }

        if auth_rejected {
            // A provider that rejected the credential will reject it again:
            // a retry cannot heal a wrong key. Stop after this attempt, on
            // the manual and scheduled paths alike.
            return (false, last_output, attempts);
        }

        if attempt < retries {
            let jitter_ms = u64::from(Utc::now().timestamp_subsec_millis() % 250);
            time::sleep(Duration::from_millis(backoff_ms + jitter_ms)).await;
            backoff_ms = (backoff_ms.saturating_mul(2)).min(30_000);
        }
    }

    (false, last_output, attempts)
}

async fn process_due_jobs(
    config: &Config,
    security: &Arc<SecurityPolicy>,
    jobs: Vec<CronJob>,
    component: &str,
    observer: Option<&Arc<dyn crate::observability::Observer>>,
    mcp: Option<&Arc<crate::mcp::discover::McpPoolHandle>>,
    channels: &crate::channels::ChannelsRegistry,
) {
    // Refresh scheduler health on every successful poll cycle, including idle cycles.
    crate::health::mark_component_ok(component);

    let max_concurrent = config.scheduler.max_concurrent.max(1);
    let mut in_flight_stream = stream::iter(jobs.into_iter().map(|job| {
        let config = config.clone();
        let security = Arc::clone(security);
        let component = component.to_owned();
        let obs = observer.cloned();
        let pool = mcp.cloned();
        let channels = channels.clone();
        async move {
            // Claim the job on the process-wide registry; skip if a previous
            // (long-running) invocation — scheduled or manual — is still going,
            // so a job slower than the poll interval isn't run concurrently. The
            // guard releases the claim on drop, including on panic/cancel.
            let Some(_guard) = InFlightGuard::claim(&job.id) else {
                tracing::warn!(
                    "Scheduler job '{}' still running from a previous tick; skipping this cycle",
                    job.id
                );
                return (job.id.clone(), true);
            };
            execute_and_persist_job(
                &config,
                security.as_ref(),
                &job,
                &component,
                obs.as_ref(),
                pool.as_ref(),
                &channels,
            )
            .await
        }
    }))
    .buffer_unordered(max_concurrent);

    while let Some((job_id, success)) = in_flight_stream.next().await {
        if !success {
            tracing::warn!("Scheduler job '{job_id}' failed");
        }
    }
}

async fn execute_and_persist_job(
    config: &Config,
    security: &SecurityPolicy,
    job: &CronJob,
    component: &str,
    observer: Option<&Arc<dyn crate::observability::Observer>>,
    mcp: Option<&Arc<crate::mcp::discover::McpPoolHandle>>,
    channels: &crate::channels::ChannelsRegistry,
) -> (String, bool) {
    crate::health::mark_component_ok(component);
    warn_if_high_frequency_agent_job(job);

    let (success, output, attempts) =
        execute_job_with_retry(config, security, job, observer, mcp).await;
    let success = persist_job_result(config, job, success, &output, &attempts, channels).await;

    (job.id.clone(), success)
}

/// Reload `working` from disk only when the resolved config path or its
/// fingerprint has changed since the last load. The scheduler calls this
/// every poll tick (15 s by default): on a quiet host the resolved path and
/// its fingerprint match what we already have, so the call becomes a
/// fingerprint compare that emits one DEBUG line and skips the full
/// `load_or_init` (migration, decrypt, env-override, profile resolution).
/// A real edit forces a reload, the `Config::load_or_init` INFO line stays,
/// and the new autonomy is applied to `security` so the next batch runs
/// under the freshest policy. A load failure keeps the previous config —
/// never a permissive default.
pub(crate) async fn refresh_working_config(
    security: &Arc<SecurityPolicy>,
    working: &mut Config,
    last_loaded_path: &mut PathBuf,
    last_fingerprint: &mut String,
) {
    let resolved_path = match Config::resolve_active_paths().await {
        Ok((path, _workspace)) => path,
        Err(e) => {
            tracing::warn!(
                target: "scheduler",
                error = %e,
                "config reload skipped: could not resolve active config path"
            );
            return;
        }
    };
    let fresh_fp = crate::config::fingerprint::fingerprint_file(&resolved_path);
    if resolved_path == *last_loaded_path && fresh_fp == *last_fingerprint {
        tracing::debug!(
            target: "scheduler",
            path = %resolved_path.display(),
            "config unchanged; keeping the previously applied config"
        );
        return;
    }
    match Config::load_or_init().await {
        Ok(cfg) => {
            // Use the path the loader actually loaded from — it re-resolves
            // HOME/env/workspace-marker — so a future compare does not race
            // against a marker that flipped between the two resolutions.
            let loaded_path = cfg.config_path.clone();
            let loaded_fp = crate::config::fingerprint::fingerprint_file(&loaded_path);
            security.apply_config(&cfg.autonomy);
            *last_loaded_path = loaded_path;
            *last_fingerprint = loaded_fp;
            *working = cfg;
        }
        Err(e) => {
            tracing::warn!(
                target: "scheduler",
                error = %e,
                "config reload failed; keeping the previously applied config for this tick"
            );
        }
    }
}

/// The memory view a job's run gets.
///
/// A job created from a chat reads that chat and nothing else, for `main` and
/// `isolated` alike: the chat's conversation key, built the way channel
/// dispatch builds it from the same channel and reply target, so the job reads
/// the place the chat writes to. `origin_chat` is the reply target and carries
/// no thread, so a job created in a thread reads the chat's own conversation.
///
/// A job with no origin was made by the operator from the TUI, the console or
/// the CLI, so it reads all of memory whatever its `session_target`. That
/// includes notes scoped to other conversations, and `USER.md` and `MEMORY.md`
/// in its prompt. A narrower view for the default `isolated` target would strip
/// them from every job the operator schedules.
///
/// A job with half an origin names no chat, so it reads nothing. That is the
/// fail-closed answer for a row the tools do not write.
/// Rebuild the per-job view from the three origin columns. The columns were
/// written by `cron_origin_for_view` from the dispatcher's
/// `ConversationKey::resolve()` string, so the rebuild uses the same shape
/// (surface / sender / thread) — with the thread passed through, the rebuilt
/// place is byte-equal to the one that created the job. A job created in a
/// Slack thread keeps its thread; a job created in a Telegram forum topic
/// keeps its topic id. Legacy rows pre-dating the `origin_thread` column
/// carry `None` here, which is exactly the pre-fix behaviour (no thread).
fn memory_view_for(job: &CronJob) -> Option<MemoryView> {
    let channel = job.origin_channel.as_deref().filter(|c| !c.is_empty());
    let sender = job.origin_chat.as_deref().filter(|c| !c.is_empty());
    let thread = job.origin_thread.as_deref().filter(|t| !t.is_empty());
    match (channel, sender) {
        (Some(channel), Some(sender)) => Some(MemoryView::Only(
            ConversationKey::new(channel, sender)
                .in_thread(thread)
                .resolve(),
        )),
        (None, None) => Some(MemoryView::All),
        (Some(_), None) | (None, Some(_)) => None,
    }
}

async fn run_agent_job(
    config: &Config,
    security: &SecurityPolicy,
    job: &CronJob,
    observer: Option<&Arc<dyn crate::observability::Observer>>,
    mcp: Option<&Arc<crate::mcp::discover::McpPoolHandle>>,
) -> (bool, String, Option<String>, Option<String>) {
    if !security.can_act() {
        return (
            false,
            "blocked by security policy: autonomy is read-only".to_string(),
            None,
            None,
        );
    }

    if security.is_rate_limited() {
        return (
            false,
            "blocked by security policy: rate limit exceeded".to_string(),
            None,
            None,
        );
    }

    if !security.record_action() {
        return (
            false,
            "blocked by security policy: action budget exhausted".to_string(),
            None,
            None,
        );
    }
    let name = job.name.clone().unwrap_or_else(|| "cron-job".to_string());
    let prompt = job.prompt.clone().unwrap_or_default();
    let prefixed_prompt = format!("[cron:{} {name}] {prompt}", job.id);
    let model_override = job.model.clone();

    let memory_view = memory_view_for(job);

    // Box the agent future: `crate::agent::run_with_scope` is a ~27KB future and
    // is awaited transitively across the whole cron execution chain
    // (execute_job_with_retry → execute_job_now/run_job_manual/
    // execute_and_persist_job). Boxing it once here keeps every enclosing future
    // off the poll-loop stack (clippy::large_futures).
    // `tokio::io::BufReader::new(tokio::io::stdin())` is
    // `AsyncBufRead + Unpin + Send`, so the future carrying it can run on
    // the multi-threaded runtime. The scheduler always passes
    // `Some(prefixed_prompt)`, so the REPL branch is never reached and the
    // reader is unused.
    let mut stdin = tokio::io::BufReader::new(tokio::io::stdin());
    let run_result = Box::pin(crate::agent::run_with_scope(
        config.clone(),
        Some(prefixed_prompt),
        None,
        model_override,
        config.default_temperature,
        "scheduler",
        memory_view,
        observer.cloned(),
        mcp.cloned(),
        // The scheduler runs under the daemon, where stdout is the journal;
        // the reply reaches the operator through the delivery path and the run
        // record, never through `println!`.
        true,
        // The scheduler always passes `Some(prefixed_prompt)`, so the REPL
        // branch is never reached and the reader is unused. `stdin` is the
        // safe default — any `AsyncBufRead + Unpin + Send` would satisfy
        // the type.
        &mut stdin,
    ))
    .await;

    match run_result {
        Ok(response) => (
            true,
            if response.trim().is_empty() {
                "agent job executed".to_string()
            } else {
                response
            },
            None,
            None,
        ),
        Err(e) => {
            // The typed error is read here, before it is flattened into text.
            let provider_auth_sentence = crate::providers::provider_auth_failure_sentence(&e);
            let provider_key_missing_sentence = crate::providers::provider_key_missing_sentence(&e);
            (
                false,
                format!("agent job failed: {e}"),
                provider_auth_sentence,
                provider_key_missing_sentence,
            )
        }
    }
}

/// Record one execution attempt as its own run-history row, off the async
/// worker (rusqlite is blocking). A history-write failure is logged, never
/// propagated — the job's outcome must not depend on it; a mid-run deletion of
/// the parent job row is called out distinctly.
async fn record_attempt(config: &Config, job_id: &str, a: &AttemptOutcome) {
    let cfg = config.clone();
    let jid = job_id.to_string();
    let status = run_status(a.success, &a.output);
    let out = a.output.clone();
    let (started, finished, attempt) = (a.started_at, a.finished_at, a.attempt);
    let duration_ms = (finished - started).num_milliseconds();
    match tokio::task::spawn_blocking(move || {
        crate::cron::record_run_attempt(
            &cfg,
            &jid,
            started,
            finished,
            status,
            Some(&out),
            duration_ms,
            attempt,
        )
    })
    .await
    {
        Ok(Ok(())) => {}
        Ok(Err(e)) => {
            if crate::cron::get_job(config, job_id).is_err() {
                tracing::warn!(job_id = %job_id, "cron job deleted while running; run history not recorded");
            } else {
                tracing::warn!(job_id = %job_id, error = %e, "failed to record cron run history");
            }
        }
        Err(e) => {
            tracing::warn!(job_id = %job_id, error = %e, "failed to join cron record_run task");
        }
    }
}

/// What to announce for a finished job, or `None` when nothing may be.
///
/// Only a job that actually succeeded and whose output is not a security
/// refusal is announced — a refused job's output is the rejected command text
/// plus policy internals, and announcing it verbatim leaks it into the
/// configured chat. The refusal check reads the RAW output because that is
/// what it was written against; what comes back is the prepared string.
///
/// The announcement channel may be a group chat, a louder audience than the
/// run history — which has been scrubbed and bounded since plan 175. This is
/// where both sinks stopped disagreeing.
fn announcement_for(success: bool, output: &str) -> Option<String> {
    if !success || is_security_refusal(output) {
        return None;
    }
    Some(crate::cron::store::prepare_cron_output(output))
}

async fn persist_job_result(
    config: &Config,
    job: &CronJob,
    success: bool,
    output: &str,
    attempts: &[AttemptOutcome],
    channels: &crate::channels::ChannelsRegistry,
) -> bool {
    // The final attempt's finish time stamps last_run / reschedule below.
    let finished_at = attempts.last().map_or_else(Utc::now, |a| a.finished_at);

    // Record each EXECUTION attempt as its own run-history row — a retried job
    // now shows the real error,error,ok sequence and each duration_ms excludes
    // the backoff sleeps between attempts. `last_status` / the rows describe
    // whether the JOB ran — delivery is a separate concern and must never flip
    // this (a chat hiccup is not a job failure).
    for a in attempts {
        record_attempt(config, &job.id, a).await;
    }

    // Deliver only a job that actually succeeded and whose output is not a
    // security refusal. A refused job's output is the rejected command text +
    // policy internals; announcing it verbatim would leak it into the configured
    // chat. Delivery is best-effort: its failure is logged, never recorded as a
    // job error.
    match announcement_for(success, output) {
        Some(announced) => {
            if let Err(e) = deliver_if_configured(config, job, &announced, channels).await {
                if job.delivery.best_effort {
                    tracing::warn!("Cron delivery failed (best_effort): {e}");
                } else {
                    tracing::warn!("Cron delivery failed: {e}");
                }
            }
        }
        None if job.delivery.mode.eq_ignore_ascii_case("announce") => {
            // Announce was requested but withheld: never push failed/refused output
            // into chat. Stated once, without the raw output.
            tracing::warn!(
                "Cron job '{}' output withheld from delivery ({})",
                job.id,
                if is_security_refusal(output) {
                    "security refusal"
                } else {
                    "job failed"
                }
            );
        }
        None => {}
    }

    if is_one_shot(job) {
        if job.delete_after_run && success {
            let cfg = config.clone();
            let job_id = job.id.clone();
            match tokio::task::spawn_blocking(move || remove_job_by_scheduler(&cfg, &job_id)).await
            {
                Ok(Err(e)) => {
                    tracing::warn!("Failed to remove one-shot cron job after success: {e}");
                }
                Err(e) => tracing::warn!("Failed to join cron remove_job task: {e}"),
                Ok(Ok(())) => {}
            }
        } else {
            // Not opted into auto-delete (or it failed): keep the row for history
            // but disable it so the poller can't re-fire this already-past `At`.
            if let Err(e) = record_last_run(config, &job.id, finished_at, success, output) {
                tracing::warn!(job_id = %job.id, error = %e, "failed to record cron last-run fields");
            }
            let cfg = config.clone();
            let job_id = job.id.clone();
            match tokio::task::spawn_blocking(move || {
                update_job_by_scheduler(
                    &cfg,
                    &job_id,
                    CronJobPatch {
                        enabled: Some(false),
                        ..CronJobPatch::default()
                    },
                )
            })
            .await
            {
                Ok(Err(e)) => tracing::warn!("Failed to disable one-shot cron job: {e}"),
                Err(e) => tracing::warn!("Failed to join cron update_job task: {e}"),
                Ok(Ok(_)) => {}
            }
        }
        return success;
    }

    {
        let cfg = config.clone();
        let job_clone = job.clone();
        let out = output.to_string();
        match tokio::task::spawn_blocking(move || {
            reschedule_after_run(&cfg, &job_clone, success, &out)
        })
        .await
        {
            Ok(Err(e)) => tracing::warn!("Failed to persist scheduler run result: {e}"),
            Err(e) => tracing::warn!("Failed to join cron reschedule task: {e}"),
            Ok(Ok(())) => {}
        }
    }

    success
}

/// An `At` job fires exactly once — there is no "next" occurrence, so it must
/// never be rescheduled (its next_run would be the same, now-past, instant,
/// which the poller would re-select every cycle → infinite re-fire). After it
/// runs we either delete it (`delete_after_run` opt-in, on success) or disable
/// it (keeping the row for its run history).
fn is_one_shot(job: &CronJob) -> bool {
    matches!(job.schedule, Schedule::At { .. })
}

/// True when an *agent* job is scheduled more often than every 5 minutes. For
/// `Cron`, compares the gap between two CONSECUTIVE occurrences (`next(a)` after
/// `a`) — NOT `next(now)` vs `next(now + 1s)`, which return the same occurrence
/// unless one happens to fall in that 1-second window. That old comparison gave
/// a ~0 gap and warned on every cron agent job, including a daily `0 9 * * *`.
fn is_high_frequency_agent_job(job: &CronJob) -> bool {
    if !matches!(job.job_type, JobType::Agent) {
        return false;
    }
    match &job.schedule {
        Schedule::Every { every_ms } => *every_ms < 5 * 60 * 1000,
        Schedule::Cron { .. } => {
            let now = Utc::now();
            match next_run_for_schedule(&job.schedule, now) {
                Ok(a) => match next_run_for_schedule(&job.schedule, a) {
                    Ok(b) => (b - a).num_minutes() < 5,
                    Err(_) => false,
                },
                Err(_) => false,
            }
        }
        Schedule::At { .. } => false,
    }
}

fn warn_if_high_frequency_agent_job(job: &CronJob) {
    if is_high_frequency_agent_job(job) {
        tracing::warn!(
            "Cron agent job '{}' is scheduled more frequently than every 5 minutes",
            job.id
        );
    }
}

/// The scheduled path's security refusals (autonomy read-only, rate limit,
/// command not allowed, risk gate, forbidden path, budget) all begin with this
/// exact prefix (see `run_job_command_with_timeout`). Delivery must never push
/// such a string into a chat: it carries the rejected command text and policy
/// internals.
const SECURITY_REFUSAL_PREFIX: &str = "blocked by security policy:";

fn is_security_refusal(output: &str) -> bool {
    output.starts_with(SECURITY_REFUSAL_PREFIX)
}

/// The run-history status for an execution outcome. A policy refusal is recorded
/// as `"refused"` (not `"error"`) so an operator can tell a command that ran and
/// failed apart from one the security policy blocked before it ran. Also used by
/// the CLI `cron run` report so its label matches the recorded history status.
pub(crate) fn run_status(success: bool, output: &str) -> &'static str {
    if success {
        "ok"
    } else if is_security_refusal(output) {
        "refused"
    } else {
        "error"
    }
}

async fn deliver_if_configured(
    config: &Config,
    job: &CronJob,
    output: &str,
    channels: &crate::channels::ChannelsRegistry,
) -> Result<()> {
    let delivery: &DeliveryConfig = &job.delivery;
    if !delivery.mode.eq_ignore_ascii_case("announce") {
        return Ok(());
    }

    let channel = delivery
        .channel
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("delivery.channel is required for announce mode"))?;
    let target = delivery
        .to
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("delivery.to is required for announce mode"))?;
    // Fail-safe for jobs written before the creation-time gate (plan 173 Step 1)
    // or via a path it does not cover: never announce to an empty target.
    if target.trim().is_empty() {
        anyhow::bail!("delivery.to is empty; refusing to announce to an unspecified target");
    }

    // The gate is the catalog's `Supported` set. The store already refuses a
    // new or edited job naming a locked channel; this covers a job that reached
    // the database before that gate existed, or through some path that does
    // not sit in front of it. The list of keys `build_one` can construct is
    // the same set, so the next branch's fallback cannot pick up a channel
    // the gate rejected.
    let key = channel.to_ascii_lowercase();
    if let Some(locked_key) = crate::channels::locked_channel_key_for_provisioner(&key) {
        anyhow::bail!(
            "delivery.channel \"{locked_key}\" is {} and cannot receive scheduled announcements",
            crate::channels::ChannelSupport::UnderDevelopment.label()
        );
    }
    if !crate::channels::channel_supports_announce_delivery(&key) {
        anyhow::bail!("unsupported delivery channel: {key}");
    }

    // Prefer the live channel the daemon already built and connected.
    // WhatsApp Web, in particular, only sends after `listen` has set its wa-rs
    // client, so a freshly built instance would fail with "client not connected"
    // and a second instance opening the same session file would collide with
    // the live one. For HTTP-sending channels (Telegram, Discord, Slack,
    // WhatsApp Cloud, Lark, Mattermost) the live one is also better: it shares
    // the operator's per-channel state and the listener's webhook offsets.
    //
    // Fall back to a fresh build for the channels whose constructor only
    // touches the config (no live connection to clash with), e.g. a
    // `rantaiclaw cron run` from a script outside the daemon. WhatsApp Web has
    // no fallback — without the live runtime the delivery fails with a
    // sentence saying the daemon must be running.
    let channel_impl = if let Some(live) = channels.get(&key) {
        live
    } else if key == "whatsapp_web" {
        anyhow::bail!(
            "delivery.channel \"whatsapp_web\" needs the daemon: the wa-rs client is set \
             by listen() and is not available outside the running channel runtime. \
             Start the daemon or run `rantaiclaw service restart` and try again."
        );
    } else {
        // Build only the one channel this delivery needs — not the whole fleet
        // — and emit no construction-time warnings on this per-run path (the
        // Slack app_token note lives on the startup/doctor paths instead).
        let Some(channel_impl) = crate::channels::build_one(config, &key) else {
            anyhow::bail!("{key} channel not configured");
        };
        channel_impl
    };
    // The job's output is what the owner configured to be announced, so a
    // marker in it is an attachment the owner asked for.
    channel_impl
        .send(&SendMessage::new(output, target).allowing_attachments())
        .await?;

    Ok(())
}

fn is_env_assignment(word: &str) -> bool {
    word.contains('=')
        && word
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
}

fn strip_wrapping_quotes(token: &str) -> &str {
    token.trim_matches(|c| c == '"' || c == '\'')
}

fn forbidden_path_argument(security: &SecurityPolicy, command: &str) -> Option<String> {
    let mut normalized = command.to_string();
    for sep in ["&&", "||"] {
        normalized = normalized.replace(sep, "\x00");
    }
    for sep in ['\n', ';', '|'] {
        normalized = normalized.replace(sep, "\x00");
    }

    for segment in normalized.split('\x00') {
        let tokens: Vec<&str> = segment.split_whitespace().collect();
        if tokens.is_empty() {
            continue;
        }

        // Skip leading env assignments and executable token.
        let mut idx = 0;
        while idx < tokens.len() && is_env_assignment(tokens[idx]) {
            idx += 1;
        }
        if idx >= tokens.len() {
            continue;
        }
        idx += 1;

        for token in &tokens[idx..] {
            let candidate = strip_wrapping_quotes(token);
            if candidate.is_empty() || candidate.contains("://") {
                continue;
            }

            if candidate.starts_with('-') {
                // A forbidden path can hide in a flag VALUE — `--file=/etc/shadow`
                // or glued to a short flag as `-o/etc/passwd` — which the old
                // blanket skip of any `-`-token let straight through. Inspect the
                // value portion so it faces the same path check as a bare token.
                if let Some((_, value)) = candidate.split_once('=') {
                    let value = strip_wrapping_quotes(value);
                    if path_is_forbidden(security, value) {
                        return Some(value.to_string());
                    }
                } else if let Some(stripped) = candidate.strip_prefix('-') {
                    // Glued short flag (single leading dash, no `=`): the value is
                    // the remainder after the flag letter. A long flag (`--x`) has
                    // no glued value, so skip it.
                    if !stripped.starts_with('-') {
                        if let Some(rest) = stripped.get(1..) {
                            let rest = strip_wrapping_quotes(rest);
                            if path_is_forbidden(security, rest) {
                                return Some(rest.to_string());
                            }
                        }
                    }
                }
                continue;
            }

            if path_is_forbidden(security, candidate) {
                return Some(candidate.to_string());
            }
        }
    }

    None
}

/// Whether `s` looks like a path and is not admitted by the security policy.
/// Shared by the bare-token and flag-value branches of the forbidden-path guard
/// so the two cannot drift apart.
fn path_is_forbidden(security: &SecurityPolicy, s: &str) -> bool {
    let looks_like_path = s.starts_with('/')
        || s.starts_with("./")
        || s.starts_with("../")
        || s.starts_with("~/")
        || s.contains('/');
    looks_like_path && !security.is_path_allowed(s)
}

/// Apply a wall-clock timeout to a job future, returning a uniform timed-out
/// result. Used to bound agent jobs (which call `crate::agent::run` and have no
/// inner timeout of their own, unlike shell jobs).
async fn with_timeout(
    timeout: Duration,
    fut: impl std::future::Future<Output = (bool, String, Option<String>, Option<String>)>,
) -> (bool, String, Option<String>, Option<String>) {
    match time::timeout(timeout, fut).await {
        Ok(result) => result,
        Err(_) => (
            false,
            format!("agent job timed out after {}s", timeout.as_secs_f64()),
            None,
            None,
        ),
    }
}

async fn run_job_command(
    config: &Config,
    security: &SecurityPolicy,
    job: &CronJob,
) -> (bool, String) {
    run_job_command_with_timeout(
        config,
        security,
        job,
        Duration::from_secs(SHELL_JOB_TIMEOUT_SECS),
    )
    .await
}

/// The first whitespace token of a shell command, reduced to its basename.
/// Refusal messages are stored in run history and served over the API, so they
/// identify the rejected *program* for debugging without echoing the full
/// command line (whose arguments can carry secrets).
fn program_basename(command: &str) -> &str {
    command
        .split_whitespace()
        .next()
        .unwrap_or("")
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
}

async fn run_job_command_with_timeout(
    config: &Config,
    security: &SecurityPolicy,
    job: &CronJob,
    timeout: Duration,
) -> (bool, String) {
    if !security.can_act() {
        return (
            false,
            "blocked by security policy: autonomy is read-only".to_string(),
        );
    }

    if security.is_rate_limited() {
        return (
            false,
            "blocked by security policy: rate limit exceeded".to_string(),
        );
    }

    if !security.is_command_allowed(&job.command) {
        return (
            false,
            format!(
                "blocked by security policy: command not allowed (job {}, program `{}`)",
                job.id,
                program_basename(&job.command),
            ),
        );
    }

    // Risk classification. Deliberately after `is_command_allowed` so the
    // allowlist keeps its own (lowercase) message, and this check only ever
    // fires for the risk gate. `approved` is `false`: on the scheduled path
    // there is by definition no operator present to approve anything.
    if let Err(reason) = security.validate_command_execution(&job.command, false) {
        return (false, format!("blocked by security policy: {reason}"));
    }

    if let Some(path) = forbidden_path_argument(security, &job.command) {
        return (
            false,
            format!("blocked by security policy: forbidden path argument: {path}"),
        );
    }

    if !security.record_action() {
        return (
            false,
            "blocked by security policy: action budget exhausted".to_string(),
        );
    }

    let mut cmd = Command::new("sh");
    cmd.arg("-lc")
        .arg(&job.command)
        .current_dir(&config.workspace_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    // The same cleared environment the agent's `shell` tool gives a command:
    // a job that inherited the daemon's environment would hand the model
    // every secret the daemon holds, and the model reads the output back.
    let env = crate::tools::agent_shell_env(&config.workspace_dir, config);
    crate::tools::shell::apply_safe_env(&mut cmd, &env.overlay, &env.tool_dirs);

    let child = match cmd.spawn() {
        Ok(child) => child,
        Err(e) => return (false, format!("spawn error: {e}")),
    };

    match time::timeout(timeout, child.wait_with_output()).await {
        Ok(Ok(output)) => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            let combined = format!(
                "status={}\nstdout:\n{}\nstderr:\n{}",
                output.status,
                stdout.trim(),
                stderr.trim()
            );
            (output.status.success(), combined)
        }
        Ok(Err(e)) => (false, format!("spawn error: {e}")),
        Err(_) => (
            false,
            format!("job timed out after {}s", timeout.as_secs_f64()),
        ),
    }
}

#[cfg(test)]
mod tests {

    /// The stored run history has been scrubbed since plan 175; the
    /// announcement — which may be a group chat — was posted raw. The
    /// protection was on the quieter path.
    #[test]
    fn announcement_redacts_a_credential_in_job_output() {
        let announced = announcement_for(
            true,
            "deploy ok\napi_key=sk-abcdefghijklmnopqrstuvwxyz012345\ndone",
        )
        .expect("a successful job is announced");

        assert!(
            !announced.contains("sk-abcdefghijklmnopqrstuvwxyz012345"),
            "the credential must not reach the announcement channel: {announced}"
        );
        assert!(
            announced.contains("REDACTED"),
            "the redaction marker should be visible: {announced}"
        );
        assert!(
            announced.contains("deploy ok") && announced.contains("done"),
            "the rest of the output must survive: {announced}"
        );
    }

    #[test]
    fn a_failed_job_announces_nothing() {
        assert!(announcement_for(false, "anything at all").is_none());
    }

    use super::*;
    use crate::config::Config;
    use crate::cron::{self, DeliveryConfig, SessionTarget};
    use crate::security::SecurityPolicy;
    use chrono::{Duration as ChronoDuration, Utc};
    use serde_json::json;
    use std::collections::HashMap;
    use tempfile::TempDir;

    async fn test_config(tmp: &TempDir) -> Config {
        let config = Config {
            workspace_dir: tmp.path().join("workspace"),
            config_path: tmp.path().join("config.toml"),
            ..Config::default()
        };
        tokio::fs::create_dir_all(&config.workspace_dir)
            .await
            .unwrap();
        config
    }

    fn test_job(command: &str) -> CronJob {
        CronJob {
            id: "test-job".into(),
            expression: "* * * * *".into(),
            schedule: crate::cron::Schedule::Cron {
                expr: "* * * * *".into(),
                tz: None,
            },
            command: command.into(),
            prompt: None,
            name: None,
            job_type: JobType::Shell,
            session_target: SessionTarget::Isolated,
            model: None,
            enabled: true,
            delivery: DeliveryConfig::default(),
            delete_after_run: false,
            created_at: Utc::now(),
            next_run: Utc::now(),
            last_run: None,
            last_status: None,
            last_output: None,
            created_by: None,
            origin_channel: None,
            origin_chat: None,
            origin_thread: None,
        }
    }

    // ── session_target and origin ───────────────────────────────────────────
    //
    // One test per arm. A job with no origin reads all of memory and a job
    // created from a chat reads that chat, for both targets.

    /// A job no chat created reads all of memory, whichever target it has. An
    /// operator makes such a job from the TUI, the console or the CLI, and
    /// `isolated` is the default target, so a narrower view here would strip the
    /// owner's files and notes from every job they schedule.
    #[test]
    fn a_job_with_no_origin_reads_all_of_memory_for_either_target() {
        for target in [SessionTarget::Main, SessionTarget::Isolated] {
            let mut job = test_job("echo hi");
            job.id = "job-42".into();
            job.session_target = target;
            assert_eq!(
                memory_view_for(&job),
                Some(MemoryView::All),
                "target {:?}",
                job.session_target
            );
        }
    }

    /// A job created from a chat reads that chat, whichever target it has. A
    /// `main` job used to read everything, and an `isolated` job its own id and
    /// the shared tier.
    #[test]
    fn a_job_created_from_a_chat_reads_only_that_chat_for_either_target() {
        for target in [SessionTarget::Main, SessionTarget::Isolated] {
            let mut job = test_job("echo hi");
            job.id = "job-42".into();
            job.session_target = target;
            job.origin_channel = Some("telegram".into());
            job.origin_chat = Some("chat-a".into());
            assert_eq!(
                memory_view_for(&job),
                Some(MemoryView::Only("telegram:chat-a".into())),
                "target {:?}",
                job.session_target
            );
        }
    }

    /// The view a job reads and the scope channel dispatch writes a chat's rows
    /// under must be one string, or the job reads a place nothing writes to.
    /// Dispatch builds it from the message's channel, reply target and thread
    /// via `ConversationKey::new(channel, reply_target).in_thread(thread).resolve()`.
    /// The job stores the three origin columns `cron_origin_for_view` parsed
    /// from the same place, so rebuilding it via the same `ConversationKey`
    /// path must give the same string — for every shape the dispatcher
    /// actually produces: a plain chat, a Slack thread, a Telegram forum
    /// topic, a Matrix sender, and a sender containing `%`.
    ///
    /// Pinned here (not just in `cron_schema`'s `cron_origin_for_view` tests)
    /// because a regression in EITHER side of the round trip — the
    /// `cron_origin_for_view` parse, the `memory_view_for` rebuild, or the
    /// `ConversationKey` encoder — fails this single assertion. The slack
    /// thread is the one the prior test missed: reply_target + thread_ts =
    /// a 2-part place, which the old `split_once(':')` rounded-trip lost.
    #[test]
    fn a_jobs_origin_view_round_trips_through_origin_columns() {
        /// One tuple of the round-trip table: the dispatcher scope built from
        /// `(channel, reply_target, thread_ts)` and the three columns
        /// `cron_origin_for_view` would write into the job. The five pieces
        /// describe the same conversation; the test asserts both
        /// directions and the chat pipeline that ties them together.
        type RoundTripCase = (
            &'static str,
            &'static str,
            Option<&'static str>,
            &'static str,
            Option<&'static str>,
        );
        let cases: &[RoundTripCase] = &[
            // Plain chat, no thread — top of a Telegram supergroup.
            ("telegram", "-100123456", None, "-100123456", None),
            // Telegram forum topic packed into reply_target — no thread ts,
            // because the channel writes `chat_id:thread_id` itself.
            ("telegram", "-100123456:77", None, "-100123456:77", None),
            // Plain Discord channel.
            ("discord", "C0123", None, "C0123", None),
            // Matrix sender — `:` lives inside the sender and gets encoded.
            (
                "matrix",
                "@rantaiclaw_user:example.org",
                None,
                "@rantaiclaw_user:example.org",
                None,
            ),
            // Slack thread — thread_ts is the actual thread; reply_target is
            // the channel. This is the case the prior test missed.
            (
                "slack",
                "C0CHAN",
                Some("1700000000.000500"),
                "C0CHAN",
                Some("1700000000.000500"),
            ),
            // Slack reply in a thread where the channel id itself has no `:`
            // but the thread_ts does — both must survive the round trip.
            (
                "slack",
                "C-99",
                Some("1710:000123"),
                "C-99",
                Some("1710:000123"),
            ),
            // Sender containing `%` — the encoder writes `%25`, the decoder
            // must undo it without breaking the surface separator.
            ("telegram", "user%name", None, "user%name", None),
        ];
        for (channel, reply_target, thread_ts, origin_chat, origin_thread) in cases {
            let msg = crate::channels::traits::ChannelMessage {
                sender_aliases: Vec::new(),
                id: "m1".into(),
                sender: "rantaiclaw_user".into(),
                reply_target: (*reply_target).into(),
                content: "hello".into(),
                channel: (*channel).into(),
                timestamp: 1,
                thread_ts: thread_ts.map(|t| t.to_string()),
                reply_anchor: None,
                is_direct: false,
            };
            let dispatch_scope = crate::channels::dispatch::conversation_memory_scope(&msg);

            let mut job = test_job("echo hi");
            job.origin_channel = Some((*channel).into());
            job.origin_chat = Some((*origin_chat).into());
            job.origin_thread = origin_thread.map(|t| t.to_string());

            assert_eq!(
                memory_view_for(&job),
                Some(MemoryView::Only(dispatch_scope.clone())),
                "{channel} / {reply_target} / thread={thread_ts:?}"
            );

            // The pipeline the chat tool actually runs: it sees the dispatch
            // scope as a `MemoryView::Only`, calls `cron_origin_for_view`, and
            // gets back the three origin columns the scheduler stores on the
            // job. The rebuilt view from those columns must equal the
            // dispatcher's view. A regression in `parse_place`,
            // `cron_origin_for_view`, or `memory_view_for` fails here —
            // including the regression a manual origin set would have
            // silently absorbed (the bug fix that triggered this test).
            let view = MemoryView::Only(dispatch_scope);
            let parsed = crate::tools::cron_schema::cron_origin_for_view(Some(&view), &json!({}))
                .expect("the dispatch scope must parse");
            let (parsed_channel, parsed_chat, parsed_thread) = parsed.as_ref().expect("Only view");
            assert_eq!(
                parsed_channel.as_str(),
                *channel,
                "the parse must return the surface"
            );
            assert_eq!(
                parsed_chat.as_str(),
                *origin_chat,
                "the parse must return the sender"
            );
            assert_eq!(
                parsed_thread.as_deref(),
                *origin_thread,
                "the parse must return the thread when there is one"
            );
        }
    }

    /// An origin with one half names no chat. The job reads nothing rather than
    /// falling back to a wider view.
    #[test]
    fn a_job_with_half_an_origin_reads_nothing() {
        let mut job = test_job("echo hi");
        job.origin_chat = Some("chat-a".into());
        assert_eq!(memory_view_for(&job), None);

        let mut job = test_job("echo hi");
        job.session_target = SessionTarget::Main;
        job.origin_channel = Some("telegram".into());
        assert_eq!(memory_view_for(&job), None);
    }

    // ── what the model receives, driven through `run_agent_job` ─────────────
    //
    // Each case runs the job against a local OpenAI-compatible server and reads
    // the requests it recorded: the notes in front of the user's message, and the
    // workspace files in the system prompt.

    /// Runs an agent job, built the way `cron_add` stores one, through
    /// `run_agent_job` over the fixture's workspace.
    async fn run_door_job(
        fixture: &crate::agent::door_test_support::DoorFixture,
        target: SessionTarget,
        origin: Option<(&str, &str)>,
    ) {
        let mut job = test_job("");
        job.id = "door-job".into();
        job.job_type = JobType::Agent;
        job.prompt = Some("what about the lantern".into());
        job.session_target = target;
        job.origin_channel = origin.map(|(channel, _)| channel.to_string());
        job.origin_chat = origin.map(|(_, chat)| chat.to_string());
        let security =
            SecurityPolicy::from_config(&fixture.config.autonomy, &fixture.config.workspace_dir);
        let (ok, output, _, _) = run_agent_job(&fixture.config, &security, &job, None, None).await;
        assert!(ok, "the job ran against the local server: {output}");
    }

    #[tokio::test]
    async fn a_main_job_created_from_a_chat_reads_only_that_chat() {
        let fixture = crate::agent::door_test_support::DoorFixture::start().await;
        run_door_job(&fixture, SessionTarget::Main, Some(("telegram", "chat-a"))).await;
        fixture.assert_only_notes_were_sent(&[crate::agent::door_test_support::CHAT_WORD]);
    }

    #[tokio::test]
    async fn an_isolated_job_created_from_a_chat_reads_only_that_chat() {
        let fixture = crate::agent::door_test_support::DoorFixture::start().await;
        run_door_job(
            &fixture,
            SessionTarget::Isolated,
            Some(("telegram", "chat-a")),
        )
        .await;
        fixture.assert_only_notes_were_sent(&[crate::agent::door_test_support::CHAT_WORD]);
    }

    /// The control for the two above: the same fixture and the same job, with no
    /// origin, reads all of memory under `main`. The origin is what narrowed it.
    #[tokio::test]
    async fn a_main_job_with_no_origin_reads_all_of_memory_through_the_door() {
        let fixture = crate::agent::door_test_support::DoorFixture::start().await;
        run_door_job(&fixture, SessionTarget::Main, None).await;
        fixture.assert_every_note_was_sent();
    }

    /// An isolated job no chat created sees what a `main` one does: every note,
    /// including those scoped to other conversations, and the owner's files in
    /// its prompt.
    #[tokio::test]
    async fn an_isolated_job_with_no_origin_reads_all_of_memory_through_the_door() {
        let fixture = crate::agent::door_test_support::DoorFixture::start().await;
        run_door_job(&fixture, SessionTarget::Isolated, None).await;
        fixture.assert_every_note_was_sent();
    }

    #[tokio::test]
    async fn a_job_with_half_an_origin_reads_no_note_through_the_door() {
        let fixture = crate::agent::door_test_support::DoorFixture::start().await;
        let mut job = test_job("");
        job.id = "door-job".into();
        job.job_type = JobType::Agent;
        job.prompt = Some("what about the lantern".into());
        job.session_target = SessionTarget::Main;
        job.origin_chat = Some("chat-a".into());
        let security =
            SecurityPolicy::from_config(&fixture.config.autonomy, &fixture.config.workspace_dir);
        let (ok, output, _, _) = run_agent_job(&fixture.config, &security, &job, None, None).await;
        assert!(ok, "the job ran against the local server: {output}");
        fixture.assert_no_note_was_sent();
    }

    /// The cron door never synthesises a `[Used tools: …]` prefix on the
    /// output it returns to the scheduler and writes into `cron_runs.output`.
    /// The cron scheduler hands the model text to `cron_runs` verbatim: no
    /// runtime bookkeeping prefix is added before the row is recorded, so the
    /// same invariant the channel door relies on holds here too.
    #[tokio::test]
    async fn cron_run_agent_job_does_not_synthesize_used_tools_label() {
        let fixture = crate::agent::door_test_support::DoorFixture::start().await;
        let mut job = test_job("");
        job.id = "door-job".into();
        job.job_type = JobType::Agent;
        job.prompt = Some("what about the lantern".into());
        job.session_target = SessionTarget::Main;
        let security =
            SecurityPolicy::from_config(&fixture.config.autonomy, &fixture.config.workspace_dir);
        let (ok, output, _, _) = run_agent_job(&fixture.config, &security, &job, None, None).await;
        assert!(ok, "the job ran against the local server: {output}");
        assert!(
            !output.starts_with("[Used tools:"),
            "the cron run output carries a runtime-synthesised label: {output:?}"
        );
        assert!(
            !output.contains("[Used tools:"),
            "the cron run output carries a `[Used tools:` substring: {output:?}"
        );
    }

    /// The tests above are only worth anything if the agent call actually
    /// receives what they return. There is one `run_with_scope` call in this
    /// module; assert it is handed `memory_view` and not a literal, so a future
    /// edit cannot quietly re-hardcode the view and keep every test green.
    #[test]
    fn the_agent_call_is_handed_the_computed_view() {
        let src = include_str!("scheduler.rs");
        // Assembled at runtime: a verbatim literal here would be counted by the
        // scan it feeds, and the assertion would be measuring itself.
        let call = format!("run_with_{}(", "scope");
        let call = call.as_str();
        assert_eq!(
            src.matches(call).count(),
            1,
            "more than one agent call site — each needs the computed view"
        );
        let after = src.split(call).nth(1).expect("call site present");
        let args = after.split("))").next().unwrap_or_default();
        assert!(
            args.contains("memory_view,"),
            "the agent call must be passed memory_view; args were: {args}"
        );
    }

    /// A cron job runs the same future as the headless `agent -m` door, but
    /// with `memory_view` driven by the job's origin (`Main` no-`with` reads
    /// everything; an isolated job without an origin reads everything too).
    /// A row enters the `memories` table only because someone asked — never
    /// because a scheduled job ran. A re-added `mem.store(...)` in the
    /// scheduler's `run_agent_job` or inside `run_with_scope` shows up as a
    /// `count_after > count_before` here.
    #[tokio::test]
    async fn cron_door_does_not_write_a_memory_row() {
        let fixture = crate::agent::door_test_support::DoorFixture::start().await;
        let mem: std::sync::Arc<dyn crate::memory::Memory> =
            std::sync::Arc::from(crate::memory::SqliteMemory::new(&fixture.workspace).unwrap());
        let count_before = mem.count(crate::memory::SessionScope::Any).await.unwrap();

        let mut job = test_job("");
        job.id = "no-write-job".into();
        job.job_type = JobType::Agent;
        job.prompt = Some("a reminder about the lantern".into());
        // No origin ⇒ MemoryView::All, the widest read the scheduler hands an
        // agent job; if this door auto-writes anywhere, it writes here.
        job.session_target = SessionTarget::Main;
        let security =
            SecurityPolicy::from_config(&fixture.config.autonomy, &fixture.config.workspace_dir);
        let (ok, output, _, _) = run_agent_job(&fixture.config, &security, &job, None, None).await;
        assert!(
            ok,
            "the cron agent job ran against the local server: {output}"
        );

        let count_after = mem.count(crate::memory::SessionScope::Any).await.unwrap();
        assert_eq!(
            count_before, count_after,
            "the cron scheduler must not change the memories table \
             (before={count_before}, after={count_after})"
        );
    }

    fn unique_component(prefix: &str) -> String {
        format!("{prefix}-{}", uuid::Uuid::new_v4())
    }

    /// A single-attempt outcome slice for driving `persist_job_result` in tests
    /// that don't exercise retries.
    fn one_attempt(
        started: DateTime<Utc>,
        finished: DateTime<Utc>,
        success: bool,
        output: &str,
    ) -> Vec<AttemptOutcome> {
        vec![AttemptOutcome {
            attempt: 1,
            started_at: started,
            finished_at: finished,
            success,
            output: output.to_string(),
            provider_auth_sentence: None,
            provider_key_missing_sentence: None,
        }]
    }

    /// Empty channels registry for tests that don't exercise delivery through a
    /// live runtime. Delivery falls back to `factory::build_one` for HTTP senders
    /// and refuses WhatsApp Web with the daemon-required sentence.
    fn empty_channels() -> crate::channels::ChannelsRegistry {
        crate::channels::ChannelsRegistry::new()
    }

    #[tokio::test]
    async fn run_job_command_success() {
        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp).await;
        let job = test_job("echo scheduler-ok");
        let security = SecurityPolicy::from_config(&config.autonomy, &config.workspace_dir);

        let (success, output) = run_job_command(&config, &security, &job).await;
        assert!(success);
        assert!(output.contains("scheduler-ok"));
        assert!(output.contains("status=exit status: 0"));
    }

    #[tokio::test]
    async fn run_job_command_failure() {
        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp).await;
        let job = test_job("ls definitely_missing_file_for_scheduler_test");
        let security = SecurityPolicy::from_config(&config.autonomy, &config.workspace_dir);

        let (success, output) = run_job_command(&config, &security, &job).await;
        assert!(!success);
        assert!(output.contains("definitely_missing_file_for_scheduler_test"));
        assert!(output.contains("status=exit status:"));
    }

    #[tokio::test]
    async fn run_job_command_times_out() {
        let tmp = TempDir::new().unwrap();
        let mut config = test_config(&tmp).await;
        config.autonomy.allowed_commands = vec!["sleep".into()];
        let job = test_job("sleep 1");
        let security = SecurityPolicy::from_config(&config.autonomy, &config.workspace_dir);

        let (success, output) =
            run_job_command_with_timeout(&config, &security, &job, Duration::from_millis(50)).await;
        assert!(!success);
        assert!(output.contains("job timed out after"));
    }

    /// The scheduled path never called the risk gate, so a cron job could run
    /// a command the same policy would refuse from an interactive turn. There
    /// is no operator present to approve at fire time, so it is refused.
    ///
    /// `chmod` is on the allowlist here on purpose: without that the allowlist
    /// refuses first and the test would pass on pre-fix code.
    #[tokio::test]
    async fn scheduled_run_refuses_a_high_risk_command_under_supervised() {
        let tmp = TempDir::new().unwrap();
        let mut config = test_config(&tmp).await;
        config.autonomy.allowed_commands = vec!["echo".into(), "chmod".into()];
        config.autonomy.block_high_risk_commands = false;
        let job = test_job("chmod 644 f");
        let security = SecurityPolicy::from_config(&config.autonomy, &config.workspace_dir);

        let (_success, output) = run_job_command(&config, &security, &job).await;
        assert!(
            output.contains("blocked by security policy"),
            "high-risk scheduled command should be refused by the risk gate, got: {output}"
        );
    }

    /// The scheduler builds its policy once at daemon start and holds it for
    /// the process lifetime, so before the per-tick refresh an operator
    /// tightening autonomy would not reach scheduled jobs until a restart —
    /// the one surface where nobody is watching.
    #[tokio::test]
    async fn cron_scheduler_applies_an_autonomy_change() {
        let tmp = TempDir::new().unwrap();
        let mut config = test_config(&tmp).await;
        config.autonomy.allowed_commands = vec!["echo".into()];
        let job = test_job("echo still-running");
        let security = SecurityPolicy::from_config(&config.autonomy, &config.workspace_dir);

        let (success, _) = run_job_command(&config, &security, &job).await;
        assert!(success, "baseline: the job runs under Supervised");

        security.apply_config(&crate::config::AutonomyConfig {
            level: crate::security::AutonomyLevel::ReadOnly,
            ..config.autonomy.clone()
        });

        let (success, output) = run_job_command(&config, &security, &job).await;
        assert!(
            !success,
            "a tightened autonomy must reach the scheduled path"
        );
        assert!(
            output.contains("read-only"),
            "refusal should name the autonomy level, got: {output}"
        );
    }

    /// Guard against over-blocking: the risk gate must not refuse everything.
    #[tokio::test]
    async fn scheduled_run_still_allows_a_low_risk_allowlisted_command() {
        let tmp = TempDir::new().unwrap();
        let mut config = test_config(&tmp).await;
        config.autonomy.allowed_commands = vec!["echo".into()];
        let job = test_job("echo scheduled-ok");
        let security = SecurityPolicy::from_config(&config.autonomy, &config.workspace_dir);

        let (success, output) = run_job_command(&config, &security, &job).await;
        assert!(
            success,
            "low-risk allowlisted command must still run: {output}"
        );
        assert!(output.contains("scheduled-ok"));
    }

    // ── the environment a shell job runs with ──────────────────────────────
    //
    // A shell job's child sees the same cleared environment the agent's
    // `shell` tool gives a command: nothing from the daemon's own environment
    // except the allowlisted names in `SAFE_ENV_VARS`, then the per-skill env
    // overlay, then the loaded skills' tools directories on the child's `PATH`.
    // The model can create a shell job through `cron_add` and read the output
    // back through `cron_runs`, so an inherited secret is a secret the model
    // can read.

    /// The regression test: a shell job must not inherit the daemon's
    /// environment. `RANTAICLAW_TEST_JOB_SECRET` is not in `SAFE_ENV_VARS`,
    /// so the child must not see it — before the fix the child inherited the
    /// daemon's whole environment and the marker came back in the output the
    /// model reads.
    #[tokio::test]
    async fn a_shell_job_does_not_inherit_the_daemons_environment() {
        let _env = crate::test_env::ENV_LOCK.lock().await;
        let _secret = crate::test_env::EnvGuard::set(
            "RANTAICLAW_TEST_JOB_SECRET",
            "rantaiclaw-job-secret-marker",
        );

        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp).await;
        let job = test_job("echo $RANTAICLAW_TEST_JOB_SECRET");
        let security = SecurityPolicy::from_config(&config.autonomy, &config.workspace_dir);

        let (success, output) = run_job_command(&config, &security, &job).await;
        assert!(success, "the job ran: {output}");
        assert!(
            !output.contains("rantaiclaw-job-secret-marker"),
            "a shell job must not inherit the daemon's environment: {output}"
        );
    }

    /// A variable whose name IS in `SAFE_ENV_VARS` still reaches the job.
    ///
    /// `TERM` rather than `LANG`: the job runs through `sh -lc`, and a login
    /// shell rewrites `LANG` from `/etc/profile.d` on a stock Ubuntu image, so
    /// `LANG` would not survive even with the allowlist in place.
    #[tokio::test]
    async fn a_shell_job_still_gets_the_safe_environment_variables() {
        let _env = crate::test_env::ENV_LOCK.lock().await;
        let _term = crate::test_env::EnvGuard::set("TERM", "rantaiclaw-safe-env-marker");

        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp).await;
        let job = test_job("echo $TERM");
        let security = SecurityPolicy::from_config(&config.autonomy, &config.workspace_dir);

        let (success, output) = run_job_command(&config, &security, &job).await;
        assert!(success, "the job ran: {output}");
        assert!(
            output.contains("rantaiclaw-safe-env-marker"),
            "an allowlisted variable must still reach the job: {output}"
        );
    }

    /// A variable from `[skills.entries.<n>].env` reaches the job, exactly as
    /// it reaches a command the agent's `shell` tool runs.
    #[tokio::test]
    async fn a_shell_job_gets_the_skill_entry_environment_overlay() {
        let _env = crate::test_env::ENV_LOCK.lock().await;

        let tmp = TempDir::new().unwrap();
        let mut config = test_config(&tmp).await;
        config.skills.entries.insert(
            "env-probe".to_string(),
            crate::config::SkillEntryConfig {
                enabled: true,
                api_key: None,
                env: HashMap::from([(
                    "RANTAICLAW_TEST_SKILL_ENV".to_string(),
                    "rantaiclaw-skill-env-marker".to_string(),
                )]),
                config: HashMap::new(),
            },
        );
        let job = test_job("echo $RANTAICLAW_TEST_SKILL_ENV");
        let security = SecurityPolicy::from_config(&config.autonomy, &config.workspace_dir);

        let (success, output) = run_job_command(&config, &security, &job).await;
        assert!(success, "the job ran: {output}");
        assert!(
            output.contains("rantaiclaw-skill-env-marker"),
            "the per-skill env overlay must reach the job: {output}"
        );
    }

    /// The manual-run path gets the same environment as the scheduled path:
    /// both dispatch through `run_job_command`.
    #[tokio::test]
    async fn a_manual_run_gets_the_same_environment_as_a_scheduled_run() {
        let _env = crate::test_env::ENV_LOCK.lock().await;
        let _secret = crate::test_env::EnvGuard::set(
            "RANTAICLAW_TEST_JOB_SECRET",
            "rantaiclaw-job-secret-marker",
        );

        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp).await;
        let job = cron::add_job(&config, "*/5 * * * *", "echo $RANTAICLAW_TEST_JOB_SECRET")
            .expect("add the job");
        let security = SecurityPolicy::from_config(&config.autonomy, &config.workspace_dir);

        let (success, output) = run_job_manual(&config, &security, &job, None, None).await;
        assert!(success, "the manual run succeeded: {output}");
        assert!(
            !output.contains("rantaiclaw-job-secret-marker"),
            "a manual run must not inherit the daemon's environment either: {output}"
        );
    }

    #[tokio::test]
    async fn run_job_command_blocks_disallowed_command() {
        let tmp = TempDir::new().unwrap();
        let mut config = test_config(&tmp).await;
        config.autonomy.allowed_commands = vec!["echo".into()];
        let job = test_job("curl https://evil.example");
        let security = SecurityPolicy::from_config(&config.autonomy, &config.workspace_dir);

        let (success, output) = run_job_command(&config, &security, &job).await;
        assert!(!success);
        assert!(output.contains("blocked by security policy"));
        assert!(output.contains("command not allowed"));
        // The rejected program's basename is identifiable for debugging...
        assert!(
            output.contains("curl"),
            "program name should survive: {output}"
        );
        // ...but the argument (a URL here, which could carry a token) is not
        // echoed into stored, API-served run history.
        assert!(
            !output.contains("evil.example"),
            "command arguments must not be echoed: {output}"
        );
    }

    #[tokio::test]
    async fn run_job_command_blocks_forbidden_path_argument() {
        let tmp = TempDir::new().unwrap();
        let mut config = test_config(&tmp).await;
        config.autonomy.allowed_commands = vec!["cat".into()];
        let job = test_job("cat /etc/passwd");
        let security = SecurityPolicy::from_config(&config.autonomy, &config.workspace_dir);

        let (success, output) = run_job_command(&config, &security, &job).await;
        assert!(!success);
        assert!(output.contains("blocked by security policy"));
        assert!(output.contains("forbidden path argument"));
        assert!(output.contains("/etc/passwd"));
    }

    #[tokio::test]
    async fn run_job_command_blocks_forbidden_path_in_long_flag_value() {
        // A forbidden path hidden in a `--flag=value` must be caught, not skipped
        // as an ordinary flag.
        let tmp = TempDir::new().unwrap();
        let mut config = test_config(&tmp).await;
        config.autonomy.allowed_commands = vec!["cat".into()];
        let job = test_job("cat --file=/etc/shadow");
        let security = SecurityPolicy::from_config(&config.autonomy, &config.workspace_dir);

        let (success, output) = run_job_command(&config, &security, &job).await;
        assert!(!success);
        assert!(output.contains("forbidden path argument"), "{output}");
        assert!(output.contains("/etc/shadow"), "{output}");
    }

    #[tokio::test]
    async fn run_job_command_blocks_forbidden_path_in_glued_short_flag() {
        // `-o/etc/passwd` glues the path to a short flag.
        let tmp = TempDir::new().unwrap();
        let mut config = test_config(&tmp).await;
        config.autonomy.allowed_commands = vec!["cat".into()];
        let job = test_job("cat -o/etc/passwd");
        let security = SecurityPolicy::from_config(&config.autonomy, &config.workspace_dir);

        let (success, output) = run_job_command(&config, &security, &job).await;
        assert!(!success);
        assert!(output.contains("forbidden path argument"), "{output}");
        assert!(output.contains("/etc/passwd"), "{output}");
    }

    #[tokio::test]
    async fn run_job_command_allows_workspace_path_in_flag_value() {
        // Negative control: a workspace-relative path in a flag value must NOT be
        // refused as a forbidden path (guards against over-blocking). The `./`
        // prefix makes it path-shaped so the value actually reaches is_path_allowed.
        let tmp = TempDir::new().unwrap();
        let mut config = test_config(&tmp).await;
        config.autonomy.allowed_commands = vec!["cat".into()];
        let job = test_job("cat --file=./notes.txt");
        let security = SecurityPolicy::from_config(&config.autonomy, &config.workspace_dir);

        let (_success, output) = run_job_command(&config, &security, &job).await;
        assert!(
            !output.contains("forbidden path argument"),
            "a workspace path must not be blocked: {output}"
        );
    }

    #[tokio::test]
    async fn run_job_command_blocks_readonly_mode() {
        let tmp = TempDir::new().unwrap();
        let mut config = test_config(&tmp).await;
        config.autonomy.level = crate::security::AutonomyLevel::ReadOnly;
        let job = test_job("echo should-not-run");
        let security = SecurityPolicy::from_config(&config.autonomy, &config.workspace_dir);

        let (success, output) = run_job_command(&config, &security, &job).await;
        assert!(!success);
        assert!(output.contains("blocked by security policy"));
        assert!(output.contains("read-only"));
    }

    #[tokio::test]
    async fn run_job_command_blocks_rate_limited() {
        let tmp = TempDir::new().unwrap();
        let mut config = test_config(&tmp).await;
        config.autonomy.max_actions_per_hour = 0;
        let job = test_job("echo should-not-run");
        let security = SecurityPolicy::from_config(&config.autonomy, &config.workspace_dir);

        let (success, output) = run_job_command(&config, &security, &job).await;
        assert!(!success);
        assert!(output.contains("blocked by security policy"));
        assert!(output.contains("rate limit exceeded"));
    }

    #[tokio::test]
    async fn execute_job_with_retry_recovers_after_first_failure() {
        let tmp = TempDir::new().unwrap();
        let mut config = test_config(&tmp).await;
        config.reliability.scheduler_retries = 1;
        config.reliability.provider_backoff_ms = 1;
        config.autonomy.allowed_commands = vec!["sh".into()];
        let security = SecurityPolicy::from_config(&config.autonomy, &config.workspace_dir);

        tokio::fs::write(
            config.workspace_dir.join("retry-once.sh"),
            "#!/bin/sh\nif [ -f retry-ok.flag ]; then\n  echo recovered\n  exit 0\nfi\ntouch retry-ok.flag\nexit 1\n",
        )
        .await
        .unwrap();
        let job = test_job("sh ./retry-once.sh");

        let (success, output, _attempts) =
            execute_job_with_retry(&config, &security, &job, None, None).await;
        assert!(success);
        assert!(output.contains("recovered"));
    }

    #[tokio::test]
    async fn execute_job_with_retry_exhausts_attempts() {
        let tmp = TempDir::new().unwrap();
        let mut config = test_config(&tmp).await;
        config.reliability.scheduler_retries = 1;
        config.reliability.provider_backoff_ms = 1;
        let security = SecurityPolicy::from_config(&config.autonomy, &config.workspace_dir);

        let job = test_job("ls always_missing_for_retry_test");

        let (success, output, _attempts) =
            execute_job_with_retry(&config, &security, &job, None, None).await;
        assert!(!success);
        assert!(output.contains("always_missing_for_retry_test"));
    }

    #[tokio::test]
    async fn retried_job_records_one_row_per_attempt() {
        let tmp = TempDir::new().unwrap();
        let mut config = test_config(&tmp).await;
        config.cron.max_run_history = 20; // keep both attempt rows
        let job = cron::add_job(&config, "*/5 * * * *", "echo hi").unwrap();

        // A fail-then-succeed execution: two attempts, ~300ms apart (the backoff),
        // each running ~5ms. The rows must show the real sequence and per-attempt
        // durations, not one clean row with the whole-window duration.
        let t0 = Utc::now();
        let attempts = vec![
            AttemptOutcome {
                attempt: 1,
                started_at: t0,
                finished_at: t0 + ChronoDuration::milliseconds(5),
                success: false,
                output: "boom".into(),
                provider_auth_sentence: None,
                provider_key_missing_sentence: None,
            },
            AttemptOutcome {
                attempt: 2,
                started_at: t0 + ChronoDuration::milliseconds(300),
                finished_at: t0 + ChronoDuration::milliseconds(305),
                success: true,
                output: "ok".into(),
                provider_auth_sentence: None,
                provider_key_missing_sentence: None,
            },
        ];
        let success =
            persist_job_result(&config, &job, true, "ok", &attempts, &empty_channels()).await;
        assert!(success);

        let runs = cron::list_runs(&config, &job.id, 10).unwrap();
        assert_eq!(runs.len(), 2, "each attempt is its own run-history row");
        // Newest-first (started_at DESC): attempt 2 (ok) then attempt 1 (error).
        assert_eq!(runs[0].attempt, 2);
        assert_eq!(runs[0].status, "ok");
        assert_eq!(runs[1].attempt, 1);
        assert_eq!(runs[1].status, "error");
        // Each duration reflects only that attempt (~5ms), not the ~300ms gap.
        assert!(runs[0].duration_ms.unwrap() < 100);
        assert!(runs[1].duration_ms.unwrap() < 100);
    }

    #[tokio::test]
    async fn single_attempt_success_records_one_row_with_attempt_one() {
        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp).await;
        let job = cron::add_job(&config, "*/5 * * * *", "echo hi").unwrap();

        let t0 = Utc::now();
        let attempts = one_attempt(t0, t0 + ChronoDuration::milliseconds(5), true, "ok");
        let success =
            persist_job_result(&config, &job, true, "ok", &attempts, &empty_channels()).await;
        assert!(success);

        let runs = cron::list_runs(&config, &job.id, 10).unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].attempt, 1);
        assert_eq!(runs[0].status, "ok");
    }

    fn agent_job_with_cron(expr: &str) -> CronJob {
        let mut job = test_job("noop");
        job.job_type = JobType::Agent;
        job.prompt = Some("hi".into());
        job.schedule = crate::cron::Schedule::Cron {
            expr: expr.into(),
            tz: None,
        };
        job
    }

    #[test]
    fn high_frequency_predicate_ignores_daily_agent_job() {
        // The regression: `next(now)` vs `next(now+1s)` returned the same
        // occurrence and warned on every cron agent job. A daily job must not.
        assert!(!is_high_frequency_agent_job(&agent_job_with_cron(
            "0 9 * * *"
        )));
    }

    #[test]
    fn high_frequency_predicate_flags_every_minute_agent_job() {
        assert!(is_high_frequency_agent_job(&agent_job_with_cron(
            "*/1 * * * *"
        )));
    }

    #[test]
    fn high_frequency_predicate_ignores_shell_job() {
        // A shell job is never an agent job, so it is never warned about,
        // regardless of frequency.
        let mut job = test_job("echo hi");
        job.schedule = crate::cron::Schedule::Cron {
            expr: "*/1 * * * *".into(),
            tz: None,
        };
        assert!(!is_high_frequency_agent_job(&job));
    }

    #[test]
    fn run_status_distinguishes_refusal_from_error() {
        assert_eq!(run_status(true, "anything"), "ok");
        assert_eq!(run_status(false, "job failed: boom"), "error");
        assert_eq!(
            run_status(
                false,
                "blocked by security policy: command not allowed: curl"
            ),
            "refused"
        );
    }

    #[tokio::test]
    async fn run_agent_job_returns_error_without_provider_key() {
        // This is the only agent-job test that clears the security gates and
        // reaches the real `agent::run`, which records the turn through
        // `open_cli_session_store`. That resolves the ACTIVE PROFILE from
        // `HOME`, not from the `Config` handed in below — so the TempDir config
        // isolates the cron DB but not session history, and every run appended a
        // `[cron:test-job cron-job] Say hello` row to the operator's real
        // sessions.db. Pin `HOME` under the crate-wide lock.
        let _env = crate::test_env::ENV_LOCK.lock().await;
        let home = TempDir::new().unwrap();
        let _restore = crate::test_env::HomeGuard::set(home.path());

        // Prove the pin took rather than trusting it.
        let db = crate::profile::ProfileManager::active()
            .expect("active profile")
            .sessions_db_path();
        assert!(
            db.starts_with(home.path()),
            "test must own its sessions.db; resolved {db:?} outside {:?}",
            home.path()
        );

        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp).await;
        let mut job = test_job("");
        job.job_type = JobType::Agent;
        job.prompt = Some("Say hello".into());
        let security = SecurityPolicy::from_config(&config.autonomy, &config.workspace_dir);

        let (success, output, _, _) = run_agent_job(&config, &security, &job, None, None).await;
        assert!(!success);
        assert!(output.contains("agent job failed:"));
    }

    #[tokio::test]
    async fn run_agent_job_blocks_readonly_mode() {
        let tmp = TempDir::new().unwrap();
        let mut config = test_config(&tmp).await;
        config.autonomy.level = crate::security::AutonomyLevel::ReadOnly;
        let mut job = test_job("");
        job.job_type = JobType::Agent;
        job.prompt = Some("Say hello".into());
        let security = SecurityPolicy::from_config(&config.autonomy, &config.workspace_dir);

        let (success, output, _, _) = run_agent_job(&config, &security, &job, None, None).await;
        assert!(!success);
        assert!(output.contains("blocked by security policy"));
        assert!(output.contains("read-only"));
    }

    #[tokio::test]
    async fn run_agent_job_blocks_rate_limited() {
        let tmp = TempDir::new().unwrap();
        let mut config = test_config(&tmp).await;
        config.autonomy.max_actions_per_hour = 0;
        let mut job = test_job("");
        job.job_type = JobType::Agent;
        job.prompt = Some("Say hello".into());
        let security = SecurityPolicy::from_config(&config.autonomy, &config.workspace_dir);

        let (success, output, _, _) = run_agent_job(&config, &security, &job, None, None).await;
        assert!(!success);
        assert!(output.contains("blocked by security policy"));
        assert!(output.contains("rate limit exceeded"));
    }

    #[tokio::test]
    async fn process_due_jobs_marks_component_ok_even_when_idle() {
        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp).await;
        let security = Arc::new(SecurityPolicy::from_config(
            &config.autonomy,
            &config.workspace_dir,
        ));
        let component = unique_component("scheduler-idle");

        crate::health::mark_component_error(&component, "pre-existing error");
        process_due_jobs(
            &config,
            &security,
            Vec::new(),
            &component,
            None,
            None,
            &empty_channels(),
        )
        .await;

        let snapshot = crate::health::snapshot_json();
        let entry = &snapshot["components"][component.as_str()];
        assert_eq!(entry["status"], "ok");
        assert!(entry["last_ok"].as_str().is_some());
        assert!(entry["last_error"].is_null());
    }

    #[tokio::test]
    async fn process_due_jobs_failure_does_not_mark_component_unhealthy() {
        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp).await;
        let job = test_job("ls definitely_missing_file_for_scheduler_component_health_test");
        let security = Arc::new(SecurityPolicy::from_config(
            &config.autonomy,
            &config.workspace_dir,
        ));
        let component = unique_component("scheduler-fail");

        crate::health::mark_component_ok(&component);
        process_due_jobs(
            &config,
            &security,
            vec![job],
            &component,
            None,
            None,
            &empty_channels(),
        )
        .await;

        let snapshot = crate::health::snapshot_json();
        let entry = &snapshot["components"][component.as_str()];
        assert_eq!(entry["status"], "ok");
    }

    #[tokio::test]
    async fn process_due_jobs_skips_job_already_in_flight() {
        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp).await;
        let job = cron::add_job(&config, "*/5 * * * *", "echo hi").unwrap();
        let security = Arc::new(SecurityPolicy::from_config(
            &config.autonomy,
            &config.workspace_dir,
        ));
        // Pretend the job is still running from a previous tick by holding the
        // process-wide in-flight claim across the poll. The job id is a unique
        // UUID (cron::add_job), so this global claim cannot bleed into other tests.
        let _held = InFlightGuard::claim(&job.id).expect("fresh id must claim");
        let component = unique_component("scheduler-inflight");

        process_due_jobs(
            &config,
            &security,
            vec![job.clone()],
            &component,
            None,
            None,
            &empty_channels(),
        )
        .await;

        // It must have been skipped → no run recorded.
        let runs = cron::list_runs(&config, &job.id, 10).unwrap();
        assert!(
            runs.is_empty(),
            "an in-flight job must be skipped, not executed"
        );
    }

    #[tokio::test]
    async fn run_job_manual_refuses_a_concurrent_run_of_the_same_job() {
        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp).await;
        let job = cron::add_job(&config, "*/5 * * * *", "echo hi").unwrap();
        let security = SecurityPolicy::from_config(&config.autonomy, &config.workspace_dir);

        // While the job is claimed (simulating an in-flight run), a manual run
        // must refuse and record NO run row.
        {
            let _held = InFlightGuard::claim(&job.id).expect("fresh id must claim");
            let (success, output) = run_job_manual(&config, &security, &job, None, None).await;
            assert!(!success, "a concurrent manual run must not execute");
            assert!(
                output.contains("already running"),
                "expected an 'already running' message, got: {output}"
            );
            assert!(
                cron::list_runs(&config, &job.id, 10).unwrap().is_empty(),
                "the refused run must not record a run row"
            );
        }
        // Claim released → a manual run now executes and records exactly one row.
        let (success, _) = run_job_manual(&config, &security, &job, None, None).await;
        assert!(success);
        assert_eq!(cron::list_runs(&config, &job.id, 10).unwrap().len(), 1);
    }

    #[tokio::test]
    async fn persist_job_result_records_run_and_reschedules_shell_job() {
        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp).await;
        let job = cron::add_job(&config, "*/5 * * * *", "echo ok").unwrap();
        let started = Utc::now();
        let finished = started + ChronoDuration::milliseconds(10);

        let success = persist_job_result(
            &config,
            &job,
            true,
            "ok",
            &one_attempt(started, finished, true, "ok"),
            &empty_channels(),
        )
        .await;
        assert!(success);

        let runs = cron::list_runs(&config, &job.id, 10).unwrap();
        assert_eq!(runs.len(), 1);
        let updated = cron::get_job(&config, &job.id).unwrap();
        assert_eq!(updated.last_status.as_deref(), Some("ok"));
    }

    #[tokio::test]
    async fn persist_job_result_delivery_failure_does_not_mark_job_errored() {
        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp).await;
        // Announce to a telegram channel NOT configured in the test Config, so
        // deliver_if_configured returns Err. With best_effort=false this used to
        // flip the recorded status to "error" for a job that executed fine.
        let mut job = cron::add_job(&config, "*/5 * * * *", "echo ok").unwrap();
        job.delivery = DeliveryConfig {
            mode: "announce".into(),
            channel: Some("telegram".into()),
            to: Some("123".into()),
            best_effort: false,
        };
        let started = Utc::now();
        let finished = started + ChronoDuration::milliseconds(10);

        let success = persist_job_result(
            &config,
            &job,
            true,
            "job ran fine",
            &one_attempt(started, finished, true, "job ran fine"),
            &empty_channels(),
        )
        .await;
        assert!(success, "a delivery failure must not fail the job");
        assert_eq!(
            cron::get_job(&config, &job.id)
                .unwrap()
                .last_status
                .as_deref(),
            Some("ok"),
            "recorded status must reflect execution, not delivery"
        );
    }

    #[tokio::test]
    async fn persist_job_result_does_not_deliver_a_security_refusal() {
        // The marker is this test's teeth. (The full "delivery is not invoked on
        // a refusal" behaviour isn't isolatable in this unit harness without a
        // delivery spy; the marker plus the success/refusal gate in
        // persist_job_result are what suppress it.)
        assert!(is_security_refusal(
            "blocked by security policy: command not allowed: example"
        ));
        assert!(!is_security_refusal("all good"));

        // Documentation (holds before and after the fix): a refused job records
        // "error" and returns false.
        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp).await;
        let job = cron::add_job(&config, "*/5 * * * *", "echo ok").unwrap();
        let started = Utc::now();
        let finished = started + ChronoDuration::milliseconds(10);
        let success = persist_job_result(
            &config,
            &job,
            false,
            "blocked by security policy: command not allowed: example",
            &one_attempt(
                started,
                finished,
                false,
                "blocked by security policy: command not allowed: example",
            ),
            &empty_channels(),
        )
        .await;
        assert!(!success);
        assert_eq!(
            cron::get_job(&config, &job.id)
                .unwrap()
                .last_status
                .as_deref(),
            Some("error")
        );
    }

    #[tokio::test]
    async fn persist_job_result_success_deletes_one_shot() {
        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp).await;
        let at = Utc::now() + ChronoDuration::minutes(10);
        let job = cron::add_agent_job(
            &config,
            Some("one-shot".into()),
            crate::cron::Schedule::At { at },
            "Hello",
            SessionTarget::Isolated,
            None,
            None,
            true,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let started = Utc::now();
        let finished = started + ChronoDuration::milliseconds(10);

        let success = persist_job_result(
            &config,
            &job,
            true,
            "ok",
            &one_attempt(started, finished, true, "ok"),
            &empty_channels(),
        )
        .await;
        assert!(success);
        let lookup = cron::get_job(&config, &job.id);
        assert!(lookup.is_err());
    }

    #[tokio::test]
    async fn persist_job_result_failure_disables_one_shot() {
        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp).await;
        let at = Utc::now() + ChronoDuration::minutes(10);
        let job = cron::add_agent_job(
            &config,
            Some("one-shot".into()),
            crate::cron::Schedule::At { at },
            "Hello",
            SessionTarget::Isolated,
            None,
            None,
            true,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let started = Utc::now();
        let finished = started + ChronoDuration::milliseconds(10);

        let success = persist_job_result(
            &config,
            &job,
            false,
            "boom",
            &one_attempt(started, finished, false, "boom"),
            &empty_channels(),
        )
        .await;
        assert!(!success);
        let updated = cron::get_job(&config, &job.id).unwrap();
        assert!(!updated.enabled);
        assert_eq!(updated.last_status.as_deref(), Some("error"));
    }

    #[tokio::test]
    async fn run_job_manual_records_without_rescheduling() {
        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp).await;
        let job = cron::add_job(&config, "*/5 * * * *", "echo ok").unwrap();
        let before = cron::get_job(&config, &job.id).unwrap().next_run;

        let security = SecurityPolicy::from_config(&config.autonomy, &config.workspace_dir);
        let (ok, _) = run_job_manual(&config, &security, &job, None, None).await;
        assert!(ok);

        let after = cron::get_job(&config, &job.id).unwrap();
        assert_eq!(
            after.next_run, before,
            "a manual run must NOT reschedule the job"
        );
        assert_eq!(cron::list_runs(&config, &job.id, 10).unwrap().len(), 1);
        assert_eq!(after.last_status.as_deref(), Some("ok"));
    }

    #[tokio::test]
    async fn run_job_manual_survives_missing_job_row() {
        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp).await;
        let security = SecurityPolicy::from_config(&config.autonomy, &config.workspace_dir);
        // A job value whose row was never inserted: recording its run fails the FK
        // INSERT internally, but that must not fail the run or panic. (Logging is a
        // side-effect this test does not assert; the branch choice is covered by
        // the grep-based done criteria in the plan.) A unique id avoids colliding
        // with another test's process-wide in-flight claim on the shared "test-job".
        let mut job = test_job("echo ok");
        job.id = "missing-row-probe".into();

        let (ok, output) = run_job_manual(&config, &security, &job, None, None).await;
        assert!(ok, "the command ran successfully");
        assert!(output.contains("ok"));
        // No run row exists because the parent job row is absent — the write
        // failure was logged and swallowed here, not propagated.
        assert!(cron::list_runs(&config, &job.id, 10).unwrap().is_empty());
    }

    #[tokio::test]
    async fn with_timeout_reports_timeout_for_slow_job() {
        let (ok, msg, _, _) = with_timeout(Duration::from_millis(20), async {
            time::sleep(Duration::from_secs(30)).await;
            (true, "should not finish".to_string(), None, None)
        })
        .await;
        assert!(!ok);
        assert!(msg.contains("timed out"), "{msg}");
    }

    #[tokio::test]
    async fn with_timeout_passes_through_fast_job() {
        let (ok, msg, _, _) = with_timeout(Duration::from_secs(5), async {
            (true, "quick".to_string(), None, None)
        })
        .await;
        assert!(ok);
        assert_eq!(msg, "quick");
    }

    #[tokio::test]
    async fn persist_job_result_disables_shell_one_shot_instead_of_refiring() {
        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp).await;
        let at = Utc::now() + ChronoDuration::minutes(10);
        // Shell one-shot as created by CLI `add-at`/`once`: delete_after_run = false.
        let job = cron::add_shell_job(
            &config,
            Some("one-shot-shell".into()),
            crate::cron::Schedule::At { at },
            "echo hi",
            None,
            false,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        assert!(
            !job.delete_after_run,
            "shell one-shot has delete_after_run=false"
        );
        let started = Utc::now();
        let finished = started + ChronoDuration::milliseconds(10);

        let success = persist_job_result(
            &config,
            &job,
            true,
            "ok",
            &one_attempt(started, finished, true, "ok"),
            &empty_channels(),
        )
        .await;
        assert!(success);

        // Must survive (user did NOT opt into auto-delete) …
        let stored = cron::get_job(&config, &job.id).unwrap();
        // … but be DISABLED so it never re-fires. Regression: it used to reschedule
        // next_run to the past `at` instant and re-run on every poll cycle forever.
        assert!(
            !stored.enabled,
            "a fired one-shot At job must be disabled, not rescheduled"
        );
        assert_eq!(stored.last_status.as_deref(), Some("ok"));
        // And it must not be selected as due again.
        let due = cron::due_jobs(&config, Utc::now() + ChronoDuration::days(365)).unwrap();
        assert!(
            due.iter().all(|j| j.id != job.id),
            "disabled one-shot must not be due"
        );
    }

    #[tokio::test]
    async fn persist_job_result_deletes_shell_one_shot_when_flagged() {
        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp).await;
        let at = Utc::now() + ChronoDuration::minutes(10);
        let job = cron::add_shell_job(
            &config,
            Some("one-shot-shell".into()),
            crate::cron::Schedule::At { at },
            "echo hi",
            None,
            true, // delete_after_run — now honored for shell jobs
            None,
            None,
            None,
            None,
        )
        .unwrap();
        assert!(
            job.delete_after_run,
            "shell one-shot must carry the flag now"
        );

        let started = Utc::now();
        let finished = started + ChronoDuration::milliseconds(10);
        let success = persist_job_result(
            &config,
            &job,
            true,
            "ok",
            &one_attempt(started, finished, true, "ok"),
            &empty_channels(),
        )
        .await;
        assert!(success);

        // It opted into auto-delete → the row must be gone.
        assert!(
            cron::get_job(&config, &job.id).is_err(),
            "a flagged shell one-shot must self-delete after a successful run"
        );
    }

    #[tokio::test]
    async fn persist_job_result_keeps_run_history_for_undeleted_one_shot() {
        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp).await;
        let at = Utc::now() + ChronoDuration::minutes(10);
        // Agent one-shot with delete_after_run = false (the no-delivery default
        // after the fix): must be kept+disabled, and its run row must survive
        // the cron_runs FK cascade.
        let job = cron::add_agent_job(
            &config,
            Some("one-shot".into()),
            crate::cron::Schedule::At { at },
            "Hello",
            crate::cron::SessionTarget::Isolated,
            None,
            None,
            false,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let started = Utc::now();
        let finished = started + ChronoDuration::milliseconds(10);

        let success = persist_job_result(
            &config,
            &job,
            true,
            "ok",
            &one_attempt(started, finished, true, "ok"),
            &empty_channels(),
        )
        .await;
        assert!(success);

        let stored = cron::get_job(&config, &job.id).unwrap();
        assert!(!stored.enabled, "kept one-shot must be disabled");
        assert_eq!(
            cron::list_runs(&config, &job.id, 10).unwrap().len(),
            1,
            "the run-history row must survive (no cascade delete)"
        );
    }

    #[tokio::test]
    async fn deliver_if_configured_handles_none_and_invalid_channel() {
        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp).await;
        let mut job = test_job("echo ok");

        assert!(deliver_if_configured(&config, &job, "x", &empty_channels())
            .await
            .is_ok());

        job.delivery = DeliveryConfig {
            mode: "announce".into(),
            channel: Some("invalid".into()),
            to: Some("target".into()),
            best_effort: true,
        };
        let err = deliver_if_configured(&config, &job, "x", &empty_channels())
            .await
            .unwrap_err();
        assert!(err.to_string().contains("unsupported delivery channel"));
    }

    /// A channel registered under the name `telegram` that keeps what it was
    /// asked to send.
    #[derive(Default)]
    struct SentRecorder {
        sent: tokio::sync::Mutex<Vec<SendMessage>>,
    }

    #[async_trait::async_trait]
    impl crate::channels::Channel for SentRecorder {
        fn name(&self) -> &str {
            "telegram"
        }

        async fn send(&self, message: &SendMessage) -> anyhow::Result<()> {
            self.sent.lock().await.push(message.clone());
            Ok(())
        }

        async fn listen(
            &self,
            _tx: tokio::sync::mpsc::Sender<crate::channels::traits::ChannelMessage>,
            _cancel: tokio_util::sync::CancellationToken,
        ) -> anyhow::Result<()> {
            Ok(())
        }
    }

    /// A job's output is delivered where the owner configured, and a marker in
    /// it is an attachment the owner asked for: the channel is allowed to read
    /// it and uploads the file.
    #[tokio::test]
    async fn a_cron_delivery_with_a_marker_still_uploads() {
        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp).await;
        let mut job = test_job("echo ok");
        job.delivery = DeliveryConfig {
            mode: "announce".into(),
            channel: Some("telegram".into()),
            to: Some("123".into()),
            best_effort: false,
        };
        let recorder = Arc::new(SentRecorder::default());
        let registry = crate::channels::ChannelsRegistry::new();
        registry.replace(std::collections::HashMap::from([(
            "telegram".to_string(),
            recorder.clone() as Arc<dyn crate::channels::Channel>,
        )]));

        deliver_if_configured(&config, &job, "Report [DOCUMENT:notes/menu.txt]", &registry)
            .await
            .unwrap();

        let sent = recorder.sent.lock().await;
        assert_eq!(sent.len(), 1, "{sent:?}");
        let (text, attachments) = crate::channels::media::split_outbound(&sent[0]);
        assert_eq!(text, "Report");
        assert_eq!(
            attachments
                .iter()
                .map(crate::channels::media::OutboundAttachment::to_marker)
                .collect::<Vec<_>>(),
            ["[DOCUMENT:notes/menu.txt]"]
        );
    }

    /// A job whose `delivery.channel` names a locked channel reaching this
    /// point (predating the store's own creation-time gate, or written by a
    /// path that does not sit behind it) must fail to deliver, and the
    /// attempt must not touch the stored job at all.
    #[tokio::test]
    async fn deliver_if_configured_refuses_a_locked_channel_and_leaves_the_job_untouched() {
        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp).await;
        let job = cron::add_shell_job(
            &config,
            None,
            Schedule::Cron {
                expr: "*/5 * * * *".into(),
                tz: None,
            },
            "echo ok",
            None,
            false,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let mut locked = job.clone();
        locked.delivery = DeliveryConfig {
            mode: "announce".into(),
            channel: Some("mattermost".into()),
            to: Some("target".into()),
            best_effort: true,
        };

        let err = deliver_if_configured(&config, &locked, "x", &empty_channels())
            .await
            .unwrap_err();
        assert!(
            err.to_string()
                .contains(crate::channels::ChannelSupport::UnderDevelopment.label()),
            "{err}"
        );

        let stored = cron::get_job(&config, &job.id).unwrap();
        assert_eq!(
            stored.delivery.mode, "none",
            "the failed delivery attempt must not have written the locked delivery back"
        );
    }

    #[tokio::test]
    async fn deliver_if_configured_rejects_empty_target() {
        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp).await;
        let mut job = test_job("echo ok");
        // Announce on a supported channel but with a whitespace `to`: must error
        // (fail-safe), never announce to an unspecified target.
        job.delivery = DeliveryConfig {
            mode: "announce".into(),
            channel: Some("telegram".into()),
            to: Some("   ".into()),
            best_effort: true,
        };
        let err = deliver_if_configured(&config, &job, "x", &empty_channels())
            .await
            .unwrap_err();
        assert!(err.to_string().contains("empty"), "got: {err}");
    }

    /// WhatsApp Web has no `build_one` fallback — the wa-rs client is set by
    /// `listen`, so a freshly built instance would fail with "client not
    /// connected" and a second instance opening the same session file would
    /// collide with the live one. The scheduler must instead tell the
    /// operator that the daemon has to be running.
    #[tokio::test]
    async fn deliver_if_configured_refuses_whatsapp_web_without_runtime() {
        let tmp = TempDir::new().unwrap();
        let mut config = test_config(&tmp).await;
        // Configure the Web table so the announce gate accepts the key.
        config.channels_config.whatsapp_web = Some(crate::config::schema::WhatsAppWebConfig {
            session_path: "/tmp/rantaiclaw-test-whatsapp.db".into(),
            pair_phone: None,
            pair_code: None,
            allowed_numbers: vec![],
        });
        let mut job = test_job("echo ok");
        job.delivery = DeliveryConfig {
            mode: "announce".into(),
            channel: Some("whatsapp_web".into()),
            to: Some("+6281234567890".into()),
            best_effort: false,
        };

        let err = deliver_if_configured(&config, &job, "x", &empty_channels())
            .await
            .unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("whatsapp_web") && msg.contains("daemon"),
            "the error must name the channel and the daemon requirement, got: {msg}"
        );
    }

    /// The cron gate now derives from `channel_is_usable`, which adds Lark,
    /// WhatsApp (Cloud), Mattermost and the rest of the supported catalog
    /// beyond the old hand list. A job whose delivery channel is one of those
    /// must pass the gate — even when no runtime registry is around.
    #[tokio::test]
    async fn deliver_if_configured_accepts_every_supported_catalog_key() {
        let tmp = TempDir::new().unwrap();
        let mut config = test_config(&tmp).await;
        // Configure every supported channel so build_one has something to build.
        config.channels_config.telegram = Some(crate::config::schema::TelegramConfig {
            bot_token: "placeholder".into(),
            allowed_users: vec![],
            stream_mode: crate::config::schema::StreamMode::default(),
            draft_update_interval_ms: 1_000,
            interrupt_on_new_message: false,
            mention_only: false,
        });
        config.channels_config.discord = Some(crate::config::schema::DiscordConfig {
            bot_token: "placeholder".into(),
            guild_id: None,
            allowed_users: vec![],
            listen_to_bots: false,
            mention_only: false,
        });
        config.channels_config.slack = Some(crate::config::schema::SlackConfig {
            bot_token: "placeholder".into(),
            app_token: None,
            channel_id: None,
            allowed_users: vec![],
        });
        config.channels_config.whatsapp = Some(crate::config::schema::WhatsAppConfig {
            access_token: Some("placeholder".into()),
            phone_number_id: Some("placeholder".into()),
            verify_token: Some("placeholder".into()),
            app_secret: None,
            allowed_numbers: vec![],
        });
        config.channels_config.mattermost = Some(crate::config::schema::MattermostConfig {
            url: "https://example.test".into(),
            bot_token: "placeholder".into(),
            channel_id: None,
            allowed_users: vec![],
            thread_replies: None,
            mention_only: None,
        });
        #[cfg(feature = "channel-lark")]
        {
            config.channels_config.lark = Some(crate::config::schema::LarkConfig {
                app_id: "placeholder".into(),
                app_secret: "placeholder".into(),
                encrypt_key: None,
                verification_token: None,
                use_feishu: false,
                receive_mode: crate::config::schema::LarkReceiveMode::Websocket,
                port: None,
                allowed_users: vec![],
            });
        }

        // The catalog is the single source of truth: iterate every supported
        // row and confirm the gate accepts it. WhatsApp Web is excluded — it
        // has no build_one fallback.
        for key in catalog_supported_keys() {
            if key == "whatsapp_web" {
                continue;
            }
            assert!(
                crate::channels::channel_supports_announce_delivery(key),
                "{key} must be an announce-capable channel"
            );
            let mut job = test_job("echo ok");
            job.delivery = DeliveryConfig {
                mode: "announce".into(),
                channel: Some(key.into()),
                to: Some("target".into()),
                best_effort: false,
            };
            // An empty registry triggers the build_one fallback. The
            // narrowest sanity check is that the call reaches the channel's
            // send (it will fail there because the credentials are placeholders,
            // and that failure is fine — the gate was passed). The gate itself
            // is the unit under test.
            let result = deliver_if_configured(&config, &job, "x", &empty_channels()).await;
            assert!(
                result.is_err(),
                "a placeholder credential should surface an error; got {result:?}"
            );
            let err = result.unwrap_err().to_string();
            assert!(
                !err.contains("unsupported delivery channel"),
                "{key} was rejected by the gate even though the catalog says it \
                 is supported: {err}"
            );
            assert!(
                !err.contains("not configured"),
                "{key} was not configured even though the test set it up: {err}"
            );
        }
    }

    fn catalog_supported_keys() -> Vec<&'static str> {
        crate::channels::CHANNEL_CATALOG
            .iter()
            .filter_map(|(key, _, support, _)| {
                if *support == crate::channels::ChannelSupport::Supported {
                    Some(*key)
                } else {
                    None
                }
            })
            .collect()
    }

    // ── scheduler config-refresh fingerprint gate ───────────────────────────
    //
    // On a quiet host `refresh_working_config` is called every poll tick
    // (15 s by default) and must NOT log a fresh `Config loaded` line each
    // time — that one INFO line is what was filling the journal. A real edit
    // forces the load back. The test below pins both halves: a quiet second
    // tick emits DEBUG and not INFO, and a real edit brings INFO back.

    /// Local copy of the `Buffer` `MakeWriter` used by `src/logging.rs` tests
    /// for the same purpose. Kept private to this module so the two copies
    /// can drift only if the in-tree pattern changes too.
    #[derive(Clone, Default)]
    struct Buffer(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for Buffer {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().expect("buffer lock").extend_from_slice(buf);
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

    fn captured(buffer: &Buffer) -> String {
        String::from_utf8(buffer.0.lock().expect("buffer lock").clone()).expect("utf-8 output")
    }

    fn clear_buffer(buffer: &Buffer) {
        buffer.0.lock().expect("buffer lock").clear();
    }

    /// A second refresh against an untouched config must NOT log `Config
    /// loaded` at INFO. Pin the no-op path: without the fingerprint gate the
    /// test would catch a noisy INFO line on every poll tick.
    #[tokio::test]
    async fn refresh_working_config_logs_nothing_at_info_on_an_unchanged_file() {
        // Pin HOME so the v0.5.0 profile-aware fallback resolves into a
        // tempdir we control instead of the real ~/.rantaiclaw.
        let _env_guard = crate::test_env::ENV_LOCK.lock().await;
        // The shared resource: the process-global proxy client cache.
        let _proxy_state = crate::test_proxy::PROXY_STATE_LOCK.lock().await;
        let temp_home =
            std::env::temp_dir().join(format!("rantaiclaw_test_home_{}", uuid::Uuid::new_v4()));
        let workspace_dir = temp_home.join("profile-a");
        let config_path = workspace_dir.join("config.toml");
        tokio::fs::create_dir_all(&workspace_dir).await.unwrap();
        tokio::fs::write(
            &config_path,
            "schema_version = 32\ndefault_model = \"baseline\"\n",
        )
        .await
        .unwrap();
        let _g_home = crate::test_env::EnvGuard::set("HOME", &temp_home);
        let _g_workspace = crate::test_env::EnvGuard::set("RANTAICLAW_WORKSPACE", &workspace_dir);
        // RANTAICLAW_CONFIG_DIR outranks RANTAICLAW_WORKSPACE, so one inherited
        // from the parent shell would send the load elsewhere.
        let _g_config_dir = crate::test_env::EnvGuard::unset("RANTAICLAW_CONFIG_DIR");

        let boot = Config::load_or_init().await.unwrap();
        let security = std::sync::Arc::new(SecurityPolicy::from_config(
            &boot.autonomy,
            &boot.workspace_dir,
        ));

        // Seed from the boot config: the fingerprint gate must recognise a
        // file that has not changed since boot as unchanged, so the first
        // refresh is also the no-op path. A second refresh against the same
        // file proves the gate is sticky.
        let mut working = boot;
        let mut last_loaded_path = working.config_path.clone();
        let mut last_fingerprint = crate::config::fingerprint::fingerprint_file(&last_loaded_path);

        let buffer = Buffer::default();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(buffer.clone())
            .with_max_level(tracing::Level::TRACE)
            .with_ansi(false)
            .with_target(true)
            .finish();
        let _capture = crate::test_capture::CAPTURE_LOCK.lock().await;
        let _guard = tracing::subscriber::set_default(subscriber);

        refresh_working_config(
            &security,
            &mut working,
            &mut last_loaded_path,
            &mut last_fingerprint,
        )
        .await;
        let first = captured(&buffer);
        assert!(
            !first.contains("Config loaded"),
            "refresh against an unchanged file must not log Config loaded: {first:?}"
        );
        assert!(
            first.contains("config unchanged"),
            "refresh against an unchanged file must log the DEBUG unchanged line: {first:?}"
        );

        // A second refresh with the file untouched must emit no INFO
        // `Config loaded` either — proves the gate is sticky, not a
        // first-tick fluke.
        clear_buffer(&buffer);
        refresh_working_config(
            &security,
            &mut working,
            &mut last_loaded_path,
            &mut last_fingerprint,
        )
        .await;
        let second = captured(&buffer);
        assert!(
            !second.contains("Config loaded"),
            "second refresh against an untouched file must not log Config loaded: {second:?}"
        );
        assert!(
            second.contains("config unchanged"),
            "second refresh against an untouched file must log the DEBUG unchanged line: {second:?}"
        );

        let _ = tokio::fs::remove_dir_all(&temp_home).await;
    }

    /// Edit the config file between two refreshes: the second refresh must
    /// detect the new fingerprint, reload via `load_or_init`, and bring the
    /// `Config loaded` INFO line back. This is the path that matters when an
    /// operator tightens autonomy — the reload is the entire reason the
    /// per-tick refresh exists.
    #[tokio::test]
    async fn refresh_working_config_relogs_config_loaded_after_an_edit() {
        let _env_guard = crate::test_env::ENV_LOCK.lock().await;
        // The shared resource: the process-global proxy client cache.
        let _proxy_state = crate::test_proxy::PROXY_STATE_LOCK.lock().await;
        let temp_home =
            std::env::temp_dir().join(format!("rantaiclaw_test_home_{}", uuid::Uuid::new_v4()));
        let workspace_dir = temp_home.join("profile-a");
        let config_path = workspace_dir.join("config.toml");
        tokio::fs::create_dir_all(&workspace_dir).await.unwrap();
        tokio::fs::write(
            &config_path,
            "schema_version = 32\ndefault_model = \"baseline\"\n",
        )
        .await
        .unwrap();
        let _g_home = crate::test_env::EnvGuard::set("HOME", &temp_home);
        let _g_workspace = crate::test_env::EnvGuard::set("RANTAICLAW_WORKSPACE", &workspace_dir);
        // RANTAICLAW_CONFIG_DIR outranks RANTAICLAW_WORKSPACE, so one inherited
        // from the parent shell would send the load elsewhere.
        let _g_config_dir = crate::test_env::EnvGuard::unset("RANTAICLAW_CONFIG_DIR");

        let boot = Config::load_or_init().await.unwrap();
        let security = std::sync::Arc::new(SecurityPolicy::from_config(
            &boot.autonomy,
            &boot.workspace_dir,
        ));

        let mut working = boot;
        let mut last_loaded_path = working.config_path.clone();
        let mut last_fingerprint = crate::config::fingerprint::fingerprint_file(&last_loaded_path);

        let buffer = Buffer::default();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(buffer.clone())
            .with_max_level(tracing::Level::TRACE)
            .with_ansi(false)
            .with_target(true)
            .finish();
        let _capture = crate::test_capture::CAPTURE_LOCK.lock().await;
        let _guard = tracing::subscriber::set_default(subscriber);

        // First refresh against the boot file — fingerprint matches the
        // seed, no INFO `Config loaded`.
        refresh_working_config(
            &security,
            &mut working,
            &mut last_loaded_path,
            &mut last_fingerprint,
        )
        .await;
        clear_buffer(&buffer);

        // Edit the file. A different model line is enough to move the
        // fingerprint; the migration/encrypt path is the production concern,
        // not the test's.
        tokio::fs::write(
            &config_path,
            "schema_version = 32\ndefault_model = \"tightened\"\n",
        )
        .await
        .unwrap();

        refresh_working_config(
            &security,
            &mut working,
            &mut last_loaded_path,
            &mut last_fingerprint,
        )
        .await;
        let after_edit = captured(&buffer);
        assert!(
            after_edit.contains("Config loaded"),
            "refresh after an edit must log Config loaded: {after_edit:?}"
        );
        assert_eq!(
            working.default_model.as_deref(),
            Some("tightened"),
            "the edit must actually reach `working`: {after_edit:?}"
        );

        let _ = tokio::fs::remove_dir_all(&temp_home).await;
    }
}
