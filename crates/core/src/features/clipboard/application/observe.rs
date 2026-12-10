use super::*;
use crate::contracts::clipboard::{Origin, Payload, ReadState};
impl Runtime {
    pub(super) async fn observe(&mut self, snapshot: Snapshot, allow_send: bool) -> Result<()> {
        // A clipboard notification can win the select against a configuration or
        // connection notification. Establish every newly eligible destination's
        // baseline before applying the policy, regardless of notification order.
        let config = if allow_send {
            self.refresh_routes().await?
        } else {
            self.config.current()
        };
        if snapshot.revision <= self.observed {
            return Ok(());
        }
        self.observed = snapshot.revision;
        self.current = crate::CurrentClipboard::from_native(snapshot.clone(), None);
        if let ReadState::Ready(Payload::Image(image)) = &snapshot.content {
            self.pending_preview = Some((snapshot.revision, image.clone()));
            self.start_preview();
        }
        if snapshot.origin == Origin::Application {
            return Ok(());
        }
        if let ReadState::Ready(Payload::Text(text)) = snapshot.content {
            self.activity(crate::ActivityKind::Copied, &text, None, None, None);
            if let Err(e) = self.history.record(text.clone(), None, &config.settings) {
                self.fault(&e);
            }
            if allow_send {
                let targets = crate::features::clipboard::domain::policy::targets(
                    &config,
                    &self.network.status(),
                )
                .into_iter()
                .filter(|id| {
                    self.ready
                        .get(id)
                        .is_some_and(|baseline| snapshot.revision > baseline.clipboard_revision)
                })
                .collect::<Vec<_>>();
                if !targets.is_empty() {
                    self.send_payload(Payload::Text(text), targets, true)
                        .await?;
                }
            }
        }
        Ok(())
    }
}
