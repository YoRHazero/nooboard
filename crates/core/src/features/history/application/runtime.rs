use super::state::HistoryState;
use crate::contracts::storage::{
    HistoryId, HistoryQuery, HistorySource, NewHistoryEntry, RecordHistory, SourceFilter,
};
use crate::features::history::domain::policy;
use crate::{
    Error, HistoryEntry, Result,
    configuration::ports::settings::ConfigurationPort,
    message::{Reply, request},
};
use tokio::sync::{mpsc, watch};
pub(crate) enum Request {
    Record {
        entry: NewHistoryEntry,
        history_generation: u64,
        clear_generation: u64,
    },
    Query {
        contains: String,
        local: Option<bool>,
        limit: u32,
        offset: u32,
        reply: Reply<Vec<HistoryEntry>>,
    },
    Get {
        id: i64,
        reply: Reply<HistoryEntry>,
    },
    Delete {
        id: i64,
        reply: Reply<()>,
    },
    Clear {
        reply: Reply<()>,
    },
}
#[derive(Clone)]
pub(crate) struct Handle {
    pub requests: mpsc::Sender<Request>,
    pub state: watch::Receiver<HistoryState>,
    pub stopped: watch::Receiver<bool>,
}
impl Handle {
    pub fn record(
        &self,
        text: String,
        peer: Option<String>,
        history_generation: u64,
        clear_generation: u64,
    ) -> Result<()> {
        let now = crate::clock::now_ms();
        self.requests
            .try_send(Request::Record {
                entry: NewHistoryEntry {
                    text,
                    source: peer.map_or(HistorySource::Local, HistorySource::Remote),
                    copied_at_ms: now,
                },
                history_generation,
                clear_generation,
            })
            .map_err(|_| Error::Busy)
    }
    pub async fn get(&self, id: i64) -> Result<HistoryEntry> {
        request(&self.requests, &self.stopped, |reply| Request::Get {
            id,
            reply,
        })
        .await
    }
}
pub(crate) fn channel(stopped: watch::Receiver<bool>) -> (Handle, Runtime) {
    let (requests, inbox) = mpsc::channel(64);
    let (state, receiver) = watch::channel(HistoryState::default());
    (
        Handle {
            requests,
            state: receiver,
            stopped,
        },
        Runtime { inbox, state },
    )
}
pub(crate) struct Runtime {
    inbox: mpsc::Receiver<Request>,
    state: watch::Sender<HistoryState>,
}
impl Runtime {
    pub async fn run(
        mut self,
        storage: std::sync::Arc<dyn crate::features::history::ports::storage::HistoryStore>,
        configuration: std::sync::Arc<dyn ConfigurationPort>,
        mut stop: watch::Receiver<bool>,
    ) -> Result<()> {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(30));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {biased;
             _=stop.changed()=>break,
             value=self.inbox.recv()=>match value{Some(value)=>self.handle(value,storage.as_ref(),configuration.as_ref()).await,None=>break},
             _=tick.tick()=>{match storage.prune(policy::retention(&configuration.current().settings,crate::clock::now_ms())).await{Ok(n)=>{if n>0{self.changed();}},Err(e)=>self.fault(e.to_string())}}
            }
        }
        self.inbox.close();
        while let Some(value) = self.inbox.recv().await {
            self.handle(value, storage.as_ref(), configuration.as_ref())
                .await;
        }
        Ok(())
    }
    fn changed(&self) {
        self.state.send_modify(|state| state.revision += 1);
    }
    fn fault(&self, error: String) {
        self.state.send_if_modified(|state| {
            if state.error.as_ref() == Some(&error) {
                return false;
            }
            state.error = Some(error);
            true
        });
    }
    async fn handle(
        &self,
        value: Request,
        storage: &dyn crate::features::history::ports::storage::HistoryStore,
        configuration: &dyn ConfigurationPort,
    ) {
        match value {
            Request::Record {
                entry,
                history_generation,
                clear_generation,
            } => {
                // Serializing this check with Clear closes the check-then-enqueue race.
                let config = configuration.current();
                if !config.settings.history
                    || config.history_generation != history_generation
                    || self.state.borrow().clear_generation != clear_generation
                {
                    return;
                }
                let retention = policy::retention(&config.settings, entry.copied_at_ms);
                match storage.record(RecordHistory { entry, retention }).await {
                    Ok(_) => self.changed(),
                    Err(e) => self.fault(e.to_string()),
                }
            }
            Request::Query {
                contains,
                local,
                limit,
                offset,
                reply,
            } => {
                let result = storage
                    .query(HistoryQuery {
                        contains,
                        source: match local {
                            None => SourceFilter::All,
                            Some(true) => SourceFilter::Local,
                            Some(false) => SourceFilter::Remote,
                        },
                        limit,
                        offset: u64::from(offset),
                    })
                    .await
                    .map(|p| p.entries.into_iter().map(Into::into).collect());
                let _ = reply.send(result);
            }
            Request::Get { id, reply } => {
                let result = async {
                    Ok(storage
                        .get(HistoryId::try_from(id)?)
                        .await?
                        .ok_or(Error::NotFound)?
                        .into())
                }
                .await;
                let _ = reply.send(result);
            }
            Request::Delete { id, reply } => {
                let result = async {
                    if !storage.delete(HistoryId::try_from(id)?).await? {
                        return Err(Error::NotFound);
                    }
                    self.changed();
                    Ok(())
                }
                .await;
                let _ = reply.send(result);
            }
            Request::Clear { reply } => {
                let result = storage.clear().await.map(|_| {
                    self.state.send_modify(|state| {
                        state.revision += 1;
                        state.clear_generation = state.revision;
                    })
                });
                let _ = reply.send(result);
            }
        }
    }
}
