use crate::backend::{self, Material};
use crate::{IdentityStatus, ServiceState, *};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tokio::sync::{mpsc, oneshot, watch};

type AsyncReply<T> = oneshot::Sender<Result<T>>;

pub(crate) enum Request {
    Sign(SignatureScheme, Vec<u8>, AsyncReply<Vec<u8>>),
    SignBlocking(
        SignatureScheme,
        Vec<u8>,
        std::sync::mpsc::SyncSender<Result<Vec<u8>>>,
    ),
    Seal(SecretContext, SecretBytes, AsyncReply<SealedSecret>),
    OpenV1(SecretContext, [u8; 24], Vec<u8>, AsyncReply<SecretBytes>),
    Wake,
}
pub(crate) struct Worker {
    pub config: IdentityConfig,
    pub options: IdentityOptions,
    pub requests: mpsc::Receiver<Request>,
    pub stopping: Arc<AtomicBool>,
    pub ready: oneshot::Sender<Result<watch::Receiver<IdentityStatus>>>,
}
impl Worker {
    pub fn run(mut self) {
        let material = match backend::load(self.config, &self.options) {
            Ok(material) => material,
            Err(error) => {
                let _ = self.ready.send(Err(error));
                return;
            }
        };
        let public = match material.public() {
            Ok(public) => public,
            Err(error) => {
                let _ = self.ready.send(Err(error));
                return;
            }
        };
        let (status, receiver) = watch::channel(IdentityStatus {
            state: ServiceState::Running,
            identity: public,
        });
        if self.ready.send(Ok(receiver)).is_err() {
            return;
        }
        struct Finished(watch::Sender<IdentityStatus>);
        impl Drop for Finished {
            fn drop(&mut self) {
                self.0.send_modify(|s| {
                    s.state = if std::thread::panicking() {
                        ServiceState::Failed
                    } else {
                        ServiceState::Stopped
                    }
                });
            }
        }
        let _finished = Finished(status);
        while let Some(request) = self.requests.blocking_recv() {
            if self.stopping.load(Ordering::Acquire) {
                break;
            }
            dispatch(&material, request);
        }
        self.requests.close();
        // Drop visible queued requests before Stopped. A sender holding a permit can still enqueue.
        while self.requests.try_recv().is_ok() {}
        drop(material); // Erase owned key material before announcing final worker completion.
    }
}
fn dispatch(material: &Material, request: Request) {
    match request {
        Request::Sign(scheme, message, reply) => {
            reply_if_open(reply, || material.sign(scheme, &message))
        }
        Request::SignBlocking(scheme, message, reply) => {
            let _ = reply.send(material.sign(scheme, &message));
        }
        Request::Seal(context, plaintext, reply) => {
            reply_if_open(reply, || material.seal(context, plaintext))
        }
        Request::OpenV1(context, nonce, ciphertext, reply) => {
            reply_if_open(reply, || material.open_v1(context, nonce, ciphertext))
        }
        Request::Wake => {}
    }
}

fn reply_if_open<T>(reply: AsyncReply<T>, compute: impl FnOnce() -> Result<T>) {
    if !reply.is_closed() {
        let _ = reply.send(compute());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_abandoned_async_request_skips_its_operation() {
        let (reply, response) = oneshot::channel::<Result<()>>();
        drop(response);
        reply_if_open(reply, || panic!("abandoned operation ran"));
    }
}
