mod support;
use hyper::{Request, header};
use nooboard_sites::*;
use support::*;

#[tokio::test]
async fn routing_distinguishes_navigations_files_and_directories() {
    let mut site = Site::new().await;
    site.write("index.html", "app");
    site.write("book/index.html", "nested");
    site.write("assets/章 节.mjs", "let chapter = 1");
    site.write("assets/code.wasm", "wasm");
    for mode in [RoutingMode::Static, RoutingMode::SinglePageApplication] {
        let run = site.serve(mode).await;
        let mut browser = Browser::connect(&run).await;
        let redirect = browser.get("/book?q=test").await;
        assert_eq!(redirect.status(), 308);
        assert_eq!(redirect.headers()["location"], "/book/?q=test");
        assert_eq!(browser.get("/book/").await.body(), "nested");
        let navigate = |path: &str| Request::get(path).header("Accept", "text/html, */*");
        let page = browser.send(navigate("/library")).await;
        if mode == RoutingMode::Static {
            assert_eq!(page.status(), 404);
        } else {
            assert_eq!(page.body(), "app");
        }
        for path in [
            "/assets/",
            "/assets/missing",
            "/assets/lost.js",
            "/oops.css",
        ] {
            assert_eq!(browser.send(navigate(path)).await.status(), 404, "{path}");
        }
        let fetch = browser
            .send(navigate("/library").header("sec-fetch-mode", "cors"))
            .await;
        assert_eq!(fetch.status(), 404);
        let js = browser.get("/assets/%E7%AB%A0%20%E8%8A%82.mjs").await;
        assert!(
            js.headers()["content-type"]
                .to_str()
                .unwrap()
                .ends_with("javascript")
        );
        assert_eq!(js.body(), "let chapter = 1");
        let wasm = browser.get("/assets/code.wasm").await;
        assert_eq!(wasm.headers()["content-type"], "application/wasm");
        assert_eq!(browser.get("/site-id").await.status(), 404);
        let post = browser.send(Request::post("/")).await;
        assert_eq!(post.status(), 405);
        assert_eq!(post.headers()["allow"], "GET, HEAD");
        site.sites.stop_site(run.id).await.unwrap();
    }
    site.service.shutdown().await.unwrap();
}

#[tokio::test]
async fn host_checks_and_decoded_paths_do_not_expose_files() {
    let mut site = Site::new().await;
    site.write("index.html", "home");
    let run = site.serve(RoutingMode::SinglePageApplication).await;
    let mut browser = Browser::connect(&run).await;
    for path in [
        "/../site-id",
        "/%2e%2e/site-id",
        "/..%2fsite-id",
        "/folder%2f..%2findex.html",
        "/%5cprivate",
        "/%00",
        "/%ff",
        "//test",
    ] {
        let response = browser
            .send(Request::get(path).header("Accept", "text/html"))
            .await;
        assert_eq!(response.status(), 400, "{path}");
    }
    for host in ["example.org", "localhost:0", "127.0.0.1.evil.test"] {
        assert_eq!(
            browser
                .send(Request::get("/").header("Host", host))
                .await
                .status(),
            400
        );
    }
    site.service.shutdown().await.unwrap();
}

#[tokio::test]
async fn head_conditional_cache_and_single_byte_ranges() {
    let mut site = Site::new().await;
    site.write("index.html", "0123456789");
    let run = site.serve(RoutingMode::Static).await;
    let mut browser = Browser::connect(&run).await;
    let head = browser.send(Request::head("/")).await;
    let headers = head.headers();
    assert_eq!(headers[header::CONTENT_LENGTH], "10");
    assert_eq!(headers[header::CACHE_CONTROL], "no-cache");
    assert!(head.body().is_empty());
    let cached = browser
        .send(Request::get("/").header(header::IF_NONE_MATCH, &headers[header::ETAG]))
        .await;
    assert_eq!(cached.status(), 304);
    assert_eq!(cached.headers()["etag"], headers["etag"]);
    assert!(cached.body().is_empty());
    let dated = browser
        .send(Request::get("/").header(header::IF_MODIFIED_SINCE, &headers[header::LAST_MODIFIED]))
        .await;
    assert_eq!(dated.status(), 200);
    assert_eq!(dated.body(), "0123456789");
    let range = |range| Request::get("/").header("Range", range);
    let part = browser.send(range("bytes=2-5")).await;
    assert_eq!(part.status(), 206);
    assert_eq!(part.headers()["content-range"], "bytes 2-5/10");
    assert_eq!(part.body(), "2345");
    assert_eq!(browser.send(range("bytes=-2")).await.body(), "89");
    assert_eq!(browser.send(range("bytes=50-")).await.status(), 416);
    assert_eq!(
        browser
            .send(range("bytes=1-2").header("If-Range", "\"stale\""))
            .await
            .status(),
        200
    );
    site.service.shutdown().await.unwrap();
}
