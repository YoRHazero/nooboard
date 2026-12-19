//! Shared fixtures for tests that use only the public API.
#![allow(dead_code)]
use http_body_util::{BodyExt, Empty};
use hyper::{Request, Response, body::Bytes, client::conn::http1, http::request::Builder};
use hyper_util::rt::TokioIo;
use nooboard_sites::*;
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use tempfile::TempDir;

pub struct Site {
    pub service: SitesService,
    pub sites: Sites,
    pub id: SiteId,
    pub source: PathBuf,
    pub options: SitesOptions,
    pub work: TempDir,
}
impl Site {
    pub async fn new() -> Self {
        let work = tempfile::tempdir().unwrap();
        let options = SitesOptions::new(work.path().join("sites"));
        let service = SitesService::start(options.clone()).await.unwrap();
        let sites = service.handle();
        let source = work.path().join("source");
        fs::create_dir(&source).unwrap();
        Self {
            service,
            sites,
            id: SiteId::new(),
            source,
            options,
            work,
        }
    }
    pub fn write(&self, name: &str, data: impl AsRef<[u8]>) {
        let path = self.source.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data).unwrap();
    }
    pub async fn prepare(&self) -> Result<DeploymentInfo> {
        self.sites
            .prepare_deployment(self.id, &self.source)
            .await?
            .wait()
            .await
    }
    pub async fn serve(&self, mode: RoutingMode) -> SiteRun {
        let info = self.prepare().await.unwrap();
        self.sites.start_site(start(&info, mode)).await.unwrap()
    }
    pub fn staging_empty(&self) -> bool {
        empty(self.options.root.join("staging"))
    }
}
pub fn start(info: &DeploymentInfo, routing: RoutingMode) -> StartSite {
    StartSite {
        site_id: info.site_id,
        deployment_id: info.id,
        port: 0,
        routing,
    }
}
pub fn empty(root: impl AsRef<Path>) -> bool {
    fs::read_dir(root).unwrap().next().is_none()
}

/// A single, non-reconnecting HTTP/1 connection. No proxy, TLS or redirect handling.
pub struct Browser {
    sender: http1::SendRequest<Empty<Bytes>>,
    host: String,
}

impl Browser {
    pub async fn connect(run: &SiteRun) -> Self {
        let stream = tokio::net::TcpStream::connect(run.address).await.unwrap();
        let (sender, connection) = http1::handshake(TokioIo::new(stream)).await.unwrap();
        tokio::spawn(connection);
        Self {
            sender,
            host: run.address.to_string(),
        }
    }

    pub async fn get(&mut self, path: &str) -> Response<Bytes> {
        self.send(Request::get(path)).await
    }

    pub async fn send(&mut self, builder: Builder) -> Response<Bytes> {
        let mut request = builder.body(Empty::new()).unwrap();
        request
            .headers_mut()
            .entry("host")
            .or_insert_with(|| self.host.parse().unwrap());
        tokio::time::timeout(Duration::from_secs(10), async {
            self.sender.ready().await.unwrap();
            let response = self.sender.send_request(request).await.unwrap();
            let (parts, body) = response.into_parts();
            Response::from_parts(parts, body.collect().await.unwrap().to_bytes())
        })
        .await
        .expect("local HTTP response")
    }
}
