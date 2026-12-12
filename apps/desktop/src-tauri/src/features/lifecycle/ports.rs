use super::domain::PendingWork;
use crate::error::Future;
use std::{future::Future as StdFuture, pin::Pin};
pub type Interaction<'a, T> = Pin<Box<dyn StdFuture<Output = T> + Send + 'a>>;
pub trait BackendControl: Send + Sync {
    fn pending_work(&self) -> Interaction<'_, PendingWork>;
    fn shutdown(&self) -> Future<'_, ()>;
    fn resume(&self) -> Future<'_, ()>;
}
pub trait ExitInteraction: Send + Sync {
    fn confirm(&self, pending: PendingWork) -> Interaction<'_, bool>;
    fn failed(&self) -> Interaction<'_, ()>;
    fn exit(&self);
}
