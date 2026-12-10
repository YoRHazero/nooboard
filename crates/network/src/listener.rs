//! Accept-loop policy shared by the sync and pairing listeners. No feature state lives here.
//!
//! `accept()` errors describe one pending connection or the process's resources,
//! never the listening socket itself, so they must not end a listener's owner.
use std::{io, net::SocketAddr, time::Duration};
use tokio::{
    net::{TcpListener, TcpStream},
    time::Instant,
};

/// Long enough that descriptor or memory exhaustion cannot spin the runtime.
const RESOURCE_PAUSE: Duration = Duration::from_secs(1);

pub(crate) struct Listener {
    inner: TcpListener,
    resume_at: Option<Instant>,
}
impl Listener {
    pub fn new(inner: TcpListener) -> Self {
        Self {
            inner,
            resume_at: None,
        }
    }
    /// Waits for the next connection and never fails. Cancel-safe: a pending
    /// connection stays queued, and a pause keeps its deadline across calls, so
    /// other `select!` branches (including stop) are never blocked by it.
    pub async fn accept(&mut self) -> (TcpStream, SocketAddr) {
        loop {
            if let Some(resume_at) = self.resume_at {
                tokio::time::sleep_until(resume_at).await;
                self.resume_at = None;
            }
            match self.inner.accept().await {
                Ok(accepted) => return accepted,
                // Each such error consumes one queued connection, so retrying cannot spin.
                Err(error) if peer_aborted(&error) => {}
                Err(_) => self.resume_at = Some(Instant::now() + RESOURCE_PAUSE),
            }
        }
    }
}
/// Only errors about a single connection retry immediately. Anything else,
/// including unknown kinds, pauses instead of risking a busy loop.
fn peer_aborted(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::ConnectionAborted
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionRefused
            | io::ErrorKind::Interrupted
    )
}
