//! Public capabilities never export application identity private material or derived keys.
use crate::runtime::{Request, Worker};
pub use crate::{
    error::{Error, Result},
    model::*,
    options::IdentityOptions,
    secret::SecretBytes,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tokio::{
    sync::{mpsc, oneshot, watch},
    task::JoinHandle,
};

pub struct IdentityService {
    handle: Identity,
    task: WorkerTask,
}

enum WorkerTask {
    Unjoined(JoinHandle<()>),
    Joined(Result<()>),
}
impl WorkerTask {
    async fn join(&mut self, timeout: std::time::Duration) -> Result<()> {
        let task = match self {
            Self::Unjoined(task) => task,
            Self::Joined(result) => return *result,
        };
        let result = tokio::time::timeout(timeout, task)
            .await
            .map_err(|_| Error::Timeout)?
            .map_err(|_| Error::Internal);
        *self = Self::Joined(result);
        result
    }
}
#[derive(Clone)]
pub struct Identity {
    requests: mpsc::Sender<Request>,
    stopping: Arc<AtomicBool>,
    status: watch::Receiver<IdentityStatus>,
    options: Arc<IdentityOptions>,
}
impl IdentityService {
    pub async fn start(
        config: IdentityConfig,
        options: IdentityOptions,
    ) -> Result<(Self, Identity)> {
        config.validate()?;
        options.validate()?;
        let runtime = tokio::runtime::Handle::try_current().map_err(|_| Error::InvalidInput)?;
        let (requests, receiver) = mpsc::channel(options.queue_capacity);
        let stopping = Arc::new(AtomicBool::new(false));
        let (ready, started) = oneshot::channel();
        let worker = Worker {
            config,
            options: options.clone(),
            requests: receiver,
            stopping: stopping.clone(),
            ready,
        };
        // A dedicated blocking worker also serves synchronous rustls signing callbacks.
        // It never waits for a task on the runtime that is currently requesting a signature.
        let task = runtime.spawn_blocking(move || worker.run());
        let status = match started.await.unwrap_or(Err(Error::Internal)) {
            Ok(status) => status,
            Err(error) => {
                let _ = task.await;
                return Err(error);
            }
        };
        let handle = Identity {
            requests,
            stopping,
            status,
            options: Arc::new(options),
        };
        Ok((
            Self {
                handle: handle.clone(),
                task: WorkerTask::Unjoined(task),
            },
            handle,
        ))
    }
    pub fn handle(&self) -> Identity {
        self.handle.clone()
    }
    pub async fn shutdown(&mut self) -> Result<()> {
        self.stop();
        self.task.join(self.handle.options.shutdown_timeout).await
    }
    fn stop(&self) {
        self.handle.stopping.store(true, Ordering::Release);
        let _ = self.handle.requests.try_send(Request::Wake);
    }
}
impl Drop for IdentityService {
    fn drop(&mut self) {
        self.stop();
    }
}
impl Identity {
    pub fn public_identity(&self) -> PublicIdentity {
        self.status.borrow().identity.clone()
    }
    pub fn status(&self) -> IdentityStatus {
        let mut status = self.status.borrow().clone();
        if status.state == ServiceState::Running && self.stopping.load(Ordering::Acquire) {
            status.state = ServiceState::Stopping;
        }
        status
    }
    fn admit(&self) -> Result<()> {
        if self.stopping.load(Ordering::Acquire) || self.requests.is_closed() {
            Err(Error::Stopped)
        } else {
            Ok(())
        }
    }
    async fn request<T>(
        &self,
        make: impl FnOnce(oneshot::Sender<Result<T>>) -> Request,
    ) -> Result<T> {
        self.admit()?;
        let (reply, receive) = oneshot::channel();
        self.requests
            .send(make(reply))
            .await
            .map_err(|_| Error::Stopped)?;
        receive.await.map_err(|_| Error::Stopped)?
    }
    pub async fn sign(&self, scheme: SignatureScheme, message: Vec<u8>) -> Result<Vec<u8>> {
        if message.len() > self.options.max_signing_bytes {
            return Err(Error::InvalidInput);
        }
        self.request(|reply| Request::Sign(scheme, message, reply))
            .await
    }
    /// For synchronous TLS signing APIs only. Does not call Tokio blocking_send/blocking_recv.
    /// The crypto worker is independent, so this also works on a current-thread runtime.
    pub fn sign_blocking(&self, scheme: SignatureScheme, message: &[u8]) -> Result<Vec<u8>> {
        self.admit()?;
        if message.len() > self.options.max_signing_bytes {
            return Err(Error::InvalidInput);
        }
        let (reply, receive) = std::sync::mpsc::sync_channel(1);
        self.requests
            .try_send(Request::SignBlocking(scheme, message.to_vec(), reply))
            .map_err(|e| match e {
                mpsc::error::TrySendError::Full(_) => Error::Busy,
                mpsc::error::TrySendError::Closed(_) => Error::Stopped,
            })?;
        receive
            .recv_timeout(self.options.signing_timeout)
            .map_err(|e| match e {
                std::sync::mpsc::RecvTimeoutError::Timeout => Error::Timeout,
                std::sync::mpsc::RecvTimeoutError::Disconnected => Error::Stopped,
            })?
    }
    pub async fn seal(
        &self,
        context: SecretContext,
        plaintext: SecretBytes,
    ) -> Result<SealedSecret> {
        self.options.validate_context(&context)?;
        if plaintext.expose_secret().len() > self.options.max_secret_bytes {
            return Err(Error::InvalidInput);
        }
        self.request(|reply| Request::Seal(context, plaintext, reply))
            .await
    }
    pub async fn open(&self, context: SecretContext, sealed: SealedSecret) -> Result<SecretBytes> {
        self.options.validate_context(&context)?;
        if sealed.version != 1 {
            return Err(Error::UnsupportedVersion);
        }
        if !(16..=self.options.max_secret_bytes + 16).contains(&sealed.ciphertext.len()) {
            return Err(Error::InvalidInput);
        }
        self.request(|reply| Request::OpenV1(context, sealed.nonce, sealed.ciphertext, reply))
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn joining_a_worker_is_retryable_and_replays_its_final_result() {
        let (release, wait) = oneshot::channel();
        let mut task = WorkerTask::Unjoined(tokio::spawn(async { wait.await.unwrap() }));
        let timeout = Duration::from_secs(5);
        tokio::select! {
            biased;
            result = task.join(timeout) => panic!("worker is still held: {result:?}"),
            () = std::future::ready(()) => {}
        }
        assert_eq!(task.join(Duration::ZERO).await, Err(Error::Timeout));
        release.send(()).unwrap();
        assert_eq!(task.join(timeout).await, Ok(()));
        assert_eq!(task.join(Duration::ZERO).await, Ok(()));

        let mut failed =
            WorkerTask::Unjoined(tokio::task::spawn_blocking(|| panic!("test worker")));
        assert_eq!(failed.join(timeout).await, Err(Error::Internal));
        assert_eq!(failed.join(Duration::ZERO).await, Err(Error::Internal));
    }

    #[tokio::test]
    async fn a_timed_out_blocking_signature_still_occupies_its_queue_slot() {
        let options = IdentityOptions {
            signing_timeout: Duration::from_millis(1),
            ..Default::default()
        };
        let (mut service, mut identity) =
            IdentityService::start(IdentityConfig::Ephemeral, options)
                .await
                .unwrap();
        let scheme = identity.public_identity().signature_schemes[0];
        // Hold the consumer to select exactly when the queued request is collected.
        let (sender, mut queue) = mpsc::channel(1);
        identity.requests = sender;
        assert_eq!(
            identity.sign_blocking(scheme, b"first"),
            Err(Error::Timeout)
        );
        assert_eq!(identity.sign_blocking(scheme, b"full"), Err(Error::Busy));
        let Request::SignBlocking(_, message, reply) = queue.try_recv().unwrap() else {
            panic!("expected the first blocking signature");
        };
        assert_eq!(message, b"first");
        assert!(reply.send(Ok(Vec::new())).is_err());
        drop(queue);
        assert_eq!(
            identity.sign_blocking(scheme, b"closed"),
            Err(Error::Stopped)
        );
        service.shutdown().await.unwrap();
    }
}
