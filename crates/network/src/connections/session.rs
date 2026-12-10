use super::{
    queue::Outbox,
    runtime::{SessionEvent, SessionEventKind},
    transport::tls_tcp::{Connection, ConnectionReceiver, ConnectionSender},
};
use crate::{
    error::{Failure, InternalResult as Result},
    transfer::protocol::Message,
};
use std::time::Duration;
use tokio::sync::mpsc;

pub(super) async fn run(
    connection: Connection,
    queue: Outbox,
    peer: String,
    generation: u64,
    events: mpsc::Sender<SessionEvent>,
) -> Result<()> {
    struct Close(Outbox);
    impl Drop for Close {
        fn drop(&mut self) {
            self.0.close();
        }
    }
    let _close = Close(queue.clone());
    let (mut sender, mut receiver) = connection.into_split();
    let result = {
        let incoming = read(&mut receiver, &queue, &peer, generation, &events);
        tokio::pin!(incoming);
        tokio::select! {
            result = write(&mut sender, &queue, &peer, generation, &events) => {
                if queue.is_closed() {
                    result
                } else {
                    queue.close();
                    // Keep the transport alive for the peer to consume our final
                    // notice. A write failure can also precede its Unpaired frame.
                    match tokio::time::timeout(Duration::from_secs(2), &mut incoming).await {
                        Ok(Err(Failure::Unpaired)) => Err(Failure::Unpaired),
                        _ => result,
                    }
                }
            },
            result = &mut incoming => result,
            _ = queue.closed() => Err(Failure::Disconnected),
        }
    };
    receiver.close().await;
    result
}
async fn write(
    sender: &mut ConnectionSender,
    queue: &Outbox,
    peer: &str,
    generation: u64,
    events: &mpsc::Sender<SessionEvent>,
) -> Result<()> {
    let mut heartbeat = tokio::time::interval(Duration::from_secs(5));
    heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            message = queue.next() => {
                let message = message.ok_or(Failure::Disconnected)?;
                if let Some(id) = message.text_id() {
                    events.try_send(SessionEvent {
                        peer: peer.into(), generation, kind: SessionEventKind::Started(id.clone()),
                    }).map_err(|_| Failure::Busy)?;
                }
                sender.send(&message).await?;
                if matches!(message, Message::Unpaired) {
                    return Ok(());
                }
                if let Some(id) = message.text_id() {
                    events.try_send(SessionEvent {
                        peer: peer.into(), generation, kind: SessionEventKind::Written(id.clone()),
                    }).map_err(|_| Failure::Busy)?;
                }
            },
            _ = heartbeat.tick() => sender.send(&Message::Ping).await?,
        }
    }
}
async fn read(
    receiver: &mut ConnectionReceiver,
    queue: &Outbox,
    peer: &str,
    generation: u64,
    events: &mpsc::Sender<SessionEvent>,
) -> Result<()> {
    loop {
        match receiver.receive().await? {
            Message::Unpaired => return Err(Failure::Unpaired),
            Message::Ping => match queue.control(Message::Pong) {
                // Revocation reserves the outbox for Unpaired. A late heartbeat
                // must not end this reader and cancel the pending final write.
                Ok(()) | Err(Failure::Disconnected) => {}
                Err(error) => return Err(error),
            },
            Message::Pong => {}
            message => events
                .try_send(SessionEvent {
                    peer: peer.into(),
                    generation,
                    kind: SessionEventKind::Message(message),
                })
                .map_err(|_| Failure::Busy)?,
        }
    }
}
