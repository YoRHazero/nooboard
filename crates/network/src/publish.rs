//! The single publication rule for status watches: a notification means the value changed.
//!
//! Each feature runtime owns its state and projects it in one `publish()`; that projection
//! goes through this trait. The supervisor only forwards, so it needs no comparison of its own.
use tokio::sync::watch;

pub(crate) trait Publish<T> {
    /// Replace the published value, notifying observers only if it differs.
    fn publish(&self, value: T) -> bool;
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
}
