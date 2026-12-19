use crate::RoutingMode;
use hyper::{Method, Request, StatusCode, header};
use percent_encoding::percent_decode_str;
use std::{collections::BTreeSet, net::SocketAddr};

pub(super) enum Route {
    File(String),
    DirectoryRedirect,
}

pub(super) fn resolve<B>(
    request: &Request<B>,
    address: SocketAddr,
    mode: RoutingMode,
    files: &BTreeSet<String>,
) -> Result<Route, StatusCode> {
    validate_request(request, address)?;
    let path = request
        .uri()
        .path()
        .strip_prefix('/')
        .ok_or(StatusCode::BAD_REQUEST)?;
    let decoded = percent_decode_str(path)
        .decode_utf8()
        .map_err(|_| StatusCode::BAD_REQUEST)?;
    if decoded.starts_with('/')
        || decoded.contains(['\\', ':'])
        || decoded.chars().any(char::is_control)
        || decoded.split('/').any(|part| matches!(part, ".." | "."))
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    if files.contains(decoded.as_ref()) {
        return Ok(Route::File(decoded.into_owned()));
    }
    let directory = decoded.trim_end_matches('/');
    let index = if directory.is_empty() {
        "index.html".into()
    } else {
        format!("{directory}/index.html")
    };
    if files.contains(&index) {
        return if !directory.is_empty() && !path.ends_with('/') {
            Ok(Route::DirectoryRedirect)
        } else {
            Ok(Route::File(index))
        };
    }

    // Missing assets must stay 404, including stale JS chunks from old pages.
    if mode == RoutingMode::SinglePageApplication
        && !directory
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .contains('.')
        && !matches!(directory.split('/').next(), Some("assets" | "static"))
        && is_navigation(request)
    {
        return Ok(Route::File("index.html".into()));
    }
    Err(StatusCode::NOT_FOUND)
}

fn validate_request<B>(request: &Request<B>, address: SocketAddr) -> Result<(), StatusCode> {
    let mut hosts = request.headers().get_all(header::HOST).iter();
    let Some(host) = hosts.next().and_then(|h| h.to_str().ok()) else {
        return Err(StatusCode::BAD_REQUEST);
    };
    let local = host == address.to_string()
        || host.eq_ignore_ascii_case(&format!("localhost:{}", address.port()))
        || (address.port() == 80 && matches!(host, "localhost" | "127.0.0.1"));
    if !local || hosts.next().is_some() || request.uri().authority().is_some() {
        return Err(StatusCode::BAD_REQUEST);
    }
    if !matches!(*request.method(), Method::GET | Method::HEAD) {
        return Err(StatusCode::METHOD_NOT_ALLOWED);
    }
    Ok(())
}

fn is_navigation<B>(request: &Request<B>) -> bool {
    if let Some(mode) = request.headers().get("sec-fetch-mode") {
        return mode == "navigate";
    }
    request
        .headers()
        .get_all(header::ACCEPT)
        .iter()
        .filter_map(|h| h.to_str().ok())
        .flat_map(|v| v.split(','))
        .any(|v| {
            v.split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .eq_ignore_ascii_case("text/html")
        })
}
