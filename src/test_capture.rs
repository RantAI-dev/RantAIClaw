//! The lock the tests that capture `tracing` output take, beside the
//! environment lock in [`crate::test_env`], the extraction-slot lock in
//! [`crate::test_slot`], the proxy-state lock in [`crate::test_proxy`] and
//! the auto-start-state lock in [`crate::test_autostart`].
//!
//! A test that needs a process-global resource to itself takes a lock **in
//! the test code**, never through a CI flag. The suite runs in parallel, and
//! a flag that serializes the whole suite is a workaround for a lock that is
//! missing.

use std::sync::OnceLock;

use tokio::sync::Mutex;

/// Records no events and keeps the tracing callsite registry non-empty.
///
/// **Why an anchor exists:** the interest cached for each `tracing` callsite
/// is process-global, and `set_default` recomputes it from the *currently
/// registered* dispatchers. When exactly one dispatcher is live — the state
/// the capture lock enforces — the lazy first touch of a callsite reads the
/// *calling thread's* current default instead, and a thread with no
/// subscriber installed caches `Interest::never()`. An unlocked emit that
/// first touches a capture's callsite inside its install → emit window (as
/// `log_observer_all_events_no_panic` does) poisons that cache and the
/// capture reads empty. Holding this anchor forever means every
/// recomputation unions at least two dispatchers, so a cached interest can
/// be at most `sometimes` — never `never` — and the capture's own
/// `enabled()` check decides the outcome. The anchor never becomes any
/// thread's current default, so it never receives an event.
struct InterestAnchor;

impl tracing::Subscriber for InterestAnchor {
    fn register_callsite(
        &self,
        _metadata: &'static tracing::Metadata<'static>,
    ) -> tracing::subscriber::Interest {
        tracing::subscriber::Interest::sometimes()
    }

    fn new_span(&self, _attrs: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(0x1)
    }

    fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}

    fn event(&self, _event: &tracing::Event<'_>) {}

    fn enabled(&self, _metadata: &tracing::Metadata<'_>) -> bool {
        false
    }

    fn enter(&self, _span: &tracing::span::Id) {}

    fn exit(&self, _span: &tracing::span::Id) {}
}

/// The ever-live anchor dispatch. Created on the first capture-lock
/// acquisition, i.e. before any capture installs its scoped subscriber.
static CAPTURE_ANCHOR: OnceLock<tracing::Dispatch> = OnceLock::new();

/// Registers the anchor dispatch if it is not registered yet.
fn ensure_capture_anchor() {
    let _ = CAPTURE_ANCHOR.get_or_init(|| tracing::Dispatch::new(InterestAnchor));
}

/// Serializes the tests that capture `tracing` output through a scoped
/// subscriber.
///
/// **The shared resource:** `tracing::subscriber::set_default` /
/// `tracing::subscriber::with_default` install a **process-visible** capture:
/// the dispatcher is thread-local, but `cargo test` runs the suite on a
/// thread pool and `#[tokio::test]` tasks share tokio worker threads, so two
/// captures can hold at the same time on one thread — task A installs its
/// subscriber, suspends at an `.await`, task B on the same worker installs
/// its own, and A's later events route to B's buffer while B's own capture
/// sees none of its events. The callsite interest cache is shared
/// process-wide, so concurrent installs also race on which subscriber an
/// event is enabled for. The capture then reads empty and the assertion
/// fails for a reason that has nothing to do with the code under test.
///
/// Every test that installs a scoped subscriber takes this lock for the
/// whole capture window, so install → emit → restore never interleaves with
/// another capture. The lock is in the test code on purpose: the global
/// subscriber is a production guarantee — one process, one log stream — and
/// it does not change here.
///
/// Taking the lock also registers the process-lifetime
/// [`InterestAnchor`], see its doc for why the anchor is what keeps a
/// first touch on another thread from caching `Interest::never()` for the
/// capture's callsite.
///
/// **The order:** a test that takes this lock takes the environment lock
/// ([`crate::test_env::ENV_LOCK`]) first, and the proxy lock
/// ([`crate::test_proxy::PROXY_STATE_LOCK`]) and the auto-start lock
/// ([`crate::test_autostart::AUTO_START_STATE_LOCK`]) before it as well
/// where they apply. The order is the same everywhere, so no test can hold
/// one while waiting for the other.
pub(crate) struct CaptureLock(Mutex<()>);

impl CaptureLock {
    /// Takes the lock, registering the interest anchor first. See
    /// [`CaptureLock`]'s struct doc for the protocol.
    pub(crate) fn blocking_lock(&self) -> tokio::sync::MutexGuard<'_, ()> {
        ensure_capture_anchor();
        self.0.blocking_lock()
    }

    /// Takes the lock, registering the interest anchor first. See
    /// [`CaptureLock`]'s struct doc for the protocol.
    pub(crate) async fn lock(&self) -> tokio::sync::MutexGuard<'_, ()> {
        ensure_capture_anchor();
        self.0.lock().await
    }
}

pub(crate) static CAPTURE_LOCK: CaptureLock = CaptureLock(Mutex::const_new(()));
