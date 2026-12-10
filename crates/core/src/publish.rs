//! Publish changed projections for features that keep a working view.
//! Configuration and history update their watches directly at commit or mutation.
use tokio::sync::watch;

/// A view that numbers its own changes.
pub(crate) trait Revised {
    fn revision_mut(&mut self) -> &mut u64;
}

pub(crate) trait Publish<T> {
    /// Replace the published value, notifying observers only if it differs.
    fn publish(&self, value: T) -> bool;
    /// Like `publish`, for a view that carries a revision: the revision advances
    /// only together with a change, so an unchanged view keeps its number.
    fn publish_revised(&self, value: T) -> bool
    where
        T: Revised;
}
impl<T: PartialEq> Publish<T> for watch::Sender<T> {
    fn publish(&self, value: T) -> bool {
        self.send_if_modified(|current| {
            if *current == value {
                return false;
            }
            *current = value;
            true
        })
    }
    fn publish_revised(&self, mut value: T) -> bool
    where
        T: Revised,
    {
        self.send_if_modified(|current| {
            let revision = *current.revision_mut();
            *value.revision_mut() = revision;
            if *current == value {
                return false;
            }
            *value.revision_mut() = revision.wrapping_add(1);
            *current = value;
            true
        })
    }
}
