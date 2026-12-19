use crate::{
    backend::{Deployment, files::Repository},
    model::{DeploymentId, DeploymentStatus, Result, SiteId, SitesError},
};
use std::collections::BTreeMap;

/// Keep a copy addressable until the filesystem confirms deletion.
pub(super) struct Catalog(BTreeMap<DeploymentId, Entry>);

enum Entry {
    Available(Deployment),
    Removing,
    Failed(SitesError),
    RemovalFailed(SitesError),
}

impl Catalog {
    pub fn load(repository: &Repository) -> Result<Self> {
        let mut entries = BTreeMap::new();
        for id in repository.list()? {
            let entry = repository
                .load(id)
                .map_or_else(Entry::Failed, Entry::Available);
            entries.insert(id, entry);
        }
        Ok(Self(entries))
    }

    pub fn ids(&self) -> Vec<DeploymentId> {
        self.0.keys().copied().collect()
    }

    pub fn contains(&self, id: DeploymentId) -> bool {
        self.0.contains_key(&id)
    }

    pub fn get(&self, id: DeploymentId) -> Result<&Deployment> {
        match self.0.get(&id).ok_or(SitesError::NotFound)? {
            Entry::Available(copy) => Ok(copy),
            Entry::Removing => Err(SitesError::Busy),
            Entry::Failed(error) | Entry::RemovalFailed(error) => Err(error.clone()),
        }
    }

    /// Compare the in-memory entry with the physical probe. An absent catalog
    /// entry on its own says nothing about a malformed or inaccessible folder.
    pub fn status(
        &self,
        id: DeploymentId,
        owner: Result<Option<SiteId>>,
    ) -> Result<DeploymentStatus> {
        match self.0.get(&id) {
            Some(Entry::Removing) => Ok(DeploymentStatus::Removing),
            Some(Entry::Failed(error)) => Err(error.clone()),
            Some(Entry::RemovalFailed(_)) => Ok(DeploymentStatus::RemovalFailed(
                owner?.ok_or(SitesError::InvalidPath)?,
            )),
            Some(Entry::Available(copy)) => match owner? {
                Some(site) if site == copy.info().site_id => {
                    Ok(DeploymentStatus::Available(copy.info().clone()))
                }
                Some(_) => Err(SitesError::WrongSite),
                None => Err(SitesError::InvalidPath),
            },
            None => match owner? {
                None => Ok(DeploymentStatus::Missing),
                Some(_) => Err(SitesError::DeploymentConflict),
            },
        }
    }

    pub fn for_site(&self, site: SiteId, id: DeploymentId) -> Result<&Deployment> {
        let deployment = self.get(id)?;
        if deployment.info().site_id != site {
            return Err(SitesError::WrongSite);
        }
        Ok(deployment)
    }

    pub fn register(&mut self, deployment: Deployment) {
        self.0
            .insert(deployment.info().id, Entry::Available(deployment));
    }

    /// Block new leases before handing existing readers to the removal worker.
    /// A damaged copy or failed removal has no readers left to drain.
    pub fn begin_removal(&mut self, id: DeploymentId) -> Result<Option<Deployment>> {
        let entry = self.0.get_mut(&id).ok_or(SitesError::NotFound)?;
        match std::mem::replace(entry, Entry::Removing) {
            Entry::Available(copy) => Ok(Some(copy)),
            Entry::Removing => Err(SitesError::Busy),
            Entry::Failed(_) | Entry::RemovalFailed(_) => Ok(None),
        }
    }

    pub fn finish_removal(&mut self, id: DeploymentId, result: &Result<()>) {
        debug_assert!(matches!(self.0.get(&id), Some(Entry::Removing)));
        match result {
            Ok(()) => {
                self.0.remove(&id);
            }
            Err(error) => {
                self.0.insert(id, Entry::RemovalFailed(error.clone()));
            }
        }
    }
}
