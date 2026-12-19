mod response;
mod routing;

use super::Current;
use crate::{Result, RoutingMode, SitesError};
use hyper::{server::conn::http1, service::service_fn};
use hyper_util::rt::{TokioIo, TokioTimer};
use std::{
    convert::Infallible,
    io,
    net::{self, Ipv4Addr, SocketAddr},
    time::Duration,
};
use tokio::{
    net::{TcpListener, TcpStream},
    task::JoinSet,
};
use tokio_util::sync::CancellationToken;

pub(crate) struct Server {
    socket: TcpListener,
    address: SocketAddr,
    mode: RoutingMode,
    current: Current,
}

impl Server {
    pub fn bind(port: u16, mode: RoutingMode, current: Current) -> Result<Self> {
        // Keep the actual socket when assigning a port, including for port zero.
        let socket = net::TcpListener::bind((Ipv4Addr::LOCALHOST, port)).map_err(|error| {
            if error.kind() == io::ErrorKind::AddrInUse {
                SitesError::PortInUse(port)
            } else {
                error.into()
            }
        })?;
        socket.set_nonblocking(true)?;
        let address = socket.local_addr()?;
        Ok(Self {
            socket: TcpListener::from_std(socket)?,
            address,
            mode,
            current,
        })
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    pub async fn run(self, stop: CancellationToken, grace: Duration) -> Result<()> {
        let mut connections = JoinSet::new();
        let outcome = loop {
            tokio::select! {
                biased;
                _ = stop.cancelled() => break Ok(()),
                Some(_) = connections.join_next(), if !connections.is_empty() => {}
                accepted = self.socket.accept() => match accepted {
                    Ok((stream, _)) => {
                        connections.spawn(connection(stream, self.address, self.mode, self.current.clone(), stop.clone()));
                    }
                    Err(e) if matches!(e.kind(), io::ErrorKind::Interrupted | io::ErrorKind::ConnectionAborted | io::ErrorKind::ConnectionReset) => continue,
                    Err(e) => break Err(e.into()),
                },
            }
        };
        drop(self.socket);
        stop.cancel();
        let drain = async { while connections.join_next().await.is_some() {} };
        if tokio::time::timeout(grace, drain).await.is_err() {
            connections.shutdown().await;
        }
        outcome
    }
}

async fn connection(
    stream: TcpStream,
    address: SocketAddr,
    mode: RoutingMode,
    current: Current,
    stop: CancellationToken,
) {
    let service = service_fn(move |request| {
        let lease = current.load();
        async move { Ok::<_, Infallible>(response::serve(request, address, mode, lease).await) }
    });
    let connection = http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(Duration::from_secs(15))
        .serve_connection(TokioIo::new(stream), service);
    tokio::pin!(connection);
    tokio::select! {
        _ = &mut connection => {}
        _ = stop.cancelled() => {
            connection.as_mut().graceful_shutdown();
            let _ = connection.await;
        }
    }
}
