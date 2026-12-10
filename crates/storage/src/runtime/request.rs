use crate::{
    HistoryEntry, HistoryId, HistoryPage, HistoryQuery, RecordHistory, RecordOutcome, Result,
    Retention, SettingsChanges,
    backend::contract::{Backend, BackendFuture},
};
use tokio::sync::oneshot;

pub(crate) enum Dispatch<'a> {
    Run(&'a dyn Backend),
    Reject,
}
pub(crate) struct Call<I, T> {
    pub input: I,
    pub reply: oneshot::Sender<Result<T>>,
}
impl<I, T> Call<I, T> {
    async fn dispatch<'a>(
        self,
        mode: Dispatch<'a>,
        run: impl FnOnce(&'a dyn Backend, I) -> BackendFuture<'a, T>,
    ) {
        match mode {
            Dispatch::Run(db) if !self.reply.is_closed() => {
                let _ = self.reply.send(run(db, self.input).await);
            }
            // Normal rejection wakes the waiter before releasing its input.
            _ => drop(self.reply),
        }
    }
}
pub(crate) enum Request {
    Record(Call<RecordHistory, RecordOutcome>),
    Query(Call<HistoryQuery, HistoryPage>),
    Get(Call<HistoryId, Option<HistoryEntry>>),
    Delete(Call<HistoryId, bool>),
    Prune(Call<Retention, u64>),
    Clear(Call<(), u64>),
    ReadSettings(Call<Vec<String>, Vec<Option<String>>>),
    ApplySettings(Call<SettingsChanges, ()>),
}
impl Request {
    pub async fn dispatch(self, mode: Dispatch<'_>) {
        match self {
            Self::Record(call) => call.dispatch(mode, Backend::record_history).await,
            Self::Query(call) => call.dispatch(mode, Backend::query_history).await,
            Self::Get(call) => call.dispatch(mode, Backend::get_history).await,
            Self::Delete(call) => call.dispatch(mode, Backend::delete_history).await,
            Self::Prune(call) => call.dispatch(mode, Backend::prune_history).await,
            Self::Clear(call) => call.dispatch(mode, |db, ()| db.clear_history()).await,
            Self::ReadSettings(call) => call.dispatch(mode, Backend::read_settings).await,
            Self::ApplySettings(call) => call.dispatch(mode, Backend::apply_settings).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oneshot::error::TryRecvError;

    struct Input {
        response: oneshot::Receiver<Result<()>>,
        expected_at_drop: TryRecvError,
    }
    impl Drop for Input {
        fn drop(&mut self) {
            assert_eq!(self.response.try_recv().unwrap_err(), self.expected_at_drop);
        }
    }

    #[tokio::test]
    async fn explicit_rejection_and_undispatched_drop_preserve_release_order() {
        let call = |expected_at_drop| {
            let (reply, response) = oneshot::channel();
            Call {
                input: Input {
                    response,
                    expected_at_drop,
                },
                reply,
            }
        };
        drop(call(TryRecvError::Empty));
        call(TryRecvError::Closed)
            .dispatch(Dispatch::Reject, |_, _| panic!("rejected work ran"))
            .await;
    }
}
