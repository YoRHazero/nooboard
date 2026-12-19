use super::{
    Repository, check_cancelled,
    inspect::{Tree, regular_entry, scan},
};
use crate::{
    DeploymentInfo, DeploymentPhase, DeploymentProgress, Result, SitesError,
    backend::{Deployment, Lease},
};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

/// Only an import's private staging directory may be recursively cleaned up.
struct StagingDirectory(Option<PathBuf>);

impl StagingDirectory {
    fn create(path: &Path) -> Result<Self> {
        fs::create_dir(path)?;
        Ok(Self(Some(path.to_owned())))
    }
    fn commit(mut self) {
        self.0 = None;
    }
}

impl Drop for StagingDirectory {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = fs::remove_dir_all(path);
        }
    }
}

impl Repository {
    pub fn prepare(
        &self,
        source: &Path,
        mut progress: DeploymentProgress,
        stop: &CancellationToken,
        report: impl Fn(&DeploymentProgress),
    ) -> Result<Deployment> {
        check_cancelled(stop)?;
        let id = progress.deployment_id;
        self.ensure_unused(id)?;
        let source = self.external(source)?;
        let tree = scan(&source, stop)?;
        let stage = self.staging.join(progress.id.to_string());
        let pending = StagingDirectory::create(&stage)?;
        let public = stage.join("public");
        fs::write(stage.join("site-id"), progress.site_id.to_string())?;

        progress.phase = DeploymentPhase::Copying;
        progress.total_files = tree.inspection.file_count;
        progress.total_bytes = tree.inspection.total_bytes;
        report(&progress);
        let mut last = Instant::now();
        copy_tree(&source, &public, &tree, stop, |bytes, finished| {
            progress.copied_bytes += bytes;
            progress.copied_files += u64::from(finished);
            if last.elapsed() >= Duration::from_millis(50) {
                report(&progress);
                last = Instant::now();
            }
        })?;

        progress.phase = DeploymentPhase::Validating;
        report(&progress);
        let copy = scan(&public, stop)?;
        if copy.files != tree.files {
            return Err(SitesError::SourceChanged);
        }
        let destination = self.deployments.join(id.to_string());
        progress.phase = DeploymentPhase::Finalizing;
        report(&progress);
        check_cancelled(stop)?;
        // Commit point. Cancellation after this rename cannot undo a completed copy.
        self.ensure_unused(id)?;
        fs::rename(&stage, &destination)?;
        pending.commit();
        Ok(Deployment::new(
            DeploymentInfo {
                id,
                site_id: progress.site_id,
                inspection: copy.inspection,
            },
            destination.join("public"),
            copy.files.into_keys().collect(),
        ))
    }

    pub fn export(
        &self,
        lease: &Lease,
        destination: &Path,
        stop: &CancellationToken,
    ) -> Result<()> {
        let parent = destination.parent().ok_or(SitesError::InvalidPath)?;
        let name = destination.file_name().ok_or(SitesError::InvalidPath)?;
        let parent = if parent.as_os_str().is_empty() {
            Path::new(".")
        } else {
            parent
        };
        let destination = parent.canonicalize()?.join(name);
        if destination.starts_with(&self.root) {
            return Err(SitesError::Overlap);
        }
        let source = &lease.content().root;
        let tree = scan(source, stop)?;
        // The destination is user-owned as soon as it exists. Leave partial
        // exports in place even on cancellation or an I/O error.
        copy_tree(source, &destination, &tree, stop, |_, _| {})
    }
}

fn copy_tree(
    source: &Path,
    destination: &Path,
    tree: &Tree,
    stop: &CancellationToken,
    mut advance: impl FnMut(u64, bool),
) -> Result<()> {
    check_cancelled(stop)?;
    fs::create_dir(destination)?;
    for directory in &tree.directories {
        check_cancelled(stop)?;
        fs::create_dir(destination.join(directory))?;
    }
    let mut buffer = vec![0; 128 * 1024];
    for (name, length) in &tree.files {
        check_cancelled(stop)?;
        let path = source.join(name);
        let metadata = regular_entry(&path)?;
        if !metadata.is_file()
            || metadata.len() != *length
            || !path.canonicalize()?.starts_with(source)
        {
            return Err(SitesError::SourceChanged);
        }
        let mut reader = File::open(path)?;
        let mut writer = File::create_new(destination.join(name))?;
        let mut copied = 0;
        loop {
            check_cancelled(stop)?;
            let n = reader.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            copied += n as u64;
            if copied > *length {
                return Err(SitesError::SourceChanged);
            }
            writer.write_all(&buffer[..n])?;
            advance(n as u64, false);
        }
        if copied != *length || reader.metadata()?.modified().ok() != metadata.modified().ok() {
            return Err(SitesError::SourceChanged);
        }
        advance(0, true);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DeploymentId, OperationId, SiteId};

    #[test]
    fn interrupted_export_preserves_copied_files_and_other_writers() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("index.html"), "page").unwrap();
        fs::write(source.join("main.js"), "script").unwrap();
        let stop = CancellationToken::new();
        let repo = Repository::open(&temp.path().join("managed")).unwrap();
        let progress =
            DeploymentProgress::new(OperationId::new(), SiteId::new(), DeploymentId::new());
        let deployment = repo.prepare(&source, progress, &stop, |_| {}).unwrap();
        let lease = deployment.lease();
        let source = &lease.content().root;
        let tree = scan(source, &stop).unwrap();
        let destination = temp.path().join("export");
        let result = copy_tree(source, &destination, &tree, &stop, |_, finished| {
            if finished {
                fs::write(destination.join("notes.txt"), "user data").unwrap();
                stop.cancel();
            }
        });
        assert!(matches!(result, Err(SitesError::Cancelled)), "{result:?}");
        assert_eq!(
            fs::read(destination.join("notes.txt")).unwrap(),
            b"user data"
        );
        assert_eq!(fs::read(destination.join("index.html")).unwrap(), b"page");
        assert!(!destination.join("main.js").exists());
    }

    #[test]
    fn cancellation_before_commit_removes_even_a_fully_copied_tree() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("index.html"), "keep this").unwrap();
        let repo = Repository::open(&temp.path().join("managed")).unwrap();
        let stop = CancellationToken::new();
        let progress =
            DeploymentProgress::new(OperationId::new(), SiteId::new(), DeploymentId::new());
        let result = repo.prepare(&source, progress, &stop, |update| {
            if update.phase == DeploymentPhase::Finalizing {
                assert_eq!(update.copied_files, 1);
                assert_eq!(update.copied_bytes, update.total_bytes);
                stop.cancel();
            }
        });
        assert!(matches!(result, Err(SitesError::Cancelled)));
        assert!(repo.list().unwrap().is_empty());
        assert!(repo.staging.read_dir().unwrap().next().is_none());
        assert_eq!(fs::read(source.join("index.html")).unwrap(), b"keep this");
    }
}
