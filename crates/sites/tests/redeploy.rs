mod support;
use hyper::Request;
use nooboard_sites::*;
use std::fs;
use support::*;

#[tokio::test]
async fn failed_replacement_keeps_the_running_copy_and_rejects_wrong_site() {
    let mut site = Site::new().await;
    site.write("index.html", "first");
    let run = site.serve(RoutingMode::Static).await;
    let other = site
        .sites
        .prepare_deployment(SiteId::new(), &site.source)
        .await
        .unwrap()
        .wait()
        .await
        .unwrap();
    assert!(matches!(
        site.sites.activate_deployment(run.id, other.id).await,
        Err(SitesError::WrongSite)
    ));
    fs::remove_file(site.source.join("index.html")).unwrap();
    assert!(matches!(
        site.prepare().await,
        Err(SitesError::MissingEntry)
    ));
    assert_eq!(site.sites.snapshot().runs, std::slice::from_ref(&run));
    assert_eq!(Browser::connect(&run).await.get("/").await.body(), "first");
    site.service.shutdown().await.unwrap();
}

#[tokio::test]
async fn new_requests_never_fall_back_even_on_a_reused_connection() {
    let mut site = Site::new().await;
    site.write("index.html", "V1");
    site.write("assets/old.js", "old");
    let run = site.serve(RoutingMode::SinglePageApplication).await;
    let mut browser = Browser::connect(&run).await;
    let old = browser.get("/").await;
    assert_eq!(old.body(), "V1");
    site.write("index.html", "V2");
    fs::remove_file(site.source.join("assets/old.js")).unwrap();
    let next = site.prepare().await.unwrap();
    assert_eq!(browser.get("/assets/old.js").await.body(), "old");
    let active = site
        .sites
        .activate_deployment(run.id, next.id)
        .await
        .unwrap();
    assert_eq!(active.address, run.address);
    assert_eq!(active.id, run.id);
    assert_eq!(active.deployment_id, next.id);
    let page = browser
        .send(
            Request::get("/")
                .header("If-None-Match", &old.headers()["etag"])
                .header("If-Modified-Since", &old.headers()["last-modified"]),
        )
        .await;
    assert_ne!(page.headers()["etag"], old.headers()["etag"]);
    assert_eq!(page.body(), "V2");
    let stale = browser
        .send(Request::get("/assets/old.js").header("Accept", "text/html"))
        .await;
    assert_eq!(stale.status(), 404);
    site.sites
        .remove_deployment(run.deployment_id)
        .await
        .unwrap();
    assert_eq!(site.sites.list_deployments().await.unwrap(), [next.id]);
    site.service.shutdown().await.unwrap();
}
