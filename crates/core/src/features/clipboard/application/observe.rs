use super::*;
use crate::contracts::clipboard::{Origin, Payload, ReadState};
impl Runtime {
    pub(super) async fn observe(&mut self, snapshot: Snapshot, allow_send: bool) -> Result<()> {
        // A clipboard notification can win the select against a configuration or
        // connection notification. Establish every newly eligible destination's
        // baseline before applying the policy, regardless of notification order.
        let clear_generation = self.history.clear_generation();
        let config = if allow_send {
            match self.refresh_routes().await {
                Ok(config) => config,
                Err(error) => {
                    // Missing baselines stay ineligible. Continue processing the
                    // observed text and routes that already have a baseline.
                    self.retry_settings(&error);
                    self.config.current()
                }
            }
        } else {
            self.config.current()
        };
        if snapshot.revision <= self.view.current.revision {
            return Ok(());
        }
        let revision = snapshot.revision;
        let text = match &snapshot.content {
            ReadState::Ready(Payload::Text(text)) if snapshot.origin != Origin::Application => {
                Some(text.clone())
            }
            _ => None,
        };
        self.set_current(snapshot, None);
        if let Some(text) = text {
            self.activity(
                crate::ActivityKind::Copied,
                activity_summary(&text),
                None,
                None,
                None,
            );
            if config.settings.history
                && let Err(e) = self.history.record(
                    text.clone(),
                    None,
                    config.history_generation,
                    clear_generation,
                )
            {
                self.fault(&e);
            }
            if allow_send {
                let targets = crate::features::clipboard::domain::policy::targets(
                    &config,
                    &self.network.status(),
                )
                .into_iter()
                .filter_map(|(id, window)| {
                    self.ready
                        .get(&id)
                        .is_some_and(|baseline| {
                            baseline.window == window && revision > baseline.clipboard_revision
                        })
                        .then_some(id)
                })
                .collect::<Vec<_>>();
                if !targets.is_empty() {
                    self.send_input(
                        send::Input::Automatic(text),
                        targets,
                        config.pause_generation,
                    )
                    .await?;
                }
            }
        }
        Ok(())
    }
}
