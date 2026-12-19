mod copy;
mod inspect;

use super::Deployment;
use crate::{
    DeploymentId, DeploymentInfo, OperationId, Result, SiteId, SiteInspection, SitesError,
};
use inspect::{directory, scan};
use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};
use tokio_util::sync::CancellationToken;

/// One writer owns the repository. All blocking calls run on the blocking pool.
pub(crate) struct Repository {
    root: PathBuf,
    staging: PathBuf,
    deployments: PathBuf,
    _lock: File,
}

fn ensure_directory(path: &Path) -> Result<()> {
    match fs::create_dir(path) {
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => directory(path),
        result => Ok(result?),
    }
}

fn check_cancelled(stop: &CancellationToken) -> Result<()> {
    if stop.is_cancelled() {
        Err(SitesError::Cancelled)
    } else {
        Ok(())
    }
}

impl Repository {
    pub fn open(path: &Path) -> Result<Self> {
        fs::create_dir_all(path)?;
        directory(path)?;
        let root = path.canonicalize()?;
        let marker = root.join(".sites.lock");
        // Never adopt (or clean staging inside) an unrelated non-empty directory.
        let lock = if marker.try_exists()? {
            if !inspect::regular_entry(&marker)?.is_file() {
                return Err(SitesError::InvalidPath);
            }
            File::options().read(true).write(true).open(marker)?
        } else {
            if fs::read_dir(&root)?.next().transpose()?.is_some() {
                return Err(SitesError::InvalidPath);
            }
            File::create_new(marker)?
        };
        lock.try_lock().map_err(|error| match error {
            fs::TryLockError::WouldBlock => SitesError::Locked,
            fs::TryLockError::Error(error) => error.into(),
        })?;
        let deployments = root.join("deployments");
        let staging = root.join("staging");
        ensure_directory(&deployments)?;
        ensure_directory(&staging)?;
        // Only staging is disposable. A stopped site can still reference any
        // completed copy, including one prepared just before a process exit.
        for item in fs::read_dir(&staging)? {
            let item = item?;
            if item.file_type()?.is_dir()
                && item.file_name().to_str().is_some_and(|name| {
                    name.parse::<OperationId>()
                        .is_ok_and(|id| id.to_string() == name)
                })
            {
                fs::remove_dir_all(item.path())?;
            }
        }
        Ok(Self {
            root,
            staging,
            deployments,
            _lock: lock,
        })
    }

    pub fn list(&self) -> Result<Vec<DeploymentId>> {
        let mut ids = Vec::new();
        for entry in fs::read_dir(&self.deployments)? {
            let entry = entry?;
            let name = entry.file_name();
            if let Some(name) = name.to_str()
                && let Ok(id) = name.parse::<DeploymentId>()
                && id.to_string() == name
                && entry.file_type()?.is_dir()
            {
                ids.push(id);
            }
        }
        Ok(ids)
    }

    fn occupied(&self, id: DeploymentId) -> Result<bool> {
        directory(&self.deployments)?;
        match fs::symlink_metadata(self.deployments.join(id.to_string())) {
            Ok(_) => Ok(true),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e.into()),
        }
    }

    pub(super) fn ensure_unused(&self, id: DeploymentId) -> Result<()> {
        if self.occupied(id)? {
            return Err(SitesError::DeploymentConflict);
        }
        Ok(())
    }

    pub fn owner(&self, id: DeploymentId) -> Result<Option<SiteId>> {
        if !self.occupied(id)? {
            return Ok(None);
        }
        let folder = self.deployments.join(id.to_string());
        directory(&folder)?;
        let owner = folder.join("site-id");
        if !inspect::regular_entry(&owner)?.is_file() {
            return Err(SitesError::InvalidPath);
        }
        let site_id: SiteId = fs::read_to_string(owner)?
            .parse()
            .map_err(|_| SitesError::InvalidPath)?;
        let public = folder.join("public");
        directory(&public)?;
        let index = public.join("index.html");
        if !index.try_exists()? || !inspect::regular_entry(&index)?.is_file() {
            return Err(SitesError::MissingEntry);
        }
        Ok(Some(site_id))
    }

    pub fn load(&self, id: DeploymentId) -> Result<Deployment> {
        let site_id = self.owner(id)?.ok_or(SitesError::NotFound)?;
        let public = self.deployments.join(id.to_string()).join("public");
        let tree = scan(&public, &CancellationToken::new())?;
        Ok(Deployment::new(
            DeploymentInfo {
                id,
                site_id,
                inspection: tree.inspection,
            },
            public,
            tree.files.into_keys().collect(),
        ))
    }

    fn external(&self, path: &Path) -> Result<PathBuf> {
        directory(path)?;
        let path = path.canonicalize()?;
        if path.starts_with(&self.root) || self.root.starts_with(&path) {
            return Err(SitesError::Overlap);
        }
        Ok(path)
    }

    pub fn inspect(&self, path: &Path, stop: &CancellationToken) -> Result<SiteInspection> {
        Ok(scan(&self.external(path)?, stop)?.inspection)
    }

    pub fn remove(&self, id: DeploymentId) -> Result<()> {
        let folder = self.deployments.join(id.to_string());
        if !folder.try_exists()? {
            return Ok(());
        }
        directory(&folder)?;
        fs::remove_dir_all(folder)?;
        Ok(())
    }
}
