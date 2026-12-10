use crate::{
    backend::contract::{Backend, BackendFuture},
    *,
};
use std::{
    future::Future,
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    task::Poll,
    time::Duration,
};
use tokio::sync::{Notify, Semaphore};

struct Control {
    started: Notify,
    gate: Semaphore,
    calls: AtomicUsize,
    closed: AtomicBool,
    fail_close: AtomicBool,
    value: Mutex<Option<String>>,
}
impl Control {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            started: Notify::new(),
            gate: Semaphore::new(0),
            calls: AtomicUsize::new(0),
            closed: AtomicBool::new(false),
            fail_close: AtomicBool::new(false),
            value: Mutex::new(None),
        })
    }
}
struct Fake(Arc<Control>);
impl Backend for Fake {
    fn record_history(&self, _: RecordHistory) -> BackendFuture<'_, RecordOutcome> {
        Box::pin(async { panic!("unexpected history request") })
    }
    fn query_history(&self, _: HistoryQuery) -> BackendFuture<'_, HistoryPage> {
        Box::pin(async { panic!("unexpected history request") })
    }
    fn get_history(&self, _: HistoryId) -> BackendFuture<'_, Option<HistoryEntry>> {
        Box::pin(async { panic!("unexpected history request") })
    }
    fn delete_history(&self, _: HistoryId) -> BackendFuture<'_, bool> {
        Box::pin(async { panic!("unexpected history request") })
    }
    fn prune_history(&self, _: Retention) -> BackendFuture<'_, u64> {
        Box::pin(async { panic!("unexpected history request") })
    }
    fn clear_history(&self) -> BackendFuture<'_, u64> {
        Box::pin(async { panic!("unexpected history request") })
    }
    fn read_settings(&self, keys: Vec<String>) -> BackendFuture<'_, Vec<Option<String>>> {
        Box::pin(async move {
            Ok(keys
                .iter()
                .map(|_| self.0.value.lock().unwrap().clone())
                .collect())
        })
    }
    fn apply_settings(&self, changes: SettingsChanges) -> BackendFuture<'_, ()> {
        self.0.calls.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            self.0.started.notify_one();
            self.0.gate.acquire().await.unwrap().forget();
            *self.0.value.lock().unwrap() = changes.put.first().map(|s| s.value.clone());
            Ok(())
        })
    }
    fn close(&self) -> BackendFuture<'_, ()> {
        Box::pin(async {
            self.0.closed.store(true, Ordering::SeqCst);
            if self.0.fail_close.load(Ordering::SeqCst) {
                self.0.gate.acquire().await.unwrap().forget();
                return Err(Error::new(ErrorKind::Unavailable, "test close"));
            }
            Ok(())
        })
    }
}
fn start(control: &Arc<Control>) -> (StorageService, Storage) {
    StorageService::spawn(
        Box::new(Fake(control.clone())),
        Options { queue_capacity: 1 },
    )
}
fn change(value: &str) -> SettingsChanges {
    SettingsChanges {
        put: vec![Setting {
            key: "key".into(),
            value: value.into(),
        }],
        delete: vec![],
    }
}
async fn pending<T>(mut future: Pin<&mut impl Future<Output = T>>) {
    std::future::poll_fn(|cx| {
        assert!(future.as_mut().poll(cx).is_pending());
        Poll::Ready(())
    })
    .await;
}
async fn until(mut check: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(2), async {
        while !check() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn shutdown_bypasses_saturation_but_finishes_the_active_commit() {
    let control = Control::new();
    let (service, storage) = start(&control);
    let settings = storage.settings();
    let mut active = Box::pin(settings.apply(change("committed")));
    pending(active.as_mut()).await;
    control.started.notified().await;
    let mut queued = Box::pin(settings.apply(change("queued")));
    pending(queued.as_mut()).await;
    let mut backpressured = Box::pin(settings.apply(change("not enqueued")));
    pending(backpressured.as_mut()).await;
    assert_eq!(control.calls.load(Ordering::SeqCst), 1);

    fn assert_traits(_: &(impl Send + Sync + std::panic::UnwindSafe + std::panic::RefUnwindSafe)) {}
    #[allow(drop_bounds)]
    fn assert_explicit_drop(_: &impl Drop) {}
    assert_explicit_drop(&service);
    let shutdown = service.shutdown();
    assert_traits(&shutdown);
    let mut shutdown = Box::pin(shutdown);
    pending(shutdown.as_mut()).await;
    assert_eq!(
        settings.get("key").await.unwrap_err().kind(),
        ErrorKind::Stopped
    );
    assert_eq!(backpressured.await.unwrap_err().kind(), ErrorKind::Stopped);
    assert!(!control.closed.load(Ordering::SeqCst));
    drop(shutdown);
    control.gate.add_permits(1);
    active.await.unwrap();
    assert_eq!(queued.await.unwrap_err().kind(), ErrorKind::Stopped);
    until(|| control.closed.load(Ordering::SeqCst)).await;
    assert_eq!(control.calls.load(Ordering::SeqCst), 1);
    assert_eq!(control.value.lock().unwrap().as_deref(), Some("committed"));
}

#[tokio::test]
async fn cancelled_queued_write_is_skipped_and_cancelled_active_write_finishes() {
    let control = Control::new();
    let (service, storage) = start(&control);
    let settings = storage.settings();
    let mut active = Box::pin(settings.apply(change("kept")));
    pending(active.as_mut()).await;
    control.started.notified().await;
    let mut queued = Box::pin(settings.apply(change("cancelled")));
    pending(queued.as_mut()).await;
    drop(queued);
    drop(active);
    control.gate.add_permits(1);
    assert_eq!(settings.get("key").await.unwrap().as_deref(), Some("kept"));
    assert_eq!(control.calls.load(Ordering::SeqCst), 1);
    service.shutdown().await.unwrap();
}

#[tokio::test]
async fn queued_replies_are_stopped_before_close_finishes_or_reports_an_error() {
    let control = Control::new();
    control.fail_close.store(true, Ordering::SeqCst);
    let (service, storage) = start(&control);
    let settings = storage.settings();
    let mut active = Box::pin(settings.apply(change("active")));
    pending(active.as_mut()).await;
    control.started.notified().await;
    let mut queued = Box::pin(settings.apply(change("pending")));
    pending(queued.as_mut()).await;
    let mut shutdown = Box::pin(service.shutdown());
    pending(shutdown.as_mut()).await;

    control.gate.add_permits(1);
    active.await.unwrap();
    let error = queued.await.unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Stopped);
    assert_eq!(error.operation(), "storage service");
    assert!(std::error::Error::source(&error).is_none());
    until(|| control.closed.load(Ordering::SeqCst)).await;
    pending(shutdown.as_mut()).await;
    control.gate.add_permits(1);
    assert_eq!(shutdown.await.unwrap_err().operation(), "test close");
    assert_eq!(control.calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn shutdown_drains_outstanding_channel_permits_before_closing_backend() {
    use tokio::sync::{mpsc, watch};
    let control = Control::new();
    let (sender, receiver) = mpsc::channel(1);
    let (owner, lifetime) = watch::channel(());
    let permit = sender.try_reserve().unwrap();
    let mut actor = Box::pin(super::run(Box::new(Fake(control.clone())), receiver, owner));
    drop(lifetime);
    pending(actor.as_mut()).await;
    assert!(sender.is_closed());
    assert!(!control.closed.load(Ordering::SeqCst));
    drop(permit);
    actor.await.unwrap();
    assert!(control.closed.load(Ordering::SeqCst));
}
