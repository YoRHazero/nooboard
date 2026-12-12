use crate::{HistoryEntry, Result, contracts::PortFuture};
pub(crate) trait HistoryPort: Send + Sync {
    fn clear_generation(&self) -> u64;
    fn record(
        &self,
        text: String,
        peer: Option<String>,
        history_generation: u64,
        clear_generation: u64,
    ) -> Result<()>;
    fn get(&self, id: i64) -> PortFuture<'_, HistoryEntry>;
}
