//! The threads librespot runs on.

use std::{
    pin::Pin,
    sync::LazyLock,
    task::{Context, Poll},
};

use tokio::{runtime::Runtime, task::JoinHandle};

use super::Error;

static RUNTIME: LazyLock<Runtime> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("spotify")
        .enable_all()
        .build()
        .expect("the system can start threads")
});

/// Work on librespot's threads, stopped if this is dropped.
pub struct Work<T>(JoinHandle<Result<T, Error>>);

pub fn spawn<T: Send + 'static>(
    work: impl Future<Output = Result<T, Error>> + Send + 'static,
) -> Work<T> {
    Work(RUNTIME.spawn(work))
}

impl<T> Future for Work<T> {
    type Output = Result<T, Error>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.0)
            .poll(cx)
            .map(|result| result.unwrap_or_else(|error| Err(Error::Unavailable(error.to_string()))))
    }
}

impl<T> Drop for Work<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}
