use super::routing::{self, Route};
use crate::{RoutingMode, backend::Lease};
use http_body_util::{BodyExt, Empty, combinators::UnsyncBoxBody};
use hyper::{
    HeaderMap, Request, Response, StatusCode, Uri,
    body::Bytes,
    header::{self, HeaderValue},
};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    io,
    net::SocketAddr,
    sync::Arc,
};
use tower_http::services::ServeFile;

type Body = UnsyncBoxBody<Bytes, io::Error>;

fn empty(status: StatusCode) -> Response<Body> {
    let mut response = Response::new(Empty::new().map_err(|never| match never {}).boxed_unsync());
    *response.status_mut() = status;
    if status == StatusCode::METHOD_NOT_ALLOWED {
        response
            .headers_mut()
            .insert(header::ALLOW, HeaderValue::from_static("GET, HEAD"));
    }
    response
}

fn redirect(uri: &Uri) -> Response<Body> {
    let mut location = format!("{}/", uri.path());
    if let Some(query) = uri.query() {
        location.push('?');
        location.push_str(query);
    }
    let Ok(location) = HeaderValue::from_str(&location) else {
        return empty(StatusCode::BAD_REQUEST);
    };
    let mut response = empty(StatusCode::PERMANENT_REDIRECT);
    response.headers_mut().insert(header::LOCATION, location);
    response
}

pub(super) async fn serve<B: Send + 'static>(
    mut request: Request<B>,
    address: SocketAddr,
    mode: RoutingMode,
    lease: Arc<Lease>,
) -> Response<Body> {
    let name = match routing::resolve(&request, address, mode, &lease.content().files) {
        Ok(Route::File(name)) => name,
        Ok(Route::DirectoryRedirect) => return redirect(request.uri()),
        Err(status) => return empty(status),
    };
    let path = lease.content().root.join(&name);
    if !tokio::fs::canonicalize(&path)
        .await
        .is_ok_and(|p| p.starts_with(&lease.content().root))
    {
        return empty(StatusCode::NOT_FOUND);
    }

    // A different deployment invalidates even a same-sized file written in the same second.
    let mut hasher = DefaultHasher::new();
    name.hash(&mut hasher);
    let tag = format!("\"{}-{:x}\"", lease.content().info.id, hasher.finish());
    let mut response = if is_not_modified(request.headers_mut(), &tag) {
        empty(StatusCode::NOT_MODIFIED)
    } else {
        match ServeFile::new(path).try_call(request).await {
            Ok(response) => response.map(|body| {
                // Capture the lease in the streaming body, not just the handler future.
                body.map_frame(move |frame| {
                    let _keep_alive = &lease;
                    frame
                })
                .boxed_unsync()
            }),
            Err(_) => return empty(StatusCode::INTERNAL_SERVER_ERROR),
        }
    };
    if response.status().is_success() || response.status() == StatusCode::NOT_MODIFIED {
        let headers = response.headers_mut();
        headers.insert(
            header::ETAG,
            HeaderValue::from_str(&tag).expect("ASCII deployment tag"),
        );
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        headers.insert(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        );
        if mode == RoutingMode::SinglePageApplication {
            headers.insert(
                header::VARY,
                HeaderValue::from_static("Accept, Sec-Fetch-Mode"),
            );
        }
    }
    response
}

// HTTP dates can be identical for different deployments. Keep Last-Modified
// as metadata, but never let ServeFile return 304 from a date alone.
fn is_not_modified(headers: &mut HeaderMap, tag: &str) -> bool {
    headers.remove(header::IF_MODIFIED_SINCE);
    if headers
        .get(header::IF_RANGE)
        .is_some_and(|validator| validator != tag)
    {
        headers.remove(header::RANGE);
    }

    headers
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|h| h.to_str().ok())
        .flat_map(|s| s.split(','))
        .map(str::trim)
        .any(|s| s == "*" || s.strip_prefix("W/").unwrap_or(s) == tag)
}

#[cfg(test)]
mod tests;
