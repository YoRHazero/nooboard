use crate::{
    Error, Result,
    features::sites::{
        domain::{config::Catalog, views::SitesAvailability},
        ports::repository::Repository,
    },
};
use std::sync::Arc;

/// Only the coordinator can write this document. Unknown commit outcomes fence
/// off subsequent writes until the exact previous or proposed value is observed.
pub(super) struct Store {
    repository: Arc<dyn Repository>,
    pub current: Catalog,
    uncertain: Option<Catalog>,
    pub availability: SitesAvailability,
}

impl Store {
    pub fn new(repository: Arc<dyn Repository>) -> Self {
        Self {
            repository,
            current: Catalog::default(),
            uncertain: None,
            availability: SitesAvailability::Unavailable,
        }
    }

    pub fn ready(&self) -> Result<()> {
        match self.availability {
            SitesAvailability::Ready => Ok(()),
            SitesAvailability::Unconfirmed => Err(Error::SitesUnconfirmed),
            _ => Err(Error::SitesUnavailable),
        }
    }

    pub async fn reload(&mut self) -> Result<()> {
        let observed = self.repository.load().await?;
        if let Some(candidate) = &self.uncertain
            && observed != self.current
            && observed != *candidate
        {
            return Err(Error::SitesUnconfirmed);
        }
        self.current = observed;
        self.uncertain = None;
        self.availability = SitesAvailability::Ready;
        Ok(())
    }

    pub fn validate(&self, next: &Catalog) -> Result<()> {
        next.validate()?;
        self.repository.check_size(next)
    }

    pub async fn commit(&mut self, mut next: Catalog) -> Result<()> {
        self.ready()?;
        if next == self.current {
            return Ok(());
        }
        next.revision = self
            .current
            .revision
            .checked_add(1)
            .ok_or(Error::Configuration)?;
        self.validate(&next)?;
        if let Err(error) = self.repository.save(&next).await {
            match self.repository.load().await {
                Ok(observed) if observed == next => {}
                Ok(observed) if observed == self.current => return Err(error),
                _ => {
                    self.uncertain = Some(next);
                    self.availability = SitesAvailability::Unconfirmed;
                    return Err(Error::SitesUnconfirmed);
                }
            }
        }
        self.current = next;
        Ok(())
    }
}
