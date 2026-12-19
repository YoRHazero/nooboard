mod support;
use nooboard_sites::*;
use std::fs;
use support::*;

#[tokio::test]
async fn import_is_independent_reopenable_and_exportable() {
    let mut site = Site::new().await;
    site.write(
        "index.html",
        r#"<title>A &amp; B</title><link rel="icon" href="logo.svg">
        <script src="./js/entry.js?v=1"></script>
        <script src="https://other.example/script.js"></script>
        <link rel="stylesheet" href="/missing.css">"#,
    );
    site.write("js/entry.js", "hello");
    site.write("logo.svg", "<svg/>");
    let inspection = site.sites.inspect(&site.source).await.unwrap();
    assert_eq!(inspection.title.as_deref(), Some("A & B"));
    assert!(inspection.has_favicon);
    assert_eq!(inspection.file_count, 3);
    assert_eq!(inspection.missing_assets, ["missing.css"]);
    let info = site.prepare().await.unwrap();
    assert_eq!(info.inspection, inspection);
    assert!(site.staging_empty());
    fs::remove_dir_all(&site.source).unwrap();
    assert!(matches!(
        SitesService::start(site.options.clone()).await,
        Err(SitesError::Locked)
    ));
    site.service.shutdown().await.unwrap();

    let abandoned = site
        .options
        .root
        .join("staging")
        .join(OperationId::new().to_string());
    fs::create_dir(&abandoned).unwrap();
    let mut reopened = SitesService::start(site.options.clone()).await.unwrap();
    let sites = reopened.handle();
    assert!(!abandoned.exists());
    assert!(sites.snapshot().runs.is_empty());
    assert_eq!(sites.list_deployments().await.unwrap(), [info.id]);
    assert_eq!(sites.deployment_info(info.id).await.unwrap(), info);
    let target = site.work.path().join("out");
    sites.export_deployment(info.id, &target).await.unwrap();
    assert_eq!(fs::read(target.join("js/entry.js")).unwrap(), b"hello");
    assert!(!target.join("site-id").exists());
    assert!(sites.export_deployment(info.id, &target).await.is_err());
    assert!(matches!(
        sites
            .export_deployment(info.id, site.options.root.join("test"))
            .await,
        Err(SitesError::Overlap)
    ));
    let run = sites
        .start_site(start(&info, RoutingMode::Static))
        .await
        .unwrap();
    let js = Browser::connect(&run).await.get("/js/entry.js").await;
    assert_eq!(js.body(), "hello");
    sites.stop_site(run.id).await.unwrap();
    sites.remove_deployment(info.id).await.unwrap();
    assert!(empty(site.options.root.join("deployments")));
    assert!(target.join("index.html").exists());
    reopened.shutdown().await.unwrap();
}

#[tokio::test]
async fn invalid_and_overlapping_sources_cannot_be_imported() {
    let mut site = Site::new().await;
    assert!(matches!(
        site.prepare().await,
        Err(SitesError::MissingEntry)
    ));
    for path in [
        site.work.path(),
        &site.options.root,
        &site.options.root.join("staging"),
    ] {
        assert!(matches!(
            site.sites.inspect(path).await,
            Err(SitesError::Overlap)
        ));
    }
    assert!(site.staging_empty());
    assert!(site.sites.list_deployments().await.unwrap().is_empty());
    site.service.shutdown().await.unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn source_links_and_special_files_never_enter_the_copy() {
    use std::os::unix::{fs::symlink, net::UnixListener};
    let mut site = Site::new().await;
    site.write("index.html", "ok");
    let path = site.source.join("unsafe");
    symlink(site.work.path(), &path).unwrap();
    assert!(matches!(site.prepare().await, Err(SitesError::InvalidPath)));
    fs::remove_file(&path).unwrap();
    let _socket = UnixListener::bind(&path).unwrap();
    assert!(matches!(site.prepare().await, Err(SitesError::InvalidPath)));
    assert!(site.staging_empty());
    site.service.shutdown().await.unwrap();
}

// Block the only file worker before admission so that cancellation cannot race
// the final rename on fast machines. No sleeps or large fixtures are needed.
#[test]
fn cancellation_and_duplicate_import_are_deterministic() {
    tokio::runtime::Builder::new_current_thread().enable_all().max_blocking_threads(1)
        .build().unwrap().block_on(async {
            let mut site = Site::new().await;
            site.write("index.html", "v1");
            let mut watch = site.sites.subscribe();
            let (release, gate) = std::sync::mpsc::channel();
            let worker = tokio::task::spawn_blocking(move || gate.recv().unwrap());
            let op = site.sites.prepare_deployment(site.id, &site.source).await.unwrap();
            let id = op.id();
            let current=watch.snapshots.borrow().operations[0].clone();
            assert_eq!(current.id, id);
            assert_eq!(site.sites.deployment_status(current.deployment_id).await.unwrap(), DeploymentStatus::Preparing(site.id));
            assert!(matches!(site.sites.prepare_deployment_with_id(SiteId::new(),current.deployment_id,&site.source).await, Err(SitesError::DeploymentConflict)));
            assert!(matches!(site.sites.prepare_deployment(site.id, &site.source).await, Err(SitesError::Busy)));
            site.sites.cancel_deployment(id).await.unwrap();
            release.send(()).unwrap();
            worker.await.unwrap();
            assert!(matches!(op.wait().await, Err(SitesError::Cancelled)));
            assert!(matches!(watch.events.recv().await, Ok(SitesEvent::DeploymentFinished { id: completed, result: Err(SitesError::Cancelled) }) if completed == id));
            assert!(watch.snapshots.borrow().operations.is_empty());
            assert!(site.staging_empty());
            assert!(site.sites.list_deployments().await.unwrap().is_empty());
            site.service.shutdown().await.unwrap();
        });
}

#[tokio::test]
async fn malformed_copy_is_isolated_and_failed_deletion_can_be_retried() {
    let mut site = Site::new().await;
    site.write("index.html", "ok");
    let a = site.prepare().await.unwrap();
    let b = site.prepare().await.unwrap();
    site.service.shutdown().await.unwrap();
    let folder = site.options.root.join("deployments").join(a.id.to_string());
    fs::remove_file(folder.join("public/index.html")).unwrap();
    let mut reopened = SitesService::start(site.options.clone()).await.unwrap();
    let sites = reopened.handle();
    assert!(matches!(
        sites.deployment_info(a.id).await,
        Err(SitesError::MissingEntry)
    ));
    assert_eq!(sites.deployment_info(b.id).await.unwrap(), b);

    let moved = site.work.path().join("moved");
    fs::rename(&folder, &moved).unwrap();
    fs::write(&folder, "unrelated file").unwrap();
    assert!(matches!(
        sites.remove_deployment(a.id).await,
        Err(SitesError::InvalidPath)
    ));
    assert!(sites.list_deployments().await.unwrap().contains(&a.id));
    assert!(matches!(
        sites.deployment_info(a.id).await,
        Err(SitesError::InvalidPath)
    ));
    assert_eq!(fs::read(&folder).unwrap(), b"unrelated file");
    fs::remove_file(&folder).unwrap();
    fs::rename(moved, &folder).unwrap();
    sites.remove_deployment(a.id).await.unwrap();
    assert_eq!(sites.list_deployments().await.unwrap(), [b.id]);
    reopened.shutdown().await.unwrap();
}

#[test]
fn pending_removal_stays_listed_and_rejects_new_readers_and_duplicate_deletes() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .unwrap()
        .block_on(async {
            let mut site = Site::new().await;
            site.write("index.html", "hello");
            let id = site.prepare().await.unwrap().id;
            // Hold the file worker. Poll removal first so the listing is queued
            // behind it on the same command channel, before disk deletion can run.
            let (release, gate) = std::sync::mpsc::channel();
            let worker = tokio::task::spawn_blocking(move || gate.recv());
            let deletion = site.sites.remove_deployment(id);
            tokio::pin!(deletion);
            let ids = tokio::select! {
                biased;
                result = &mut deletion => panic!("unexpected early completion: {result:?}"),
                ids = site.sites.list_deployments() => ids.unwrap(),
            };
            assert_eq!(ids, [id]);
            assert_eq!(
                site.sites.deployment_status(id).await.unwrap(),
                DeploymentStatus::Removing
            );
            assert!(matches!(
                site.sites
                    .prepare_deployment_with_id(site.id, id, &site.source)
                    .await,
                Err(SitesError::DeploymentConflict)
            ));
            let target = site.work.path().join("unexpected-export");
            let (info, export, duplicate) =
                tokio::time::timeout(std::time::Duration::from_secs(3), async {
                    tokio::join!(
                        site.sites.deployment_info(id),
                        site.sites.export_deployment(id, &target),
                        site.sites.remove_deployment(id),
                    )
                })
                .await
                .expect("busy replies should not wait for disk deletion");
            assert!(matches!(info, Err(SitesError::Busy)));
            assert!(matches!(export, Err(SitesError::Busy)));
            assert!(matches!(duplicate, Err(SitesError::Busy)));
            assert!(!target.exists());
            release.send(()).unwrap();
            worker.await.unwrap().unwrap();
            deletion.await.unwrap();
            assert!(site.sites.list_deployments().await.unwrap().is_empty());
            assert!(matches!(
                site.sites.deployment_info(id).await,
                Err(SitesError::NotFound)
            ));
            site.service.shutdown().await.unwrap();
        });
}

#[tokio::test]
async fn refuses_to_claim_unrelated_directories() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("index.html");
    fs::write(&file, "user data").unwrap();
    assert!(matches!(
        SitesService::start(SitesOptions::new(tmp.path())).await,
        Err(SitesError::InvalidPath)
    ));
    assert_eq!(fs::read(file).unwrap(), b"user data");
    assert_eq!(tmp.path().read_dir().unwrap().count(), 1);
}

#[tokio::test]
async fn named_import_verifies_ownership_and_never_replaces_existing_content() {
    let mut site = Site::new().await;
    site.write("index.html", "original");
    let id = DeploymentId::new();
    assert_eq!(
        site.sites.deployment_status(id).await.unwrap(),
        DeploymentStatus::Missing
    );
    let task = site
        .sites
        .prepare_deployment_with_id(site.id, id, &site.source)
        .await
        .unwrap();
    let info = task.wait().await.unwrap();
    assert_eq!(info.id, id);
    assert_eq!(
        site.sites.deployment_status(id).await.unwrap(),
        DeploymentStatus::Available(info)
    );
    site.write("index.html", "replaced");
    assert!(matches!(
        site.sites
            .prepare_deployment_with_id(site.id, id, &site.source)
            .await,
        Err(SitesError::DeploymentConflict)
    ));
    let folder = site.options.root.join("deployments").join(id.to_string());
    assert_eq!(
        fs::read(folder.join("public/index.html")).unwrap(),
        b"original"
    );
    fs::write(folder.join("site-id"), SiteId::new().to_string()).unwrap();
    assert!(matches!(
        site.sites.deployment_status(id).await,
        Err(SitesError::WrongSite)
    ));
    let occupied = DeploymentId::new();
    let path = site
        .options
        .root
        .join("deployments")
        .join(occupied.to_string());
    fs::create_dir(&path).unwrap();
    assert!(site.sites.deployment_status(occupied).await.is_err());
    let task = site
        .sites
        .prepare_deployment_with_id(site.id, occupied, &site.source)
        .await
        .unwrap();
    assert!(matches!(
        task.wait().await,
        Err(SitesError::DeploymentConflict)
    ));
    assert!(empty(path));
    site.service.shutdown().await.unwrap();
}
