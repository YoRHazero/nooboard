use super::ports::{FilePicker, SelectedFiles, SelectedPath, SelectedTransfers};
use crate::error::Result;
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Default)]
struct Tray {
    dropped: Option<(Instant, Vec<PathBuf>)>,
    parcel: Option<(u64, Vec<SelectedPath>)>,
    serial: u64,
    site: Option<(String, PathBuf)>,
    site_serial: u64,
}
pub struct Selection {
    pub token: String,
    pub items: Vec<SelectedItem>,
}
#[derive(Debug, PartialEq, Eq)]
pub struct SelectedItem {
    pub name: String,
    pub folder: bool,
}

fn select_path(path: PathBuf, dropped: bool) -> Result<(SelectedPath, SelectedItem)> {
    use crate::error::Error;
    if !path.is_absolute() {
        return Err(Error::Selection);
    }
    let name = path
        .file_name()
        .ok_or(Error::Selection)?
        .to_string_lossy()
        .into_owned();
    let metadata = path.symlink_metadata().map_err(|_| Error::Selection)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err(Error::Selection);
        }
    }
    if metadata.is_file() {
        Ok((
            SelectedPath::File(path),
            SelectedItem {
                name,
                folder: false,
            },
        ))
    } else if dropped && metadata.is_dir() {
        Ok((
            SelectedPath::Folder(path),
            SelectedItem {
                name: format!("{name}.zip"),
                folder: true,
            },
        ))
    } else {
        Err(Error::Selection)
    }
}

pub struct FileSelection {
    picker: Arc<dyn FilePicker>,
    tray: Mutex<Tray>,
}
impl FileSelection {
    pub fn new(picker: Arc<dyn FilePicker>) -> Self {
        Self {
            picker,
            tray: Mutex::default(),
        }
    }
    pub async fn site_directory(&self) -> Result<Option<PathBuf>> {
        self.picker.directory().await
    }

    // Only the most recent native selection is redeemable. Never accept
    // a webview-provided path, or reuse a file transfer's selection.
    pub fn stage_site(&self, source: PathBuf) -> String {
        let mut tray = self.tray.lock().unwrap_or_else(|p| p.into_inner());
        tray.site_serial += 1;
        let token = format!("site-{}", tray.site_serial);
        tray.site = Some((token.clone(), source));
        token
    }

    pub fn take_site(&self, token: &str) -> Result<PathBuf> {
        self.tray
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .site
            .take_if(|(key, _)| key == token)
            .map(|(_, path)| path)
            .ok_or(crate::error::Error::Selection)
    }

    pub async fn upload(&self, target: &dyn SelectedTransfers, folder: bool) -> Result<()> {
        let selected = if folder {
            self.picker.directory().await?.map(|path| vec![path])
        } else {
            self.picker.files().await?
        };
        if let Some(paths) = selected {
            target.upload(paths).await?;
        }
        Ok(())
    }
    pub async fn download(&self, target: &dyn SelectedTransfers) -> Result<()> {
        if let Some(directory) = self.picker.download_directory().await? {
            target.download(directory).await?;
        }
        Ok(())
    }
    // Only the OS picker or a native drop can supply paths. The webview
    // receives display names and a handle for one explicit send.
    pub fn dropped(&self, paths: Vec<PathBuf>) {
        self.tray.lock().unwrap_or_else(|p| p.into_inner()).dropped = Some((Instant::now(), paths));
    }

    pub async fn select(&self, dropped: bool) -> Result<Option<Selection>> {
        let paths = if dropped {
            let mut tray = self.tray.lock().unwrap_or_else(|p| p.into_inner());
            tray.dropped
                .take()
                .filter(|(at, _)| at.elapsed() < Duration::from_secs(5))
                .ok_or(crate::error::Error::Selection)?
                .1
        } else {
            let Some(paths) = self.picker.files().await? else {
                return Ok(None);
            };
            paths
        };
        if paths.is_empty() || paths.len() > 256 {
            return Err(crate::error::Error::Selection);
        }
        let (paths, items) = tokio::task::spawn_blocking(move || {
            paths
                .into_iter()
                .map(|path| select_path(path, dropped))
                .collect::<Result<Vec<_>>>()
                .map(|items| items.into_iter().unzip())
        })
        .await
        .map_err(|_| crate::error::Error::Selection)??;
        let mut tray = self.tray.lock().unwrap_or_else(|p| p.into_inner());
        tray.serial += 1;
        let token = tray.serial;
        tray.parcel = Some((token, paths));
        Ok(Some(Selection {
            token: token.to_string(),
            items,
        }))
    }

    pub fn discard(&self, token: &str) {
        self.tray
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .parcel
            .take_if(|(id, _)| id.to_string() == token);
    }

    pub async fn send_files(&self, target: &dyn SelectedFiles, token: &str) -> Result<()> {
        let (id, paths) = self
            .tray
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .parcel
            .take_if(|(id, _)| id.to_string() == token)
            .ok_or(crate::error::Error::Selection)?;
        let result = target.send(paths.clone()).await;
        if result.is_err() {
            let mut tray = self.tray.lock().unwrap_or_else(|p| p.into_inner());
            if tray.serial == id {
                tray.parcel = Some((id, paths))
            }
        }
        result
    }

    pub async fn receive_directory(&self, target: &dyn SelectedFiles) -> Result<()> {
        if let Some(path) = self.picker.directory().await? {
            target.set_receive_directory(path).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::{Error, Future};

    struct Picker(bool);
    impl FilePicker for Picker {
        fn files(&self) -> Future<'_, Option<Vec<PathBuf>>> {
            Box::pin(async { Ok(self.0.then(|| vec![std::env::current_exe().unwrap()])) })
        }
        fn directory(&self) -> Future<'_, Option<PathBuf>> {
            Box::pin(async { Ok(self.0.then(|| PathBuf::from("directory"))) })
        }
    }
    struct Target(Mutex<Vec<SelectedPath>>);
    impl SelectedFiles for Target {
        fn send(&self, paths: Vec<SelectedPath>) -> Future<'_, ()> {
            Box::pin(async move {
                self.0.lock().unwrap().extend(paths);
                Ok(())
            })
        }
        fn set_receive_directory(&self, _: PathBuf) -> Future<'_, ()> {
            Box::pin(async { Err(Error::Preferences) })
        }
    }
    #[tokio::test]
    async fn cancelling_a_picker_has_no_effect_and_apply_failures_reach_the_caller() {
        let target = Target(Mutex::new(vec![]));
        let cancelled = FileSelection::new(Arc::new(Picker(false)));
        assert!(cancelled.select(false).await.unwrap().is_none());
        cancelled.receive_directory(&target).await.unwrap();
        assert!(target.0.lock().unwrap().is_empty());
        let selected = FileSelection::new(Arc::new(Picker(true)));
        let pick = selected.select(false).await.unwrap().unwrap();
        assert!(target.0.lock().unwrap().is_empty());
        selected.send_files(&target, &pick.token).await.unwrap();
        assert_eq!(
            *target.0.lock().unwrap(),
            vec![SelectedPath::File(std::env::current_exe().unwrap())]
        );
        assert!(selected.send_files(&target, &pick.token).await.is_err());
        assert!(selected.receive_directory(&target).await.is_err());
    }
    #[tokio::test]
    async fn site_selection_is_single_use_and_separate_from_transfers() {
        let service = FileSelection::new(Arc::new(Picker(true)));
        let transfer = service.select(false).await.unwrap().unwrap();
        let old = service.stage_site("old".into());
        let current = service.stage_site("dist".into());
        assert!(service.take_site(&transfer.token).is_err());
        assert!(service.take_site(&old).is_err());
        assert_eq!(service.take_site(&current).unwrap(), PathBuf::from("dist"));
        assert!(service.take_site(&current).is_err());
        service
            .send_files(&Target(Mutex::default()), &transfer.token)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn a_drop_is_claimed_once_and_must_match_the_current_selection() {
        let service = FileSelection::new(Arc::new(Picker(true)));
        let target = Target(Mutex::new(vec![]));
        let old = service.select(false).await.unwrap().unwrap();
        service.dropped(vec![std::env::current_exe().unwrap()]);
        let current = service.select(true).await.unwrap().unwrap();
        assert!(service.select(true).await.is_err());
        assert!(service.send_files(&target, &old.token).await.is_err());
        service.discard(&old.token);
        service.send_files(&target, &current.token).await.unwrap();
        service.dropped(vec![PathBuf::from("relative")]);
        assert!(service.select(true).await.is_err());
        let other = service.select(false).await.unwrap().unwrap();
        service.discard(&other.token);
        assert!(service.send_files(&target, &other.token).await.is_err());
    }

    #[tokio::test]
    async fn drops_preview_archives_but_authorize_only_the_original_typed_paths() {
        let root = tempfile::tempdir().unwrap();
        let a = root.path().join("相册.2026");
        let b = root.path().join("empty");
        let file = root.path().join("notes.zip");
        std::fs::create_dir(&a).unwrap();
        std::fs::create_dir(&b).unwrap();
        std::fs::write(&file, b"unchanged").unwrap();
        let service = FileSelection::new(Arc::new(Picker(false)));
        let target = Target(Mutex::default());
        service.dropped(vec![a.clone()]);
        let single = service.select(true).await.unwrap().unwrap();
        assert_eq!(
            single.items,
            [SelectedItem {
                name: "相册.2026.zip".into(),
                folder: true
            }]
        );
        service.discard(&single.token);
        assert!(!root.path().join("相册.2026.zip").exists());
        service.dropped(vec![a.clone(), file.clone(), b.clone()]);
        let mixed = service.select(true).await.unwrap().unwrap();
        assert_eq!(
            mixed.items,
            [
                SelectedItem {
                    name: "相册.2026.zip".into(),
                    folder: true
                },
                SelectedItem {
                    name: "notes.zip".into(),
                    folder: false
                },
                SelectedItem {
                    name: "empty.zip".into(),
                    folder: true
                },
            ]
        );
        service.send_files(&target, &mixed.token).await.unwrap();
        assert_eq!(
            *target.0.lock().unwrap(),
            [
                SelectedPath::Folder(a),
                SelectedPath::File(file),
                SelectedPath::Folder(b),
            ]
        );
    }
}
