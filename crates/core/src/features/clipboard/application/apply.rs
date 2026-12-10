use super::*;
use crate::contracts::clipboard::Payload;
impl Runtime {
    pub(super) async fn apply(&mut self, payload: Payload, source: Option<String>) -> Result<()> {
        // Observe an external copy before overwriting it; only observed snapshots are promised.
        self.observe(self.clipboard.read().await?, true).await?;
        let snapshot = self.clipboard.write_content(payload).await?;
        self.set_current(snapshot, source);
        Ok(())
    }
}
