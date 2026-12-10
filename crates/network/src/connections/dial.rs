//! Fair address selection across bounded connection rounds.
use crate::error::{Failure, InternalResult as Result};
use std::{future::Future, net::SocketAddr, time::Duration};

const ROUND_TIMEOUT: Duration = Duration::from_secs(10);

pub(super) fn order(next: &mut usize, mut addresses: Vec<SocketAddr>) -> Vec<SocketAddr> {
    if !addresses.is_empty() {
        let start = *next % addresses.len();
        addresses.rotate_left(start);
        *next = (start + 1) % addresses.len();
    }
    addresses
}

pub(super) async fn connect<T, F: Future<Output = Result<T>>>(
    addresses: Vec<SocketAddr>,
    mut attempt: impl FnMut(SocketAddr) -> F,
) -> Result<T> {
    tokio::time::timeout(ROUND_TIMEOUT, async {
        for address in addresses {
            match attempt(address).await {
                Ok(connection) => return Ok(connection),
                Err(Failure::Unpaired) => return Err(Failure::Unpaired),
                Err(_) => {}
            }
        }
        Err(Failure::Disconnected)
    })
    .await
    .unwrap_or(Err(Failure::Timeout))
}
