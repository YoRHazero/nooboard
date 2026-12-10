use super::{
    domain::ReadyUpdate,
    ports::{DownloadedUpdate, InstallControl, UpdateSource},
};
use crate::error::{Error, Result};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::{Mutex as AsyncMutex, watch};

pub struct Updater {
    source: Arc<dyn UpdateSource>,
    installer: Arc<dyn InstallControl>,
    operation: AsyncMutex<()>,
    pending: Mutex<Option<Box<dyn DownloadedUpdate>>>,
    state: watch::Sender<Option<ReadyUpdate>>,
}
impl Updater {
    pub fn new(source: Arc<dyn UpdateSource>, installer: Arc<dyn InstallControl>) -> Self {
        Self {
            source,
            installer,
            operation: AsyncMutex::new(()),
            pending: Mutex::new(None),
            state: watch::channel(None).0,
        }
    }
    pub fn snapshot(&self) -> Option<ReadyUpdate> {
        self.state.borrow().clone()
    }
    pub fn subscribe(&self) -> watch::Receiver<Option<ReadyUpdate>> {
        self.state.subscribe()
    }
    pub async fn run(&self) {
        loop {
            self.check_once().await;
            tokio::time::sleep(Duration::from_secs(6 * 60 * 60)).await;
        }
    }
    async fn check_once(&self) {
        let Ok(_operation) = self.operation.try_lock() else {
            return;
        };
        if self.pending.lock().unwrap().is_some() {
            return;
        }
        // Missing releases, network failures and rejected signatures stay invisible.
        if let Ok(Some(update)) = self.source.download().await {
            let state = ReadyUpdate {
                version: update.version().into(),
                installing: false,
            };
            *self.pending.lock().unwrap() = Some(update);
            self.state.send_replace(Some(state));
        }
    }
    pub async fn install(&self) -> Result<()> {
        let _operation = self.operation.try_lock().map_err(|_| Error::Closing)?;
        let update = self
            .pending
            .lock()
            .unwrap()
            .take()
            .ok_or(Error::UpdateUnavailable)?;
        self.state.send_replace(Some(ReadyUpdate {
            version: update.version().into(),
            installing: true,
        }));
        let result = self.installer.install_and_restart(&*update).await;
        if result.is_err() {
            let state = ReadyUpdate {
                version: update.version().into(),
                installing: false,
            };
            *self.pending.lock().unwrap() = Some(update);
            self.state.send_replace(Some(state));
        } else {
            self.state.send_replace(None);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Future;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::sync::Notify;

    #[derive(Default)]
    struct Source {
        calls: AtomicUsize,
        entered: Notify,
        release: Notify,
    }
    struct Package;
    impl DownloadedUpdate for Package {
        fn version(&self) -> &str {
            "1.2.3"
        }
        fn install(&self) -> Future<'_, ()> {
            Box::pin(async { Ok(()) })
        }
    }
    impl UpdateSource for Source {
        fn download(&self) -> Future<'_, Option<Box<dyn DownloadedUpdate>>> {
            Box::pin(async {
                self.calls.fetch_add(1, Ordering::SeqCst);
                self.entered.notify_one();
                self.release.notified().await;
                Ok(Some(Box::new(Package) as Box<dyn DownloadedUpdate>))
            })
        }
    }
    #[derive(Default)]
    struct Installer(AtomicUsize);
    impl InstallControl for Installer {
        fn install_and_restart<'a>(&'a self, update: &'a dyn DownloadedUpdate) -> Future<'a, ()> {
            self.0.fetch_add(1, Ordering::SeqCst);
            update.install()
        }
    }
    #[tokio::test]
    async fn no_notice_or_install_before_verified_download_finishes() {
        let source = Arc::new(Source::default());
        let installer = Arc::new(Installer::default());
        let updater = Arc::new(Updater::new(source.clone(), installer.clone()));
        assert!(matches!(
            updater.install().await,
            Err(Error::UpdateUnavailable)
        ));
        let check = tokio::spawn({
            let updater = updater.clone();
            async move { updater.check_once().await }
        });
        tokio::time::timeout(Duration::from_secs(3), source.entered.notified())
            .await
            .unwrap();
        assert_eq!(updater.snapshot(), None);
        assert!(updater.install().await.is_err());
        updater.check_once().await;
        assert_eq!(source.calls.load(Ordering::SeqCst), 1);
        assert_eq!(installer.0.load(Ordering::SeqCst), 0);
        source.release.notify_one();
        tokio::time::timeout(Duration::from_secs(3), check)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(updater.snapshot().unwrap().version, "1.2.3");
        updater.install().await.unwrap();
        assert_eq!(installer.0.load(Ordering::SeqCst), 1);
        assert_eq!(updater.snapshot(), None);
    }
}
