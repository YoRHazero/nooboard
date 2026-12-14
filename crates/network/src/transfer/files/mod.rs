//! Bounded disk staging and publication. No network or clipboard dependencies.
mod archive;
mod filesystem;
mod prepare;
mod receive;
#[cfg(test)]
mod tests;

use super::FileEntry;
use crate::error::{Failure as Error, InternalResult as Result};
pub use prepare::PreparedBatch;
pub use receive::IncomingBatch;
use std::sync::atomic::{AtomicBool, Ordering};

pub const CHUNK_BYTES: usize = 256 * 1024;

pub fn check_cancelled(cancelled: &AtomicBool) -> Result<()> {
    if cancelled.load(Ordering::Acquire) {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}
