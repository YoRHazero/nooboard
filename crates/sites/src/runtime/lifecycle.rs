use super::{Command, Manager};
use crate::{Result, SitesError};
use tokio::sync::mpsc;

impl Manager {
    pub(super) async fn close(&mut self, commands: mpsc::Receiver<Command>) -> Result<()> {
        drop(commands);
        self.stop.cancel();
        for run in self.runs.values_mut() {
            run.begin_stop();
        }
        self.publish();
        // Blocking file work must acknowledge cancellation before the repository
        // lock can be released. A timeout in the public owner only stops waiting.
        let mut outcome = Ok(());
        while let Some(result) = self.tasks.join_next().await {
            match result {
                Ok(done) => self.finish(done),
                Err(_) => outcome = Err(SitesError::WorkerFailed),
            }
        }
        outcome
    }
}
