use super::traits::{Observer, ObserverEvent, ObserverMetric};
use crate::providers::provider_auth::without_userinfo_and_query;
use std::any::Any;
use tracing::info;

/// Log-based observer — uses tracing, zero external deps
pub struct LogObserver;

impl LogObserver {
    pub fn new() -> Self {
        Self
    }
}

impl Observer for LogObserver {
    fn record_event(&self, event: &ObserverEvent) {
        match event {
            ObserverEvent::AgentStart { provider, model } => {
                info!(provider = %without_userinfo_and_query(provider), model = %model, "agent.start");
            }
            ObserverEvent::AgentEnd {
                provider,
                model,
                duration,
                tokens_used,
                cost_usd,
            } => {
                let ms = u64::try_from(duration.as_millis()).unwrap_or(u64::MAX);
                info!(provider = %without_userinfo_and_query(provider), model = %model, duration_ms = ms, tokens = ?tokens_used, cost_usd = ?cost_usd, "agent.end");
            }
            ObserverEvent::ToolCallStart { tool } => {
                info!(tool = %tool, "tool.start");
            }
            ObserverEvent::ToolCall {
                tool,
                duration,
                success,
            } => {
                let ms = u64::try_from(duration.as_millis()).unwrap_or(u64::MAX);
                info!(tool = %tool, duration_ms = ms, success = success, "tool.call");
            }
            ObserverEvent::TurnComplete => {
                info!("turn.complete");
            }
            ObserverEvent::ChannelMessage { channel, direction } => {
                info!(channel = %channel, direction = %direction, "channel.message");
            }
            ObserverEvent::ChannelEnqueueRejected { channel, reason } => {
                info!(channel = %channel, reason = %reason, "channel.enqueue_rejected");
            }
            ObserverEvent::HeartbeatTick => {
                info!("heartbeat.tick");
            }
            ObserverEvent::Error { component, message } => {
                info!(component = %component, error = %message, "error");
            }
            ObserverEvent::LlmRequest {
                provider,
                model,
                messages_count,
            } => {
                info!(
                    provider = %without_userinfo_and_query(provider),
                    model = %model,
                    messages_count = messages_count,
                    "llm.request"
                );
            }
            ObserverEvent::LlmResponse {
                provider,
                model,
                duration,
                success,
                error_message,
            } => {
                let ms = u64::try_from(duration.as_millis()).unwrap_or(u64::MAX);
                info!(
                    provider = %without_userinfo_and_query(provider),
                    model = %model,
                    duration_ms = ms,
                    success = success,
                    error = ?error_message,
                    "llm.response"
                );
            }
        }
    }

    fn record_metric(&self, metric: &ObserverMetric) {
        match metric {
            ObserverMetric::RequestLatency(d) => {
                let ms = u64::try_from(d.as_millis()).unwrap_or(u64::MAX);
                info!(latency_ms = ms, "metric.request_latency");
            }
            ObserverMetric::TokensUsed(t) => {
                info!(tokens = t, "metric.tokens_used");
            }
            ObserverMetric::ActiveSessions(s) => {
                info!(sessions = s, "metric.active_sessions");
            }
            ObserverMetric::QueueDepth(d) => {
                info!(depth = d, "metric.queue_depth");
            }
        }
    }

    fn name(&self) -> &str {
        "log"
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn log_observer_name() {
        assert_eq!(LogObserver::new().name(), "log");
    }

    /// A capture must survive another thread first touching the callsite
    /// with no subscriber installed on that thread.
    ///
    /// The `tracing` callsite interest cache is process-global: with exactly
    /// one registered dispatcher, that first touch caches `never`, which
    /// then short-circuits the capture's emit. The capture lock's interest
    /// anchor keeps the registry at two dispatchers, so the union is at most
    /// `sometimes` and the capture's own `enabled()` decides. Reproduces the
    /// CI flake where `log_backend_drops_userinfo_and_query_from_provider`
    /// captured an empty buffer.
    #[test]
    fn capture_survives_unlocked_first_touch() {
        let _capture = crate::test_capture::CAPTURE_LOCK.blocking_lock();
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let poisoner_barrier = barrier.clone();
        let poisoner = std::thread::spawn(move || {
            poisoner_barrier.wait();
            LogObserver::new().record_event(&ObserverEvent::AgentStart {
                provider: "x".into(),
                model: "y".into(),
            });
            poisoner_barrier.wait();
        });
        let buffer = LogBuffer::default();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(buffer.clone())
            .with_max_level(tracing::Level::TRACE)
            .with_ansi(false)
            .finish();
        let guard = tracing::subscriber::set_default(subscriber);
        barrier.wait();
        barrier.wait();
        LogObserver::new().record_event(&ObserverEvent::AgentStart {
            provider: "custom:https://user:secret@host/v1?key=abc".into(),
            model: "claude-sonnet".into(),
        });
        drop(guard);
        poisoner.join().expect("poisoner thread");
        let captured =
            String::from_utf8(buffer.0.lock().expect("buffer lock").clone()).expect("utf-8 log");
        assert!(
            captured.contains("host"),
            "the capture was emptied by a first-touch poison: {captured:?}"
        );
    }

    #[test]
    fn log_observer_all_events_no_panic() {
        let obs = LogObserver::new();
        obs.record_event(&ObserverEvent::AgentStart {
            provider: "openrouter".into(),
            model: "claude-sonnet".into(),
        });
        obs.record_event(&ObserverEvent::AgentEnd {
            provider: "openrouter".into(),
            model: "claude-sonnet".into(),
            duration: Duration::from_millis(500),
            tokens_used: Some(100),
            cost_usd: Some(0.0015),
        });
        obs.record_event(&ObserverEvent::AgentEnd {
            provider: "openrouter".into(),
            model: "claude-sonnet".into(),
            duration: Duration::ZERO,
            tokens_used: None,
            cost_usd: None,
        });
        obs.record_event(&ObserverEvent::ToolCall {
            tool: "shell".into(),
            duration: Duration::from_millis(10),
            success: false,
        });
        obs.record_event(&ObserverEvent::ChannelMessage {
            channel: "telegram".into(),
            direction: "outbound".into(),
        });
        obs.record_event(&ObserverEvent::HeartbeatTick);
        obs.record_event(&ObserverEvent::Error {
            component: "provider".into(),
            message: "timeout".into(),
        });
    }

    /// Capture every tracing event emitted while the observer records.
    #[derive(Clone, Default)]
    struct LogBuffer(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for LogBuffer {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().expect("buffer lock").extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl tracing_subscriber::fmt::MakeWriter<'_> for LogBuffer {
        type Writer = Self;
        fn make_writer(&self) -> Self::Writer {
            self.clone()
        }
    }

    /// The log lines written for one `AgentStart` carrying `provider`.
    fn captured_agent_start(provider: &str) -> String {
        let _capture = crate::test_capture::CAPTURE_LOCK.blocking_lock();
        let buffer = LogBuffer::default();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(buffer.clone())
            .with_max_level(tracing::Level::TRACE)
            .with_ansi(false)
            .finish();
        let guard = tracing::subscriber::set_default(subscriber);
        LogObserver::new().record_event(&ObserverEvent::AgentStart {
            provider: provider.into(),
            model: "claude-sonnet".into(),
        });
        drop(guard);
        let bytes = buffer.0.lock().expect("buffer lock").clone();
        String::from_utf8(bytes).expect("log output is UTF-8")
    }

    #[test]
    fn log_backend_drops_userinfo_and_query_from_provider() {
        let captured = captured_agent_start("custom:https://user:secret@host/v1?key=abc");

        assert!(
            !captured.contains("secret"),
            "the password reached the log: {captured}"
        );
        assert!(
            !captured.contains("key=abc"),
            "the query reached the log: {captured}"
        );
        assert!(
            captured.contains("host"),
            "the host was dropped with the userinfo: {captured}"
        );
    }

    #[test]
    fn log_backend_keeps_a_plain_provider_id() {
        let captured = captured_agent_start("openrouter");

        assert!(
            captured.contains("openrouter"),
            "a provider id is logged as it was: {captured}"
        );
    }

    #[test]
    fn log_observer_all_metrics_no_panic() {
        let obs = LogObserver::new();
        obs.record_metric(&ObserverMetric::RequestLatency(Duration::from_secs(2)));
        obs.record_metric(&ObserverMetric::TokensUsed(0));
        obs.record_metric(&ObserverMetric::TokensUsed(u64::MAX));
        obs.record_metric(&ObserverMetric::ActiveSessions(1));
        obs.record_metric(&ObserverMetric::QueueDepth(999));
    }
}
