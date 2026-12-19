use super::*;
use crate::{
    DeploymentProgress, OperationId, SiteId,
    backend::{Current, files::Repository},
};
use std::fs;
use tokio_util::sync::CancellationToken;

#[tokio::test]
async fn subsecond_changes_require_an_entity_tag_to_reuse_a_cached_response() {
    use std::time::{Duration, UNIX_EPOCH};

    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("source");
    fs::create_dir(&source).unwrap();
    let repo = Repository::open(&temp.path().join("managed")).unwrap();
    let site = SiteId::new();
    let import = |contents: &str, millis: u64| {
        let names = ["index.html", "main.js"];
        for name in names {
            fs::write(source.join(name), contents).unwrap();
        }
        let deployment = repo
            .prepare(
                &source,
                DeploymentProgress::new(OperationId::new(), site, crate::DeploymentId::new()),
                &CancellationToken::new(),
                |_| {},
            )
            .unwrap();
        let time = UNIX_EPOCH + Duration::from_millis(1_700_000_000_000 + millis);
        for name in names {
            fs::File::options()
                .write(true)
                .open(deployment.lease().content().root.join(name))
                .unwrap()
                .set_modified(time)
                .unwrap();
        }
        deployment
    };
    let first = import("A", 100);
    let second = import("B", 900);
    let address = "127.0.0.1:5678".parse::<SocketAddr>().unwrap();
    for path in ["/", "/library", "/main.js"] {
        let get = || {
            Request::get(path)
                .header("Host", address.to_string())
                .header("Accept", "text/html")
        };
        let mode = RoutingMode::SinglePageApplication;
        let old = serve(get().body(()).unwrap(), address, mode, first.lease()).await;
        let date = &old.headers()[header::LAST_MODIFIED];
        let dated = get()
            .header(header::IF_MODIFIED_SINCE, date)
            .body(())
            .unwrap();
        let new = serve(dated, address, mode, second.lease()).await;
        assert_eq!(new.status(), StatusCode::OK, "{path}");
        assert_eq!(&new.headers()[header::LAST_MODIFIED], date);
        assert_ne!(old.headers()[header::ETAG], new.headers()[header::ETAG]);
        let tagged = get()
            .header(header::IF_NONE_MATCH, &new.headers()[header::ETAG])
            .body(())
            .unwrap();
        assert_eq!(new.into_body().collect().await.unwrap().to_bytes(), "B");
        assert_eq!(
            serve(tagged, address, mode, second.lease()).await.status(),
            StatusCode::NOT_MODIFIED
        );
    }
}

// Exercise the body directly so no socket buffer can accidentally complete
// the download before the deployment switch.
#[tokio::test]
async fn in_flight_body_pins_the_old_copy_until_completion_or_disconnect() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("source");
    fs::create_dir(&source).unwrap();
    let repo = Repository::open(&temp.path().join("managed")).unwrap();
    let site = SiteId::new();
    let import = |bytes: &[u8]| {
        fs::write(source.join("index.html"), bytes).unwrap();
        repo.prepare(
            &source,
            DeploymentProgress::new(OperationId::new(), site, crate::DeploymentId::new()),
            &CancellationToken::new(),
            |_| {},
        )
        .unwrap()
    };
    let bytes = vec![b'A'; 256 * 1024];
    let first = import(&bytes);
    let second = import(b"second");
    let address = "127.0.0.1:5678".parse::<SocketAddr>().unwrap();
    let current = Current::new(&first);
    let fetch = || {
        serve(
            Request::get("/")
                .header("Host", address.to_string())
                .body(())
                .unwrap(),
            address,
            RoutingMode::Static,
            current.load(),
        )
    };

    let mut old = fetch().await.into_body();
    let mut partial = old
        .frame()
        .await
        .unwrap()
        .unwrap()
        .into_data()
        .unwrap()
        .to_vec();
    assert!(partial.len() < bytes.len());
    let cancelled = fetch().await.into_body();
    current.replace(&second);
    let drain = first.drain();
    tokio::pin!(drain);
    tokio::select! {
        biased;
        _ = &mut drain => panic!("the old version still has readers"),
        response = fetch() => assert_eq!(response.into_body().collect().await.unwrap().to_bytes(), "second"),
    }
    drop(cancelled);
    tokio::select! {
        biased;
        _ = &mut drain => panic!("the download has not completed"),
        rest = old.collect() => partial.extend_from_slice(&rest.unwrap().to_bytes()),
    }
    assert_eq!(partial, bytes);
    tokio::time::timeout(std::time::Duration::from_secs(1), drain)
        .await
        .unwrap();
}
