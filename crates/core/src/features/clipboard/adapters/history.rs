use crate::{
    HistoryEntry, Result,
    contracts::PortFuture,
    features::{clipboard::ports::history::HistoryPort, history::History},
};
impl HistoryPort for History {
    fn clear_generation(&self) -> u64 {
        self.state.borrow().clear_generation
    }
    fn record(
        &self,
        text: String,
        peer: Option<String>,
        history_generation: u64,
        clear_generation: u64,
    ) -> Result<()> {
        self.record(text, peer, history_generation, clear_generation)
    }
    fn get(&self, id: i64) -> PortFuture<'_, HistoryEntry> {
        Box::pin(self.get(id))
    }
}
