//! The lock the tests that capture `tracing` output take, beside the
//! environment lock in [`crate::test_env`], the extraction-slot lock in
//! [`crate::test_slot`], the proxy-state lock in [`crate::test_proxy`] and
//! the auto-start-state lock in [`crate::test_autostart`].
//!
//! A test that needs a process-global resource to itself takes a lock **in
//! the test code**, never through a CI flag. The suite runs in parallel, and
//! a flag that serializes the whole suite is a workaround for a lock that is
//! missing.

use tokio::sync::Mutex;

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
/// **The order:** a test that takes this lock takes the environment lock
/// ([`crate::test_env::ENV_LOCK`]) first, and the proxy lock
/// ([`crate::test_proxy::PROXY_STATE_LOCK`]) and the auto-start lock
/// ([`crate::test_autostart::AUTO_START_STATE_LOCK`]) before it as well
/// where they apply. The order is the same everywhere, so no test can hold
/// one while waiting for the other.
pub(crate) static CAPTURE_LOCK: Mutex<()> = Mutex::const_new(());
