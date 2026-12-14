use super::*;
use crate::contracts::clipboard::{Payload, ReadState};
use crate::contracts::network::OutgoingContent;

pub(super) enum Input {
    Automatic(String),
    Clipboard(Payload),
    Selection(Vec<crate::FileSource>),
}

impl Runtime {
    pub(super) async fn send_current(
        &mut self,
        revision: u64,
        pause_generation: u64,
        targets: Vec<String>,
    ) -> Result<MessageId> {
        let snapshot = self.clipboard.read().await?;
        if snapshot.revision != revision {
            // Refresh the preview without authorizing a different manual send.
            self.observe(snapshot, true).await?;
            return Err(Error::ClipboardChanged);
        }
        self.observe(snapshot.clone(), false).await?;
        let ReadState::Ready(payload) = snapshot.content else {
            return Err(Error::Ineligible);
        };
        self.send_input(Input::Clipboard(payload), targets, pause_generation)
            .await
    }
    pub(super) async fn send_input(
        &mut self,
        input: Input,
        targets: Vec<String>,
        pause_generation: u64,
    ) -> Result<MessageId> {
        let config = self.config.current();
        if config.settings.paused || config.pause_generation != pause_generation {
            return Err(Error::Paused);
        }
        if targets.is_empty() {
            return Err(Error::NoTargets);
        }
        config.targets(&targets)?;
        let automatic = matches!(input, Input::Automatic(_));
        let (kind, names, bytes, summary) = match &input {
            Input::Automatic(t) | Input::Clipboard(Payload::Text(t)) => {
                (None, vec![], t.len(), Some(activity_summary(t)))
            }
            Input::Clipboard(Payload::Image(image)) => (
                Some(crate::ContentKind::Image),
                vec!["image.png".into()],
                image.bytes().len(),
                None,
            ),
            Input::Selection(sources) => (
                Some(crate::ContentKind::Files),
                sources.iter().map(crate::FileSource::name).collect(),
                0,
                None,
            ),
            Input::Clipboard(Payload::Files(paths)) => (
                Some(crate::ContentKind::Files),
                paths
                    .iter()
                    .map(|p| {
                        p.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned()
                    })
                    .collect(),
                0,
                None,
            ),
        };
        let content = match input {
            Input::Selection(sources) => OutgoingContent::Selection(sources),
            Input::Clipboard(payload) => self.content.outgoing(payload).await?,
            Input::Automatic(text) => self.content.outgoing(Payload::Text(text)).await?,
        };
        // Recheck policy after potentially expensive image conversion.
        let latest = self.config.current();
        latest.targets(&targets)?;
        if latest.settings.paused || latest.pause_generation != pause_generation {
            return Err(Error::Paused);
        }
        let windows = if automatic {
            let mut expected = std::collections::BTreeMap::new();
            for id in &targets {
                let baseline = self.ready.get(id).ok_or(Error::Offline)?;
                if !latest.auto_send_enabled(id)
                    || latest.automatic_revisions.get(id).copied().unwrap_or(0)
                        != baseline.enabled_revision
                {
                    return Err(Error::Paused);
                }
                expected.insert(id.clone(), baseline.window);
            }
            Some(expected)
        } else {
            None
        };
        let deliveries = if kind.is_none() {
            targets.iter().map(|peer| (peer.clone(), None)).collect()
        } else {
            Default::default()
        };
        let id = self
            .network
            .send(
                crate::contracts::network::SendRequest {
                    targets,
                    content,
                    queue: if automatic {
                        crate::contracts::network::QueuePolicy::ReplaceTail("automatic-text".into())
                    } else {
                        crate::contracts::network::QueuePolicy::Append
                    },
                },
                windows,
            )
            .await?;
        self.view.operations.push_front(Operation {
            incoming_peer: None,
            image_revision: (kind == Some(crate::ContentKind::Image))
                .then_some(self.view.current.revision),
            id: id.clone(),
            automatic,
            deliveries,
            pause_generation,
            bytes,
            names,
            kind,
            at_ms: crate::clock::now_ms(),
        });
        self.prune();
        if let Some(summary) = summary {
            self.activity(
                crate::ActivityKind::Sent,
                summary,
                None,
                Some(id.clone()),
                None,
            );
        }
        Ok(id)
    }
}
