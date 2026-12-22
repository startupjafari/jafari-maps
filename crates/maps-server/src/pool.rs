//! A bounded pool for expensive requests: a fixed number of threads, a fixed
//! queue, a deadline. When it is full, new work is refused at once instead of
//! slowing down everything else.

use crate::error::{ApiError, ApiResult};
use axum::http::StatusCode;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::oneshot;

type Job = Box<dyn FnOnce() + Send>;

pub struct Pool {
    queue: SyncSender<Job>,
    timeout: Duration,
}

impl Pool {
    pub fn new(
        name: &str,
        threads: usize,
        queue: usize,
        timeout: Duration,
    ) -> std::io::Result<Self> {
        let (tx, rx) = sync_channel::<Job>(queue.max(1));
        let rx = Arc::new(Mutex::new(rx));
        for i in 0..threads.max(1) {
            let rx = rx.clone();
            std::thread::Builder::new()
                .name(format!("{name}-{i}"))
                .spawn(move || work(&rx))?;
        }
        Ok(Self { queue: tx, timeout })
    }

    /// Runs `f` on the pool. After the deadline the client gets an answer; a
    /// job still waiting in the queue is then dropped, one that already runs
    /// finishes in its thread (it cannot be interrupted).
    pub async fn run<T: Send + 'static>(
        &self,
        f: impl FnOnce() -> T + Send + 'static,
    ) -> ApiResult<T> {
        let (tx, rx) = oneshot::channel();
        let job: Job = Box::new(move || {
            if !tx.is_closed() {
                let _ = tx.send(f());
            }
        });
        self.queue.try_send(job).map_err(|e| match e {
            TrySendError::Full(_) => ApiError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "overloaded",
                "too many requests are waiting",
            )
            .retry(1),
            TrySendError::Disconnected(_) => ApiError::internal("the worker threads are gone"),
        })?;
        match tokio::time::timeout(self.timeout, rx).await {
            Ok(Ok(v)) => Ok(v),
            Ok(Err(_)) => Err(ApiError::internal("a worker task panicked")),
            Err(_) => Err(ApiError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "timeout",
                "the request took too long",
            )
            .retry(5)),
        }
    }
}

fn work(rx: &Mutex<Receiver<Job>>) {
    loop {
        let job = rx.lock().unwrap_or_else(|e| e.into_inner()).recv();
        let Ok(job) = job else {
            return; // the server is gone
        };
        // One bad request must not cost a thread.
        let _ = catch_unwind(AssertUnwindSafe(job));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn refuses_when_full_and_survives_panics() {
        let pool = Arc::new(Pool::new("t", 1, 1, Duration::from_millis(200)).unwrap());
        assert_eq!(pool.run(|| 7).await.unwrap(), 7);
        let e = pool.run(|| -> u8 { panic!("expected by the test") }).await;
        assert_eq!(e.unwrap_err().code, "internal");
        assert_eq!(pool.run(|| 8).await.unwrap(), 8);

        let (release, gate) = std::sync::mpsc::channel::<()>();
        let (started_tx, started) = oneshot::channel();
        let p = pool.clone();
        let slow = tokio::spawn(async move {
            p.run(move || {
                let _ = started_tx.send(());
                let _ = gate.recv();
            })
            .await
        });
        started.await.unwrap();
        let ran = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (p, r) = (pool.clone(), ran.clone());
        let queued = tokio::spawn(async move {
            p.run(move || r.store(true, std::sync::atomic::Ordering::SeqCst))
                .await
        });
        // Wait until the queue holds it.
        let full = loop {
            tokio::task::yield_now().await;
            if let Err(e) = pool.run(|| ()).await {
                break e;
            }
        };
        assert_eq!((full.code, full.retry_after), ("overloaded", Some(1)));
        assert_eq!(slow.await.unwrap().unwrap_err().code, "timeout");
        assert_eq!(queued.await.unwrap().unwrap_err().code, "timeout");
        release.send(()).unwrap();
        // The worker first has to clear the queue.
        while pool.run(|| ()).await.is_err() {
            tokio::task::yield_now().await;
        }
        assert!(
            !ran.load(std::sync::atomic::Ordering::SeqCst),
            "abandoned work is skipped"
        );
    }
}
