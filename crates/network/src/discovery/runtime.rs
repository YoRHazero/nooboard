use super::{LocalAddress, NearbyDevice, mdns::Discovery};
use crate::{
    error::{Failure, InternalResult as Result},
    publish::Publish,
};
use std::net::SocketAddr;
use tokio::sync::{mpsc, oneshot, watch};

pub(crate) enum Request {
    Addresses {
        reply: oneshot::Sender<Result<Vec<LocalAddress>>>,
    },
    Refresh {
        reply: oneshot::Sender<Result<()>>,
    },
    Enable {
        enabled: bool,
        reply: oneshot::Sender<Result<()>>,
    },
}
pub(crate) struct Handle {
    pub requests: mpsc::Sender<Request>,
    pub status: watch::Receiver<Vec<NearbyDevice>>,
}
pub(crate) struct Runtime {
    driver: Option<Discovery>,
    create_driver: fn(String) -> std::result::Result<Discovery, String>,
    start_enabled: bool,
    own_id: String,
    name: String,
    pairing: SocketAddr,
    sync: SocketAddr,
    requests: mpsc::Receiver<Request>,
    status: watch::Sender<Vec<NearbyDevice>>,
    stop: watch::Receiver<bool>,
    observed: watch::Receiver<Vec<NearbyDevice>>,
}
impl Runtime {
    pub fn new(
        own_id: String,
        name: String,
        pairing: SocketAddr,
        sync: SocketAddr,
        enabled: bool,
        capacity: usize,
        stop: watch::Receiver<bool>,
    ) -> (Self, Handle) {
        let (tx, requests) = mpsc::channel(capacity);
        let (status, rx) = watch::channel(vec![]);
        let (_, observed) = watch::channel(vec![]);
        let runtime = Self {
            create_driver: Discovery::new,
            start_enabled: enabled,
            driver: None,
            own_id,
            name,
            pairing,
            sync,
            requests,
            status,
            stop,
            observed,
        };
        (
            runtime,
            Handle {
                requests: tx,
                status: rx,
            },
        )
    }
    fn enable(&mut self) -> Result<()> {
        if self.driver.is_none() {
            let mut driver =
                (self.create_driver)(self.own_id.clone()).map_err(|_| Failure::Internal)?;
            driver
                .advertise(&self.name, self.pairing, self.sync.port(), true)
                .map_err(|_| Failure::Internal)?;
            self.observed = driver.subscribe();
            self.driver = Some(driver);
        }
        Ok(())
    }
    async fn disable(&mut self) -> Result<()> {
        let result = if let Some(driver) = self.driver.take() {
            driver.shutdown().await.map_err(|_| Failure::Internal)
        } else {
            Ok(())
        };
        self.publish();
        result
    }
    /// The only projection of this runtime's state: what an active driver currently observes.
    fn publish(&mut self) {
        let devices = if self.driver.is_some() {
            self.observed.borrow_and_update().clone()
        } else {
            vec![]
        };
        self.status.publish(devices);
    }
    pub async fn run(mut self) -> Result<()> {
        // Discovery is optional. Keep serving address queries, disable and explicit
        // retries even when daemon creation or registration failed at startup.
        if self.start_enabled {
            let _ = self.enable();
        }
        loop {
            if *self.stop.borrow() {
                break;
            }
            tokio::select! {
                _ = self.stop.changed() => break,
                request = self.requests.recv() => match request {
                    Some(Request::Addresses { reply }) => {
                        if !reply.is_closed() {
                            let pairing = self.pairing;
                            let sync = self.sync;
                            let result = tokio::task::spawn_blocking(move || super::pairing_addresses(pairing, sync))
                                .await.map_err(|_| Failure::Internal)
                                .and_then(|r| r.map_err(Failure::from));
                            let _ = reply.send(result);
                        }
                    },
                    Some(Request::Refresh { reply }) => {
                        if !reply.is_closed() {
                            let result = self.driver.as_mut()
                                .ok_or(Failure::InvalidArgument("discovery disabled"))
                                .and_then(|d| d.refresh().map_err(|_| Failure::Internal));
                            let _ = reply.send(result);
                        }
                    },
                    Some(Request::Enable { enabled, reply }) => {
                        if !reply.is_closed() {
                            let result = if enabled { self.enable() } else { self.disable().await };
                            let _ = reply.send(result);
                        }
                    },
                    None => break,
                },
                changed = self.observed.changed(), if self.driver.is_some() => {
                    if changed.is_err() {
                        let _ = self.disable().await;
                    } else {
                        self.publish();
                    }
                },
            }
        }
        self.requests.close();
        self.disable().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn unavailable_mdns_does_not_stop_the_worker_or_block_retries() {
        let (stop, stopped) = watch::channel(false);
        let address = "127.0.0.1:24817".parse().unwrap();
        let (mut runtime, handle) = Runtime::new(
            "a".repeat(64),
            "test".into(),
            address,
            address,
            true,
            4,
            stopped,
        );
        runtime.create_driver = |_| Err("unavailable".into());
        let task = tokio::spawn(runtime.run());
        for enabled in [true, false, true] {
            let (reply, received) = oneshot::channel();
            handle
                .requests
                .send(Request::Enable { enabled, reply })
                .await
                .unwrap();
            assert_eq!(received.await.unwrap().is_err(), enabled);
            assert!(handle.status.borrow().is_empty());
        }
        stop.send_replace(true);
        task.await.unwrap().unwrap();
    }
}
