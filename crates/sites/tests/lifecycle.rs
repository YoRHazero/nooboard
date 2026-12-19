mod support;
use nooboard_sites::*;
use std::{net::TcpListener, time::Duration};
use support::*;

#[tokio::test]
async fn independent_listeners_conflicts_and_shutdown() {
    let mut site = Site::new().await;
    site.write("index.html", "first");
    let first = site.serve(RoutingMode::Static).await;
    assert!(first.address.ip().is_loopback());
    assert_ne!(first.address.port(), 0);
    let original = site
        .sites
        .deployment_info(first.deployment_id)
        .await
        .unwrap();
    assert!(matches!(
        site.sites
            .start_site(start(&original, RoutingMode::Static))
            .await,
        Err(SitesError::Busy)
    ));
    assert!(matches!(
        site.sites.remove_deployment(first.deployment_id).await,
        Err(SitesError::Busy)
    ));
    site.write("index.html", "second");
    let info = site
        .sites
        .prepare_deployment(SiteId::new(), &site.source)
        .await
        .unwrap()
        .wait()
        .await
        .unwrap();
    let mut requested = start(&info, RoutingMode::Static);
    requested.port = first.address.port();
    assert!(matches!(
        site.sites.start_site(requested).await,
        Err(SitesError::PortInUse(_))
    ));
    let other = site
        .sites
        .start_site(start(&info, RoutingMode::Static))
        .await
        .unwrap();
    assert_ne!(first.address, other.address);
    assert_eq!(site.sites.snapshot().runs.len(), 2);
    let mut subscription = site.sites.subscribe();
    site.sites.stop_site(first.id).await.unwrap();
    assert!(
        matches!(subscription.events.recv().await, Ok(SitesEvent::RunFinished {id, result: Ok(())}) if id == first.id)
    );
    let _available = TcpListener::bind(first.address).unwrap();
    assert_eq!(
        Browser::connect(&other).await.get("/").await.body(),
        "second"
    );
    site.service.shutdown().await.unwrap();
    assert!(site.sites.snapshot().runs.is_empty());
    assert!(site.sites.snapshot().closing);
    assert!(matches!(
        site.sites.list_deployments().await,
        Err(SitesError::Closed)
    ));
    site.service.shutdown().await.unwrap();
}

#[tokio::test]
async fn stale_run_id_does_not_stop_a_replacement() {
    let mut site = Site::new().await;
    site.write("index.html", "hello");
    let info = site.prepare().await.unwrap();
    let mut request = start(&info, RoutingMode::Static);
    let run = site.sites.start_site(request.clone()).await.unwrap();
    request.port = run.address.port();
    let mut browser = Browser::connect(&run).await;
    assert_eq!(browser.get("/").await.body(), "hello");
    site.sites.stop_site(run.id).await.unwrap();
    let next = site.sites.start_site(request).await.unwrap();
    assert_ne!(run.id, next.id);
    assert_eq!(run.address, next.address);
    assert!(matches!(
        site.sites.stop_site(run.id).await,
        Err(SitesError::NotFound)
    ));
    site.service.shutdown().await.unwrap();
    assert!(tokio::net::TcpStream::connect(next.address).await.is_err());
}

#[test]
fn timed_out_shutdown_retains_repository_and_can_be_retried() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .unwrap()
        .block_on(async {
            let temp = tempfile::tempdir().unwrap();
            let mut options = SitesOptions::new(temp.path().join("sites"));
            options.shutdown_timeout = Duration::from_millis(100);
            let mut service = SitesService::start(options.clone()).await.unwrap();
            let (release, gate) = std::sync::mpsc::channel();
            let worker = tokio::task::spawn_blocking(move || gate.recv().unwrap());
            let task = service
                .handle()
                .prepare_deployment(SiteId::new(), temp.path())
                .await
                .unwrap();
            assert!(matches!(
                service.shutdown().await,
                Err(SitesError::ShutdownTimeout)
            ));
            let lock = std::fs::File::open(options.root.join(".sites.lock")).unwrap();
            assert!(lock.try_lock().is_err());
            release.send(()).unwrap();
            worker.await.unwrap();
            assert!(matches!(task.wait().await, Err(SitesError::Cancelled)));
            service.shutdown().await.unwrap();
            lock.try_lock().unwrap();
        });
}

#[tokio::test]
async fn client_handles_do_not_keep_subscriptions_open() {
    let mut site = Site::new().await;
    let mut observer = site.sites.subscribe();
    site.service.shutdown().await.unwrap();
    assert!(observer.snapshots.has_changed().is_err());
    assert!(matches!(
        observer.events.try_recv(),
        Err(tokio::sync::broadcast::error::TryRecvError::Closed)
    ));
    assert!(site.sites.subscribe().snapshots.borrow().closing);
}
