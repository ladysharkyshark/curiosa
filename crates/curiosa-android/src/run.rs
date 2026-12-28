//! Where the calls of the core run.

use std::panic::{AssertUnwindSafe, resume_unwind};
use std::sync::LazyLock;

use curiosa_core::CallError;
use futures_util::FutureExt;
use tokio::runtime::{EnterGuard, Runtime};
use tokio::task::{AbortHandle, JoinHandle};

/// Kotlin is told here that there is something new to read. It can come from any thread.
#[uniffi::export(with_foreign)]
pub trait Listener: Send + Sync {
    /// Only makes a note of it, because this must not take long.
    fn changed(&self);
}

static TOKIO: LazyLock<Runtime> = LazyLock::new(|| {
    // Without threads, nothing of the app could work.
    Runtime::new().expect("Tokio should start")
});

/// For functions of the core that start something by themselves.
pub fn enter() -> EnterGuard<'static> {
    TOKIO.enter()
}

/// Stops a call when it is dropped.
pub struct Stop(AbortHandle);

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

fn spawn<T: Send + 'static>(call: impl Future<Output = T> + Send + 'static) -> JoinHandle<T> {
    TOKIO.spawn(call)
}

/// Runs something by itself, until this is dropped.
pub fn start(call: impl Future<Output = ()> + Send + 'static) -> Stop {
    Stop(spawn(call).abort_handle())
}

/// Runs a call until it is done, or until the future is dropped. A panic goes on to UniFFI, which makes an
/// exception from it.
pub async fn run<T: Send + 'static>(call: impl Future<Output = T> + Send + 'static) -> T {
    let task = spawn(call);
    let _stop = Stop(task.abort_handle());
    task.await.unwrap_or_else(|error| resume_unwind(error.into_panic()))
}

/// Runs a call, and gives its result to `done`, until this is dropped. A panic becomes an error, so that a
/// page doesn't wait forever.
pub fn load<T: Send + 'static, E: From<CallError> + Send + 'static>(
    call: impl Future<Output = Result<T, E>> + Send + 'static,
    done: impl FnOnce(Result<T, E>) + Send + 'static,
) -> Stop {
    let task = spawn(async move {
        let result = AssertUnwindSafe(call).catch_unwind().await;
        done(result.unwrap_or_else(|_| Err(CallError::Crashed("a bug in Curiosa".into()).into())));
    });
    Stop(task.abort_handle())
}

/// Runs a call to its end, also if nobody waits for it any more, and gives its result to `done`.
pub fn finish<T: Send + 'static>(
    call: impl Future<Output = T> + Send + 'static,
    done: impl FnOnce(T) + Send + 'static,
) {
    drop(spawn(async move { done(call.await) }));
}

/// The page goes on without the library.
pub fn log_problem<T, E: std::fmt::Display>(result: Result<T, E>) -> Option<T> {
    result.inspect_err(|error| log::warn!("{error}")).ok()
}

/// How many rows at the start are the same as before, and the others. So only what changed goes to Kotlin.
pub fn changed_rows<T: Clone + PartialEq>(before: &mut Vec<T>, now: Vec<T>) -> (u32, Vec<T>) {
    let same = before.iter().zip(&now).take_while(|(before, now)| before == now).count();
    let changed = now[same..].to_vec();
    *before = now;
    (same as u32, changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_changed_rows_are_sent() {
        let mut before = vec![];
        assert_eq!(changed_rows(&mut before, vec![1, 2]), (0, vec![1, 2]));
        assert_eq!(changed_rows(&mut before, vec![1, 2, 3]), (2, vec![3]));
        assert_eq!(changed_rows(&mut before, vec![1]), (1, vec![]));
        assert_eq!(changed_rows(&mut before, vec![4, 5]), (0, vec![4, 5]));
    }
}
