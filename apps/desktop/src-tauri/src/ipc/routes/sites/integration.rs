//! Exercise the real IPC adapters with a scripted native chooser and isolated Core.
use super::*;
use crate::{error::Future, features::file_selection::ports::FilePicker};
use nooboard_core::{Settings, diagnostics::Session};
use std::{fs, path::PathBuf, sync::Arc, time::Duration};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

struct Folder(PathBuf);
impl FilePicker for Folder {
    fn files(&self) -> Future<'_, Option<Vec<PathBuf>>> {
        unreachable!()
    }
    fn directory(&self) -> Future<'_, Option<PathBuf>> {
        Box::pin(async { Ok(Some(self.0.clone())) })
    }
}

async fn get(address: &str) -> String {
    let host = address
        .strip_prefix("http://")
        .unwrap()
        .trim_end_matches('/');
    let mut socket = tokio::net::TcpStream::connect(host).await.unwrap();
    socket.write_all(format!("GET /chapter HTTP/1.1\r\nHost: {host}\r\nAccept: text/html\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
    let mut response = String::new();
    socket.read_to_string(&mut response).await.unwrap();
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    response.split_once("\r\n\r\n").unwrap().1.to_owned()
}

#[tokio::test]
async fn picked_build_is_copied_replaced_and_exported_through_ipc() {
    tokio::time::timeout(Duration::from_secs(20), async {
        let tmp = tempfile::tempdir().unwrap();
        let build = tmp.path().join("dist");
        let export = tmp.path().join("out");
        fs::create_dir(&build).unwrap();
        fs::create_dir(&export).unwrap();
        let picker = FileSelection::new(Arc::new(Folder(build.clone())));
        let output = FileSelection::new(Arc::new(Folder(export.clone())));
        let mut session = Session::with_workspace(
            Settings {
                listen_address: "127.0.0.1:0".into(),
                pairing_listen_address: "127.0.0.1:0".into(),
                discoverable: false,
                ..Default::default()
            },
            Some(tmp.path().join("sites")),
        )
        .await
        .unwrap();
        let workspace = session.app.sites();
        let request = |action| run(&picker, workspace.clone(), action);
        assert!(request(SiteAction::Pick).await.is_err());
        let first = "<title>Bayes</title><script src='/missing.js'></script>";
        fs::write(build.join("index.html"), first).unwrap();
        let SiteResult::Selected(source) = request(SiteAction::Pick).await.unwrap() else {
            panic!()
        };
        assert_eq!(source.title.as_deref(), Some("Bayes"));
        assert_eq!(source.folder, "dist");
        assert_eq!(source.missing.len(), 1);
        let action = serde_json::json!({"type":"sites","data":{"type":"create","data":{
            "settings":{"name":"Bayes","description":"","spa":true,"autoStart":false},
            "token":source.token,"startNow":true
        }}});
        let Request::Sites(create) = serde_json::from_value(action).unwrap() else {
            panic!()
        };
        let SiteResult::Changed { site, issue: None } = request(create).await.unwrap() else {
            panic!()
        };
        let view: SitesView = workspace.snapshot().into();
        let live = view.sites[0].run.as_ref().unwrap();
        assert!(live.address.starts_with("http://127.0.0.1:"));
        assert_eq!(view.sites[0].id, site);
        assert_eq!(view.issues.len(), 1);
        fs::remove_dir_all(&build).unwrap();
        assert_eq!(get(&live.address).await, first);
        fs::create_dir(&build).unwrap();
        fs::write(build.join("index.html"), "revised").unwrap();
        let SiteResult::Selected(new) = request(SiteAction::Pick).await.unwrap() else {
            panic!()
        };
        request(SiteAction::Redeploy {
            site: site.clone(),
            token: new.token,
        })
        .await
        .unwrap();
        assert!(workspace.snapshot().issues.is_empty());
        assert_eq!(get(&live.address).await, "revised");
        let export_site = || {
            run(
                &output,
                workspace.clone(),
                SiteAction::Export {
                    site: site.clone(),
                    folder: "copy".into(),
                },
            )
        };
        export_site().await.unwrap();
        assert!(export_site().await.is_err());
        let exported = export.join("copy/index.html");
        assert_eq!(fs::read_to_string(&exported).unwrap(), "revised");
        request(SiteAction::Stop {
            run: live.id.clone(),
        })
        .await
        .unwrap();
        request(SiteAction::Delete { site }).await.unwrap();
        assert!(workspace.snapshot().sites.is_empty());
        assert!(exported.exists() && build.join("index.html").exists());
        session.shutdown().await.unwrap();
    })
    .await
    .unwrap();
}
