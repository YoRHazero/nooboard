//! One bounded outbox per peer. Backpressure and closure never depend on the supervisor queue.
use crate::{
    error::{Failure, InternalResult as Result},
    transfer::{
        QueuePolicy,
        protocol::{Message, MessageId},
    },
};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};
use tokio::sync::Notify;

#[derive(Clone)]
pub(crate) struct Outbox(Arc<Inner>);
struct Inner {
    queue: Mutex<Queue>,
    ready: Notify,
    space: Notify,
    closed: Notify,
}
#[derive(Default)]
struct Queue {
    control: VecDeque<Message>,
    text: VecDeque<QueuedText>,
    discarded_text: Vec<MessageId>,
    bulk: VecDeque<Message>,
    closed: bool,
    revoked: bool,
    priority_run: u8,
    control_run: u8,
}
impl Queue {
    fn discard_pending(&mut self) {
        self.control.clear();
        self.bulk.clear();
        // Keep only the IDs that never left this bounded queue. The transport can
        // close before the transfer runtime receives its first write notification.
        self.discarded_text.extend(
            self.text
                .drain(..)
                .filter_map(|item| item.message.text_id().cloned()),
        );
    }
}
struct QueuedText {
    message: Message,
    policy: QueuePolicy,
}
impl Outbox {
    pub fn new() -> Self {
        Self(Arc::new(Inner {
            queue: Mutex::new(Queue::default()),
            ready: Notify::new(),
            space: Notify::new(),
            closed: Notify::new(),
        }))
    }
    pub fn text(&self, message: Message, policy: QueuePolicy) -> Result<Option<MessageId>> {
        let mut q = self.0.queue.lock().unwrap();
        if q.closed || q.revoked {
            return Err(Failure::Disconnected);
        }
        let replaced = if matches!(&policy, QueuePolicy::ReplaceTail(_))
            && q.text.back().is_some_and(|j| j.policy == policy)
        {
            q.text.pop_back().and_then(|j| j.message.text_id().cloned())
        } else {
            None
        };
        if q.text.len() >= 32 {
            return Err(Failure::Busy);
        }
        q.text.push_back(QueuedText { message, policy });
        self.0.ready.notify_one();
        Ok(replaced)
    }
    pub fn control(&self, message: Message) -> Result<()> {
        let mut q = self.0.queue.lock().unwrap();
        if q.closed || q.revoked {
            return Err(Failure::Disconnected);
        }
        if q.control.len() >= 64 {
            return Err(Failure::Busy);
        }
        q.control.push_back(message);
        self.0.ready.notify_one();
        Ok(())
    }
    pub async fn bulk(&self, message: Message) -> Result<()> {
        loop {
            let notified = self.0.space.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            {
                let mut q = self.0.queue.lock().unwrap();
                if q.closed || q.revoked {
                    return Err(Failure::Disconnected);
                }
                if q.bulk.len() < 2 {
                    q.bulk.push_back(message);
                    self.0.ready.notify_one();
                    return Ok(());
                }
            }
            notified.await;
        }
    }
    pub fn cancel(&self, id: &MessageId) -> bool {
        let mut q = self.0.queue.lock().unwrap();
        let before = q.text.len();
        q.text.retain(|j| j.message.text_id() != Some(id));
        q.bulk
            .retain(|m| !matches!(m, Message::Chunk { id: other, .. } if other == id));
        self.0.space.notify_waiters();
        before != q.text.len() || q.discarded_text.contains(id)
    }
    pub async fn next(&self) -> Option<Message> {
        loop {
            let ready = self.0.ready.notified();
            tokio::pin!(ready);
            ready.as_mut().enable();
            {
                let mut q = self.0.queue.lock().unwrap();
                if q.closed {
                    return None;
                }
                if q.revoked {
                    return q.control.pop_front();
                }
                // Reserve a turn for bulk after a bounded control/text burst.
                if q.priority_run < 8 || q.bulk.is_empty() {
                    if (q.control_run < 8 || q.text.is_empty())
                        && let Some(message) = q.control.pop_front()
                    {
                        q.control_run = q.control_run.saturating_add(1);
                        q.priority_run = q.priority_run.saturating_add(1);
                        return Some(message);
                    }
                    if let Some(text) = q.text.pop_front() {
                        q.control_run = 0;
                        q.priority_run = q.priority_run.saturating_add(1);
                        return Some(text.message);
                    }
                }
                if let Some(message) = q.bulk.pop_front() {
                    q.priority_run = 0;
                    self.0.space.notify_waiters();
                    return Some(message);
                }
            }
            ready.await;
        }
    }
    /// Stop admission, discard queued content, then send one authenticated notice.
    /// The session finishes any frame already being written before this final frame.
    pub fn revoke(&self) {
        let mut q = self.0.queue.lock().unwrap();
        if q.closed || q.revoked {
            return;
        }
        q.revoked = true;
        q.discard_pending();
        q.control.push_back(Message::Unpaired);
        self.0.ready.notify_waiters();
        self.0.space.notify_waiters();
    }
    pub fn close(&self) {
        let mut q = self.0.queue.lock().unwrap();
        q.closed = true;
        q.discard_pending();
        self.0.ready.notify_waiters();
        self.0.space.notify_waiters();
        self.0.closed.notify_waiters();
    }
    pub fn is_closed(&self) -> bool {
        self.0.queue.lock().unwrap().closed
    }
    pub async fn closed(&self) {
        loop {
            let notified = self.0.closed.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.is_closed() {
                return;
            }
            notified.await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn id(n: u64) -> MessageId {
        MessageId {
            session: "a".repeat(32),
            sequence: n,
        }
    }
    fn text(n: u64) -> Message {
        Message::Text {
            id: id(n),
            target_epoch: 1,
            text: n.to_string(),
        }
    }
    fn chunk(n: u64) -> Message {
        Message::Chunk {
            id: id(n),
            file: 0,
            offset: 0,
            bytes: vec![1],
        }
    }
    #[tokio::test]
    async fn revocation_discards_queued_content_and_sends_only_the_final_notice() {
        let queue = Outbox::new();
        queue.control(Message::Pong).unwrap();
        queue.text(text(1), QueuePolicy::Append).unwrap();
        queue.bulk(chunk(2)).await.unwrap();
        queue.revoke();
        assert!(queue.text(text(3), QueuePolicy::Append).is_err());
        assert!(queue.bulk(chunk(4)).await.is_err());
        assert!(queue.control(Message::Pong).is_err());
        assert_eq!(queue.next().await.unwrap(), Message::Unpaired);
        assert!(queue.next().await.is_none());
    }
}
