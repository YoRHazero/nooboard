pub(crate) mod request;
#[cfg(test)]
mod tests;
use crate::{Result, backend::contract::Backend};
use request::{Dispatch, Request};
use tokio::sync::{mpsc, watch};

pub(crate) async fn run(
    backend: Box<dyn Backend>,
    mut requests: mpsc::Receiver<Request>,
    owner: watch::Sender<()>,
) -> Result<()> {
    while !owner.is_closed() {
        let request = tokio::select! {
            biased;
            _ = owner.closed() => break,
            request = requests.recv() => match request { Some(request) => request, None => break },
        };
        // Stop has priority over work that has not begun. An active operation is
        // allowed to finish; shutting down must never pretend it was rolled back.
        if owner.is_closed() {
            request.dispatch(Dispatch::Reject).await;
            break;
        }
        request.dispatch(Dispatch::Run(backend.as_ref())).await;
    }
    requests.close();
    // A dropped reply becomes Stopped at the facade. Wait for permits already held by senders.
    while let Some(request) = requests.recv().await {
        request.dispatch(Dispatch::Reject).await;
    }
    backend.close().await
}
