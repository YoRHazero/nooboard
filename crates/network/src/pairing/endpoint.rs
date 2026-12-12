use super::{
    Contact, Control, Error, Event, PairingId, Result, control, endpoint_address, session,
};
use crate::listener::Listener;
use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    time::{Duration, Instant},
};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::{mpsc, watch},
    task::{JoinHandle, JoinSet},
};

pub struct Endpoint {
    pub address: SocketAddr,
    commands: mpsc::Sender<(Vec<SocketAddr>, session::Request)>,
    task: JoinHandle<()>,
    stop: watch::Sender<bool>,
}
impl Endpoint {
    pub(crate) async fn listen(address: SocketAddr) -> crate::error::InternalResult<TcpListener> {
        TcpListener::bind(endpoint_address(address))
            .await
            .map_err(crate::error::Failure::PairingBind)
    }
    pub async fn bind(
        address: SocketAddr,
        local: Contact,
        events: mpsc::Sender<Event>,
    ) -> crate::error::InternalResult<Self> {
        let listener = Self::listen(address).await?;
        let address = endpoint_address(listener.local_addr()?);
        let mut listener = Listener::new(listener);
        let identity = local;
        let (commands, mut jobs) = mpsc::channel::<(Vec<SocketAddr>, session::Request)>(4);
        let (stop, mut stopped) = watch::channel(false);
        let task = tokio::spawn(async move {
            let mut tasks = JoinSet::new();
            let mut recent = HashMap::<IpAddr, Instant>::new();
            loop {
                if *stopped.borrow() {
                    break;
                }
                tokio::select! {
                    _ = stopped.changed() => break,
                    (stream, address) = listener.accept() => {
                        recent.retain(|_, at| at.elapsed() < Duration::from_secs(3));
                        if tasks.len() >= 8 || recent.len() >= 256 || recent.contains_key(&address.ip()) {
                            continue;
                        }
                        recent.insert(address.ip(), Instant::now());
                        let Ok(id) = crate::random::new_session_id() else { continue; };
                        let (handle, actions, cancelled) = control();
                        tasks.spawn(session::run(
                            session::Request { id: PairingId(id), control: handle, actions, cancelled },
                            stream, identity.clone(), events.clone(), false,
                        ));
                    }
                    Some((addresses, mut request)) = jobs.recv() => {
                        let events = events.clone();
                        let local = identity.clone();
                        if tasks.len() >= 8 {
                            let _ = events.try_send(Event::Failed { id: request.id, error: Error::Busy });
                            continue;
                        }
                        tasks.spawn(async move {
                            let connect = async {
                                for address in addresses {
                                    if let Ok(Ok(stream)) = tokio::time::timeout(
                                        Duration::from_secs(2), TcpStream::connect(endpoint_address(address)),
                                    ).await {
                                        return Some(stream);
                                    }
                                }
                                None
                            };
                            let stream = tokio::select! {
                                result = tokio::time::timeout(Duration::from_secs(15), connect) => result.ok().flatten(),
                                _ = request.cancelled.changed() => None,
                            };
                            if let Some(stream) = stream {
                                session::run(request, stream, local, events, true).await;
                            } else {
                                let _ = events.send(Event::Failed { id: request.id, error: Error::Connect }).await;
                            }
                        });
                    }
                    _ = tasks.join_next(), if !tasks.is_empty() => {}
                }
            }
            tasks.abort_all();
            while tasks.join_next().await.is_some() {}
        });
        Ok(Self {
            address,
            commands,
            task,
            stop,
        })
    }
    pub async fn shutdown(mut self) -> crate::error::InternalResult<()> {
        self.stop.send_replace(true);
        (&mut self.task)
            .await
            .map_err(|_| crate::error::Failure::Internal)
    }
    pub fn connect(&self, id: PairingId, addresses: Vec<SocketAddr>) -> Result<Control> {
        let (handle, actions, cancelled) = control();
        self.commands
            .try_send((
                addresses,
                session::Request {
                    id,
                    control: handle.clone(),
                    actions,
                    cancelled,
                },
            ))
            .map_err(|_| Error::Busy)?;
        Ok(handle)
    }
}
impl Drop for Endpoint {
    fn drop(&mut self) {
        self.stop.send_replace(true);
    }
}
