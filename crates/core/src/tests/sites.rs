//! Exercise the real AppService, Sites, loopback HTTP and SQLite with no system credentials.
use super::{Clipboard, bounded, settings, wait};
use crate::{sites::*, *};
use nooboard_storage::{Setting, SettingsChanges, StorageService};
use std::{
    fs,
    net::{Ipv4Addr, TcpListener},
    path::{Path, PathBuf},
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const KEY: &str = "core.sites.configuration";

struct Home {
    temp: tempfile::TempDir,
    source: PathBuf,
    root: PathBuf,
}

impl Home {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("book");
        let root = temp.path().join("sites");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("index.html"), "version one").unwrap();
        Self { temp, source, root }
    }
    fn database(&self) -> BackendConfig {
        BackendConfig::Sqlite(SqliteOptions::file(self.temp.path().join("app.db")))
    }
    fn input(&self) -> CreateSite {
        CreateSite {
            name: "  book  ".into(),
            source: self.source.clone(),
            ..Default::default()
        }
    }
    async fn open(&self) -> (AppService, App) {
        bounded(crate::app::startup::launch(crate::app::startup::Launch {
            options: Options {
                storage: self.database(),
                profile: "sites-test".into(),
                sites_root: Some(self.root.clone()),
                default_receive_directory: None,
            },
            defaults: settings(),
            identity: nooboard_identity::IdentityConfig::Ephemeral,
            clipboard_options: Default::default(),
            clipboard: Some(std::sync::Arc::new(Clipboard::new())),
            clipboard_service: None,
        }))
        .await
        .unwrap()
    }
    async fn document(&self, replacement: Option<String>) -> Option<String> {
        let (service, db) = StorageService::start(self.database(), Default::default())
            .await
            .unwrap();
        if let Some(value) = replacement {
            db.settings()
                .apply(SettingsChanges {
                    put: vec![Setting {
                        key: KEY.into(),
                        value,
                    }],
                    delete: vec![],
                })
                .await
                .unwrap();
        }
        let value = db.settings().get(KEY).await.unwrap();
        service.shutdown().await.unwrap();
        value
    }
    fn directory(&self, id: DeploymentId) -> PathBuf {
        self.root.join("deployments").join(id.to_string())
    }
}

async fn get(run: &SiteRun, path: &str) -> String {
    bounded(async {
        let mut stream=tokio::net::TcpStream::connect(run.address).await.unwrap();
        stream.write_all(format!("GET {path} HTTP/1.1\r\nHost: {}\r\nAccept: text/html\r\nConnection: close\r\n\r\n",run.address).as_bytes()).await.unwrap();
        let mut data=String::new();
        stream.read_to_string(&mut data).await.unwrap();
        assert!(data.starts_with("HTTP/1.1 200"),"{data}");
        data.split_once("\r\n\r\n").unwrap().1.to_owned()
    }).await
}

async fn cleaned(app: &App) {
    bounded(async {
        let mut view = app.sites().subscribe();
        loop {
            if view.borrow_and_update().reclaim.is_empty() {
                break;
            }
            view.changed().await.unwrap();
        }
    })
    .await;
}

#[tokio::test]
async fn live_update_export_and_reopen_after_removing_the_original() {
    let home = Home::new();
    let (mut owner, app) = home.open().await;
    let sites = app.sites();
    assert_eq!(app.snapshot().sites.availability, SitesAvailability::Ready);
    assert_eq!(sites.inspect(&home.source).await.unwrap().file_count, 1);
    // Other tests start independent workspaces in parallel. Use a dedicated
    // high port so they cannot claim our auto-selection during the restart gap.
    let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let created = sites
        .create_site(CreateSite {
            port: Some(port),
            start_now: true,
            auto_start: true,
            routing: RoutingMode::SinglePageApplication,
            ..home.input()
        })
        .await
        .unwrap();
    let id = created.site_id;
    let first = created.run.unwrap();
    assert_eq!(get(&first, "/library").await, "version one");
    assert_eq!(sites.start_site(id).await.unwrap().id, first.id);
    assert!(matches!(
        sites
            .update_site(
                id,
                SitePatch {
                    port: Some(None),
                    ..Default::default()
                }
            )
            .await,
        Err(Error::Busy)
    ));
    sites
        .update_site(
            id,
            SitePatch {
                description: Some(Some("second edition".into())),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let wrong = home.temp.path().join("missing");
    assert!(sites.redeploy(id, wrong).await.is_err());
    assert_eq!(get(&first, "/").await, "version one");
    fs::write(home.source.join("index.html"), "version two").unwrap();
    let second = sites.redeploy(id, &home.source).await.unwrap().run.unwrap();
    assert_eq!((second.id, second.address), (first.id, first.address));
    assert_ne!(second.deployment_id, first.deployment_id);
    cleaned(&app).await;
    assert!(!home.directory(first.deployment_id).exists());
    wait(&app, |s| {
        s.sites
            .sites
            .iter()
            .any(|v| v.config.deployment_id == second.deployment_id)
    })
    .await;
    fs::remove_dir_all(&home.source).unwrap();
    assert_eq!(get(&second, "/").await, "version two");
    sites.export_site(id, &home.source).await.unwrap();
    assert_eq!(
        fs::read(home.source.join("index.html")).unwrap(),
        b"version two"
    );
    fs::remove_dir_all(&home.source).unwrap();
    bounded(owner.shutdown()).await.unwrap();
    assert!(app.snapshot().sites.closing);
    let text = home.document(None).await.unwrap();
    assert!(!text.contains(home.temp.path().to_str().unwrap()));
    assert!(!text.contains(&second.id.to_string()));
    let (mut reopened, app) = home.open().await;
    let view = app.sites().snapshot().sites.pop().unwrap();
    assert_eq!(view.config.name, "book");
    assert_eq!(view.config.description.as_deref(), Some("second edition"));
    let after = view
        .run
        .unwrap_or_else(|| panic!("restart issues: {:?}", app.sites().snapshot().issues));
    assert_eq!(after.address, first.address);
    assert_ne!(after.id, first.id);
    assert_eq!(get(&after, "/chapter/4").await, "version two");
    assert!(app.sites().stop_site(second.id).await.is_err());
    app.sites().delete_site(id).await.unwrap();
    cleaned(&app).await;
    assert!(app.sites().snapshot().sites.is_empty());
    assert!(!home.directory(second.deployment_id).exists());
    reopened.shutdown().await.unwrap();
}

#[tokio::test]
async fn independent_sites_persist_concurrent_creates_and_protect_stopped_ports() {
    let home = Home::new();
    let (mut service, app) = home.open().await;
    let sites = app.sites();
    let (one, two) = tokio::join!(
        sites.create_site(CreateSite {
            port: Some(5211),
            ..home.input()
        }),
        sites.create_site(home.input())
    );
    let a = one.unwrap().site_id;
    let b = two.unwrap().site_id;
    assert_eq!(sites.snapshot().sites.len(), 2);
    assert!(
        sites
            .update_site(
                b,
                SitePatch {
                    port: Some(Some(5211)),
                    ..Default::default()
                }
            )
            .await
            .is_err()
    );
    let assigned = sites.start_site(b).await.unwrap().address.port();
    assert_ne!(assigned, 5211);
    assert!(sites.redeploy(a, &home.source).await.unwrap().run.is_none());
    sites.delete_site(a).await.unwrap();
    let c = sites
        .create_site(CreateSite {
            start_now: true,
            ..home.input()
        })
        .await
        .unwrap();
    assert_ne!(c.run.unwrap().address.port(), 5211);
    sites
        .update_site(
            c.site_id,
            SitePatch {
                name: Some("new".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    cleaned(&app).await;
    service.shutdown().await.unwrap();
    let (mut owner, app) = home.open().await;
    let snapshot = app.sites().snapshot();
    assert_eq!(snapshot.sites.len(), 2);
    assert!(snapshot.sites.iter().all(|s| s.run.is_none()));
    assert_eq!(
        snapshot
            .sites
            .iter()
            .find(|s| s.config.id == b)
            .unwrap()
            .config
            .port,
        Some(assigned)
    );
    assert!(snapshot.sites.iter().any(|s| s.config.name == "new"));
    owner.shutdown().await.unwrap();
}

#[tokio::test]
async fn failed_start_keeps_the_configuration_and_does_not_steal_a_port() {
    let home = Home::new();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let (mut owner, app) = home.open().await;
    let saved = app
        .sites()
        .create_site(CreateSite {
            port: Some(port),
            auto_start: true,
            start_now: true,
            ..home.input()
        })
        .await
        .unwrap();
    assert_eq!(saved.issue, Some(SiteIssueKind::PortInUse));
    assert!(saved.run.is_none());
    owner.shutdown().await.unwrap();
    let (mut owner, app) = home.open().await;
    let snapshot = app.sites().snapshot();
    assert!(
        snapshot
            .issues
            .iter()
            .any(|i| i.kind == SiteIssueKind::PortInUse)
    );
    assert_eq!(snapshot.sites[0].config.port, Some(port));
    assert!(snapshot.sites[0].run.is_none());
    drop(listener);
    assert_eq!(
        app.sites()
            .start_site(saved.site_id)
            .await
            .unwrap()
            .address
            .port(),
        port
    );
    owner.shutdown().await.unwrap();
}

#[tokio::test]
async fn disabled_locked_and_malformed_workspaces_do_not_break_core() {
    let (mut disabled, app) = super::start(&Clipboard::new()).await;
    assert_eq!(
        app.sites().snapshot().availability,
        SitesAvailability::Disabled
    );
    disabled.shutdown().await.unwrap();
    let home = Home::new();
    let mut locked =
        nooboard_sites::SitesService::start(nooboard_sites::SitesOptions::new(&home.root))
            .await
            .unwrap();
    let (mut service, app) = home.open().await;
    assert_eq!(
        app.sites().snapshot().availability,
        SitesAvailability::Unavailable
    );
    assert!(app.is_running());
    service.shutdown().await.unwrap();
    locked.shutdown().await.unwrap();
    let text = r#"{"version":99,"sites":[]}"#.to_string();
    home.document(Some(text.clone())).await;
    let (mut service, app) = home.open().await;
    assert!(app.is_running());
    assert_eq!(
        app.sites().snapshot().availability,
        SitesAvailability::Unavailable
    );
    assert!(matches!(
        app.sites().create_site(home.input()).await,
        Err(Error::SitesUnavailable)
    ));
    app.set_settings(settings()).await.unwrap();
    service.shutdown().await.unwrap();
    assert_eq!(home.document(None).await, Some(text));
}

async fn make_copy(handle: &nooboard_sites::Sites, site: SiteId, source: &Path) -> DeploymentId {
    handle
        .prepare_deployment(site, source)
        .await
        .unwrap()
        .wait()
        .await
        .unwrap()
        .id
}

#[tokio::test]
async fn recover_each_side_of_the_publish_commit_without_sweeping_other_copies() {
    for committed in [false, true] {
        let home = Home::new();
        let (mut owner, app) = home.open().await;
        let id = app.sites().create_site(home.input()).await.unwrap().site_id;
        let a = app.sites().snapshot().sites[0].config.deployment_id;
        owner.shutdown().await.unwrap();
        let mut engine =
            nooboard_sites::SitesService::start(nooboard_sites::SitesOptions::new(&home.root))
                .await
                .unwrap();
        let b = make_copy(&engine.handle(), id, &home.source).await;
        let other = make_copy(&engine.handle(), SiteId::new(), &home.source).await;
        engine.shutdown().await.unwrap();
        let (selected, unused) = if committed { (b, a) } else { (a, b) };
        let mut doc: serde_json::Value =
            serde_json::from_str(&home.document(None).await.unwrap()).unwrap();
        doc["sites"][0]["deployment_id"] = serde_json::json!(selected);
        doc["reclaim"] = serde_json::json!([
            {"site_id":id,"deployment_id":unused},
            {"site_id":id,"deployment_id":DeploymentId::new()}
        ]);
        home.document(Some(doc.to_string())).await;
        let (mut service, app) = home.open().await;
        cleaned(&app).await;
        let state = app.sites().snapshot();
        assert_eq!(state.sites[0].config.deployment_id, selected);
        assert!(
            state
                .issues
                .iter()
                .any(|i| i.kind == SiteIssueKind::Unregistered && i.deployment_id == Some(other))
        );
        assert!(!home.directory(unused).exists());
        assert!(home.directory(other).is_dir() && home.directory(selected).is_dir());
        service.shutdown().await.unwrap();
    }
}

#[tokio::test]
async fn shutdown_releases_an_unread_response_before_waiting_for_retired_copies() {
    let home = Home::new();
    // Larger than the socket buffers. Hold the client open after its first
    // response byte so the old deployment still has a live reader.
    let asset = home.source.join("large.bin");
    fs::File::create(&asset)
        .unwrap()
        .set_len(12 * 1024 * 1024)
        .unwrap();
    let (mut owner, app) = home.open().await;
    let api = app.sites();
    let run = api
        .create_site(CreateSite {
            start_now: true,
            ..home.input()
        })
        .await
        .unwrap()
        .run
        .unwrap();
    let socket = tokio::net::TcpSocket::new_v4().unwrap();
    socket.set_recv_buffer_size(16 * 1024).unwrap();
    let mut client = socket.connect(run.address).await.unwrap();
    client
        .write_all(format!("GET /large.bin HTTP/1.1\r\nHost: {}\r\n\r\n", run.address).as_bytes())
        .await
        .unwrap();
    let mut first = [0; 12];
    bounded(client.read_exact(&mut first)).await.unwrap();
    assert_eq!(&first, b"HTTP/1.1 200");
    fs::remove_file(asset).unwrap();
    let new = api
        .redeploy(run.site_id, &home.source)
        .await
        .unwrap()
        .run
        .unwrap();
    assert_ne!(run.deployment_id, new.deployment_id);
    assert_eq!(api.snapshot().reclaim[0].deployment_id, run.deployment_id);
    assert_eq!(get(&new, "/").await, "version one");
    bounded(owner.shutdown()).await.unwrap();
    assert!(app.snapshot().sites.sites.iter().all(|s| s.run.is_none()));
    assert!(tokio::net::TcpStream::connect(new.address).await.is_err());
    drop(client);
    let (mut owner, app) = home.open().await;
    cleaned(&app).await;
    assert!(home.directory(new.deployment_id).exists());
    assert!(!home.directory(run.deployment_id).exists());
    owner.shutdown().await.unwrap();
}

#[tokio::test]
async fn corrupt_selection_protects_previous_copy_but_not_other_sites_from_starting() {
    let home = Home::new();
    let (mut owner, app) = home.open().await;
    let first = app
        .sites()
        .create_site(CreateSite {
            auto_start: true,
            ..home.input()
        })
        .await
        .unwrap()
        .site_id;
    let second = app
        .sites()
        .create_site(CreateSite {
            auto_start: true,
            ..home.input()
        })
        .await
        .unwrap()
        .site_id;
    let bad = app.sites().snapshot().sites[0].config.deployment_id;
    owner.shutdown().await.unwrap();
    let mut engine =
        nooboard_sites::SitesService::start(nooboard_sites::SitesOptions::new(&home.root))
            .await
            .unwrap();
    let previous = make_copy(&engine.handle(), first, &home.source).await;
    let unrelated = make_copy(&engine.handle(), SiteId::new(), &home.source).await;
    engine.shutdown().await.unwrap();
    let mut doc: serde_json::Value =
        serde_json::from_str(&home.document(None).await.unwrap()).unwrap();
    doc["reclaim"] = serde_json::json!([{"site_id":first,"deployment_id":previous},{"site_id":second,"deployment_id":unrelated}]);
    home.document(Some(doc.to_string())).await;
    fs::remove_file(home.directory(bad).join("public/index.html")).unwrap();
    let (mut owner, app) = home.open().await;
    let view = app.sites().snapshot();
    assert!(view.sites[0].run.is_none());
    assert_eq!(
        get(view.sites[1].run.as_ref().unwrap(), "/").await,
        "version one"
    );
    assert!(
        view.issues
            .iter()
            .any(|i| i.kind == SiteIssueKind::InvalidDeployment && i.site_id == Some(first))
    );
    assert!(
        view.issues
            .iter()
            .any(|i| i.kind == SiteIssueKind::CleanupFailed && i.deployment_id == Some(unrelated))
    );
    assert!(home.directory(previous).exists());
    assert!(home.directory(unrelated).exists());
    owner.shutdown().await.unwrap();
}

#[tokio::test]
async fn oversized_configuration_is_rejected_before_an_import_starts() {
    let home = Home::new();
    let (mut owner, app) = home.open().await;
    let result = app
        .sites()
        .create_site(CreateSite {
            description: Some("x".repeat(nooboard_storage::MAX_TEXT_BYTES)),
            ..home.input()
        })
        .await;
    assert!(matches!(result, Err(Error::Configuration)));
    assert!(app.sites().snapshot().reclaim.is_empty());
    assert!(
        home.root
            .join("deployments")
            .read_dir()
            .unwrap()
            .next()
            .is_none()
    );
    owner.shutdown().await.unwrap();
}

#[tokio::test]
async fn unregistered_and_mismatched_copies_are_neither_exported_nor_swept() {
    let home = Home::new();
    let mut engine =
        nooboard_sites::SitesService::start(nooboard_sites::SitesOptions::new(&home.root))
            .await
            .unwrap();
    let other = make_copy(&engine.handle(), SiteId::new(), &home.source).await;
    engine.shutdown().await.unwrap();
    let (mut owner, app) = home.open().await;
    assert!(
        app.sites()
            .snapshot()
            .issues
            .iter()
            .any(|i| i.kind == SiteIssueKind::Unregistered && i.deployment_id == Some(other))
    );
    let id = app.sites().create_site(home.input()).await.unwrap().site_id;
    owner.shutdown().await.unwrap();

    let mut doc: serde_json::Value =
        serde_json::from_str(&home.document(None).await.unwrap()).unwrap();
    doc["sites"][0]["deployment_id"] = serde_json::json!(other);
    home.document(Some(doc.to_string())).await;
    let (mut owner, app) = home.open().await;
    let target = home.temp.path().join("unexpected");
    assert!(app.sites().export_site(id, &target).await.is_err());
    assert!(!target.exists());
    app.sites().delete_site(id).await.unwrap();
    assert!(home.directory(other).exists());
    assert!(
        app.sites()
            .snapshot()
            .issues
            .iter()
            .any(|i| i.kind == SiteIssueKind::CleanupFailed)
    );
    owner.shutdown().await.unwrap();
}
