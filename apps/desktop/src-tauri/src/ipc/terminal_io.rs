//! Bounded WebView delivery. At most one output frame per subscription awaits an ACK.
//! Core retains the replay window and reports gaps if the view cannot keep up.
use super::{
    contracts::TerminalOutputFrame,
    errors::{self, UiError},
};
use nooboard_core::terminal::{CancellationToken, TerminalOutputSubscription};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};
use tauri::ipc::Channel;
use tokio::sync::watch;
struct Slot {
    serial: u64,
    token: CancellationToken,
    ack: watch::Sender<u64>,
    expected: Arc<AtomicU64>,
}
#[derive(Default)]
struct State {
    owner: Option<String>,
    sequence: u64,
    slots: HashMap<String, Slot>,
}
impl State {
    fn replace_owner(&mut self, owner: Option<String>) {
        for (_, slot) in self.slots.drain() {
            slot.token.cancel();
        }
        self.owner = owner;
    }
}
#[derive(Clone, Default)]
pub struct TerminalIo(Arc<Mutex<State>>);
/// The open request owns the slot until it hands this guard to the output pump.
pub struct OutputLease {
    registry: TerminalIo,
    owner: String,
    subscription: String,
    pub token: CancellationToken,
    serial: u64,
    ack: watch::Receiver<u64>,
    expected: Arc<AtomicU64>,
}
impl TerminalIo {
    pub fn activate(&self, owner: String) {
        self.0.lock().unwrap().replace_owner(Some(owner));
    }
    pub fn deactivate(&self, owner: &str) {
        let mut state = self.0.lock().unwrap();
        if state.owner.as_deref() == Some(owner) {
            state.replace_owner(None);
        }
    }
    pub fn clear(&self) {
        self.0.lock().unwrap().replace_owner(None);
    }
    pub fn begin(
        &self,
        owner: String,
        id: String,
        capacity: usize,
    ) -> Result<OutputLease, UiError> {
        if id.is_empty() || id.len() > 128 {
            return Err(errors::ui("subscription"));
        }
        let mut state = self.0.lock().unwrap();
        if state.owner.as_ref() != Some(&owner) {
            return Err(errors::ui("stopped"));
        }
        if state.slots.len() >= capacity {
            return Err(errors::ui("busy"));
        }
        if state.slots.contains_key(&id) {
            return Err(errors::ui("subscription"));
        }
        let token = CancellationToken::new();
        state.sequence = state.sequence.wrapping_add(1);
        let serial = state.sequence;
        let (ack, receiver) = watch::channel(0);
        let expected = Arc::new(AtomicU64::new(0));
        state.slots.insert(
            id.clone(),
            Slot {
                serial,
                token: token.clone(),
                ack,
                expected: expected.clone(),
            },
        );
        Ok(OutputLease {
            registry: self.clone(),
            owner,
            subscription: id,
            token,
            serial,
            ack: receiver,
            expected,
        })
    }
    pub fn acknowledge(&self, owner: &str, id: &str, sequence: u64) {
        let state = self.0.lock().unwrap();
        if state.owner.as_deref() == Some(owner)
            && let Some(slot) = state.slots.get(id)
            && slot.expected.load(Ordering::Acquire) == sequence
        {
            slot.ack.send_replace(sequence);
        }
    }
    pub fn detach(&self, owner: &str, id: &str) {
        let mut state = self.0.lock().unwrap();
        if state.owner.as_deref() == Some(owner)
            && let Some(slot) = state.slots.remove(id)
        {
            slot.token.cancel();
        }
    }
}
impl Drop for OutputLease {
    fn drop(&mut self) {
        let mut state = self.registry.0.lock().unwrap_or_else(|e| e.into_inner());
        if state.owner.as_ref() == Some(&self.owner)
            && state
                .slots
                .get(&self.subscription)
                .is_some_and(|slot| slot.serial == self.serial)
        {
            state.slots.remove(&self.subscription);
        }
    }
}
impl OutputLease {
    pub async fn pump(
        self,
        mut output: TerminalOutputSubscription,
        channel: Channel<TerminalOutputFrame>,
    ) {
        // Return the slot before dropping the channel sends its end marker.
        let mut lease = self;
        let mut sequence = 1u64;
        let mut frame = TerminalOutputFrame::Data {
            sequence: sequence.to_string(),
            offset: output.initial_output.offset.to_string(),
            bytes: output.initial_output.data,
        };
        loop {
            if lease.token.is_cancelled() {
                break;
            }
            lease.expected.store(sequence, Ordering::Release);
            if channel.send(frame).is_err() {
                break;
            }
            let acknowledged = tokio::select! {
                _ = lease.token.cancelled() => false,
                result = lease.ack.wait_for(|value| *value == sequence) => result.is_ok(),
            };
            if !acknowledged {
                break;
            }
            sequence = sequence.wrapping_add(1);
            let next = tokio::select! {
                _ = lease.token.cancelled() => break,
                next = output.stream.next() => next,
            };
            frame = match next {
                Ok(Some(chunk)) => TerminalOutputFrame::Data {
                    sequence: sequence.to_string(),
                    offset: chunk.offset.to_string(),
                    bytes: chunk.data,
                },
                Err(nooboard_core::terminal::TerminalOutputError::Lagged {
                    available_offset,
                    ..
                }) => TerminalOutputFrame::Gap {
                    sequence: sequence.to_string(),
                    offset: available_offset.to_string(),
                },
                Ok(None) => {
                    let _ = channel.send(TerminalOutputFrame::Closed);
                    break;
                }
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn dropping_a_pending_open_returns_its_slot() {
        let io = TerminalIo::default();
        io.activate("view".into());
        let (registered, ready) = tokio::sync::oneshot::channel();
        let opening = tokio::spawn({
            let io = io.clone();
            async move {
                let _lease = io.begin("view".into(), "output".into(), 1).unwrap();
                registered.send(()).unwrap();
                std::future::pending::<()>().await;
            }
        });
        ready.await.unwrap();
        assert!(io.begin("view".into(), "next".into(), 1).is_err());
        opening.abort();
        assert!(opening.await.unwrap_err().is_cancelled());
        assert!(io.begin("view".into(), "next".into(), 1).is_ok());
    }

    #[test]
    fn replacing_view_cancels_old_streams_but_stale_disconnect_keeps_new_owner() {
        let io = TerminalIo::default();
        io.activate("old".into());
        let old = io.begin("old".into(), "output".into(), 1).unwrap();
        assert!(io.begin("old".into(), "another".into(), 1).is_err());
        io.activate("new".into());
        assert!(old.token.is_cancelled());
        let new = io.begin("new".into(), "output".into(), 1).unwrap();
        io.deactivate("old");
        assert!(!new.token.is_cancelled());
        assert!(io.begin("old".into(), "other".into(), 2).is_err());
        io.activate("new".into());
        assert!(new.token.is_cancelled());
        let reopened = io.begin("new".into(), "output".into(), 1).unwrap();
        io.clear();
        assert!(reopened.token.is_cancelled());
    }
    #[test]
    fn only_expected_ack_is_accepted_and_stale_finish_cannot_remove_reused_slot() {
        let io = TerminalIo::default();
        io.activate("view".into());
        let old = io.begin("view".into(), "output".into(), 1).unwrap();
        old.expected.store(7, Ordering::Release);
        io.acknowledge("other", "output", 7);
        io.acknowledge("view", "output", 6);
        assert_eq!(*old.ack.borrow(), 0);
        io.acknowledge("view", "output", 7);
        assert_eq!(*old.ack.borrow(), 7);
        io.detach("view", "output");
        assert!(old.token.is_cancelled());
        let new = io.begin("view".into(), "output".into(), 1).unwrap();
        drop(old);
        assert!(io.begin("view".into(), "another".into(), 1).is_err());
        io.detach("view", "output");
        assert!(new.token.is_cancelled());
    }
}
