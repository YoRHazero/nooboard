use crate::{Result, SitesError};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(Clone, Debug)]
pub struct SitesOptions {
    /// A dedicated, application-owned directory. Never point this at the source.
    pub root: PathBuf,
    pub queue_capacity: usize,
    pub event_capacity: usize,
    pub drain_timeout: Duration,
    pub shutdown_timeout: Duration,
}

impl SitesOptions {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            queue_capacity: 64,
            event_capacity: 128,
            drain_timeout: Duration::from_secs(5),
            shutdown_timeout: Duration::from_secs(15),
        }
    }
    pub(crate) fn validate(&self) -> Result<()> {
        if self.root.as_os_str().is_empty()
            || !(1..=65_536).contains(&self.queue_capacity)
            || !(1..=65_536).contains(&self.event_capacity)
            || [self.drain_timeout, self.shutdown_timeout]
                .iter()
                .any(|t| t.is_zero() || Instant::now().checked_add(*t).is_none())
        {
            return Err(SitesError::InvalidOptions);
        }
        Ok(())
    }
}
