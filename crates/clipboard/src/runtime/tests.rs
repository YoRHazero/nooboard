use super::*;
use crate::{Clipboard, ClipboardService, Payload};
use std::sync::{Mutex, atomic::AtomicUsize};

struct Control {
    content: Mutex<ReadState>,
    revision: std::sync::atomic::AtomicU64,
    blocked: AtomicBool,
    failure: Mutex<Option<Error>>,
    started: AtomicUsize,
    dropped: AtomicBool,
}
impl Control {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            content: Mutex::new(ReadState::Ready(Payload::Text("already copied".into()))),
            revision: std::sync::atomic::AtomicU64::new(500),
            blocked: AtomicBool::new(false),
            failure: Mutex::new(None),
            started: AtomicUsize::new(0),
            dropped: AtomicBool::new(false),
        })
    }
}
struct Fake {
    control: Arc<Control>,
    operation: Option<Operation>,
}
impl Backend for Fake {
    fn revision(&self) -> u64 {
        self.control.revision.load(Ordering::SeqCst)
    }
    fn begin(&mut self, operation: Operation) -> Result<()> {
        assert!(self.operation.is_none());
        self.operation = Some(operation);
        self.control.started.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    fn poll(&mut self) -> Result<Progress> {
        if self.operation.is_none() {
            return Ok(Progress::Idle);
        }
        if matches!(self.operation, Some(Operation::Read))
            && self.control.blocked.load(Ordering::SeqCst)
        {
            return Ok(Progress::Pending);
        }
        let operation = self.operation.take().unwrap();
        if let Some(error) = self.control.failure.lock().unwrap().clone() {
            return Ok(Progress::Complete(Err(error)));
        }
        let written = matches!(operation, Operation::Write(_));
        if let Operation::Write(prepared) = operation {
            *self.control.content.lock().unwrap() = ReadState::Ready(prepared.payload);
            self.control.revision.fetch_add(1, Ordering::SeqCst);
        }
        Ok(Progress::Complete(Ok(Observation {
            revision: self.revision(),
            content: self.control.content.lock().unwrap().clone(),
            // Simulates macOS/Windows reads: the common runtime must attribute our own writes.
            origin: if written {
                Origin::Application
            } else {
                Origin::External
            },
        })))
    }
    fn cancel(&mut self) {
        self.operation = None;
    }
    fn wait(&mut self, wake: &Wake, timeout: Duration) -> Result<()> {
        wake.wait(timeout.min(Duration::from_millis(5)));
        Ok(())
    }
}
impl Drop for Fake {
    fn drop(&mut self) {
        self.control.dropped.store(true, Ordering::SeqCst);
    }
}
async fn start(control: &Arc<Control>) -> (ClipboardService, Clipboard) {
    let control = control.clone();
    ClipboardService::start_with(
        Options {
            poll_interval: Duration::from_millis(5),
            retry_interval: Duration::from_millis(5),
            operation_timeout: Duration::from_millis(100),
            queue_capacity: 1,
            ..Options::default()
        },
        move |_| {
            Ok(Box::new(Fake {
                control,
                operation: None,
            }))
        },
    )
    .await
    .unwrap()
}
async fn until(mut condition: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(2), async {
        while !condition() {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn transient_error_preserves_snapshot_and_recovery_updates_health() {
    let control = Control::new();
    let (service, clipboard) = start(&control).await;
    let original = clipboard
        .write(Payload::Text("local".into()))
        .await
        .unwrap();
    assert_eq!(original.origin, Origin::Application);
    assert_eq!(clipboard.read().await.unwrap(), original);
    let snapshots = clipboard.subscribe();
    let status = clipboard.subscribe_status();
    *control.failure.lock().unwrap() = Some(Error::Unavailable);
    assert_eq!(clipboard.read().await.unwrap_err(), Error::Timeout);
    assert_eq!(*snapshots.borrow(), Some(original));
    assert!(matches!(*status.borrow(), ServiceStatus::Unavailable(_)));
    *control.failure.lock().unwrap() = None;
    // Recovery is detected even if the native token has not changed, without a
    // new application request to trigger the next observation.
    until(|| *status.borrow() == ServiceStatus::Ready).await;
    assert_eq!(*status.borrow(), ServiceStatus::Ready);
    service.shutdown().await.unwrap();
}

#[tokio::test]
async fn stop_bypasses_a_full_queue_and_releases_native_resources() {
    let control = Control::new();
    let (service, clipboard) = start(&control).await;
    clipboard.read().await.unwrap();
    control.blocked.store(true, Ordering::SeqCst);
    let started = control.started.load(Ordering::SeqCst);
    let copy = clipboard.clone();
    let first = tokio::spawn(async move { copy.read().await });
    until(|| control.started.load(Ordering::SeqCst) > started).await;
    let mut queued = Vec::new();
    for _ in 0..8 {
        let copy = clipboard.clone();
        queued.push(tokio::spawn(async move { copy.read().await }));
    }
    tokio::task::yield_now().await;
    tokio::time::timeout(Duration::from_secs(1), service.shutdown())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.await.unwrap().unwrap_err(), Error::Stopped);
    for task in queued {
        assert_eq!(task.await.unwrap().unwrap_err(), Error::Stopped);
    }
    assert!(control.dropped.load(Ordering::SeqCst));
    assert_eq!(clipboard.read().await.unwrap_err(), Error::Stopped);
}
