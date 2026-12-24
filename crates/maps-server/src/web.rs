//! Serving the built web application from a directory.

use crate::App;
use crate::error::ApiError;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn mime(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "webmanifest" => "application/manifest+json",
        "wasm" => "application/wasm",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// Decodes the URL path into plain names; anything unusual is refused, so
/// the result stays below the root.
fn relative(path: &str) -> Option<PathBuf> {
    let mut raw = Vec::with_capacity(path.len());
    let mut bytes = path.bytes();
    while let Some(b) = bytes.next() {
        raw.push(match b {
            b'%' => {
                let mut digit = || char::from(bytes.next()?).to_digit(16);
                (digit()? * 16 + digit()?) as u8
            }
            b => b,
        });
    }
    let path = String::from_utf8(raw).ok()?;
    let mut out = PathBuf::new();
    for part in path.split('/').filter(|p| !p.is_empty()) {
        if part.starts_with('.') || part.contains(['\\', ':', '\0']) {
            return None;
        }
        out.push(part);
    }
    Some(out)
}

/// Whether the client accepts a content coding (`q=0` refuses it).
pub fn accepts(headers: &HeaderMap, coding: &str) -> bool {
    headers
        .get_all(header::ACCEPT_ENCODING)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .any(|item| {
            let mut p = item.split(';').map(str::trim);
            p.next().is_some_and(|c| c.eq_ignore_ascii_case(coding))
                && !p.any(|q| {
                    q.strip_prefix("q=")
                        .is_some_and(|q| q.parse::<f32>().is_ok_and(|q| q == 0.0))
                })
        })
}

struct Found {
    file: PathBuf,
    encoding: Option<&'static str>,
}

fn find(root: &Path, rel: &Path, headers: &HeaderMap) -> Option<Found> {
    let full = root.join(rel);
    if !full.is_file() {
        return None;
    }
    // A symbolic link must not lead out of the directory.
    if !full.canonicalize().ok()?.starts_with(root) {
        return None;
    }
    for (coding, ext) in [("br", "br"), ("gzip", "gz")] {
        if accepts(headers, coding) {
            let mut name = full.clone().into_os_string();
            name.push(".");
            name.push(ext);
            let packed = PathBuf::from(name);
            if packed
                .canonicalize()
                .is_ok_and(|p| p.is_file() && p.starts_with(root))
            {
                return Some(Found {
                    file: packed,
                    encoding: Some(coding),
                });
            }
        }
    }
    Some(Found {
        file: full,
        encoding: None,
    })
}

struct Loaded {
    bytes: Vec<u8>,
    rel: PathBuf,
    encoding: Option<&'static str>,
}

fn load(root: &Path, path: &str, headers: &HeaderMap) -> Option<Loaded> {
    let root = root.canonicalize().ok()?;
    let rel = relative(path)?;
    let index = PathBuf::from("index.html");
    let candidates = if rel.as_os_str().is_empty() {
        vec![index]
    } else if rel.extension().is_some() {
        vec![rel] // a missing file is an error, not a page
    } else {
        vec![rel.join("index.html"), index]
    };
    candidates.into_iter().find_map(|rel| {
        let f = find(&root, &rel, headers)?;
        Some(Loaded {
            bytes: std::fs::read(f.file).ok()?,
            rel,
            encoding: f.encoding,
        })
    })
}

/// Everything that is not an API route.
pub async fn fallback(State(app): State<Arc<App>>, req: Request) -> Response {
    let path = req.uri().path().to_owned();
    let is_api = path == "/api" || path.starts_with("/api/");
    let Some(root) = app.config.web_dir.clone().filter(|_| !is_api) else {
        return ApiError::not_found().into_response();
    };
    if !matches!(*req.method(), Method::GET | Method::HEAD) {
        return method_not_allowed().await;
    }
    let headers = req.headers().clone();
    let loaded = tokio::task::spawn_blocking(move || {
        let l = load(&root, &path, &headers)?;
        let etag = format!("\"{}\"", &blake3::hash(&l.bytes).to_hex()[..32]);
        Some((l, etag, headers))
    })
    .await;
    let Ok(Some((l, etag, headers))) = loaded else {
        return ApiError::not_found().into_response();
    };
    // The bundler puts a content hash into the names under `assets`.
    let cache = if l.rel.starts_with("assets") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let mut r = if none_match(&headers, &etag) {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        let mut r = Body::from(l.bytes).into_response();
        r.headers_mut()
            .insert(header::CONTENT_TYPE, HeaderValue::from_static(mime(&l.rel)));
        if let Some(e) = l.encoding {
            r.headers_mut()
                .insert(header::CONTENT_ENCODING, HeaderValue::from_static(e));
        }
        r
    };
    let h = r.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    h.append(header::VARY, HeaderValue::from_static("Accept-Encoding"));
    if let Ok(v) = HeaderValue::from_str(&etag) {
        h.insert(header::ETAG, v);
    }
    r
}

pub async fn method_not_allowed() -> Response {
    ApiError::new(
        StatusCode::METHOD_NOT_ALLOWED,
        "method_not_allowed",
        "this method is not supported here",
    )
    .into_response()
}

/// `If-None-Match` against a strong tag (weak comparison, RFC 9110).
pub fn none_match(headers: &HeaderMap, etag: &str) -> bool {
    headers
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(str::trim)
        .any(|t| t == "*" || t.strip_prefix("W/").unwrap_or(t) == etag)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_stay_inside() {
        assert_eq!(relative("/a/b.js"), Some("a/b.js".into()));
        assert_eq!(relative("/%D0%B0.js"), Some("а.js".into()));
        for bad in [
            "/../x",
            "/a/../../x",
            "/%2e%2e/x",
            "/%2e%2e%2fx",
            "/..%5cx",
            "/.env",
            "/a\\b",
            "/C:/x",
            "/%00",
            "/%zz",
            "/%f",
            "/%ff",
        ] {
            assert_eq!(relative(bad), None, "{bad}");
        }
    }

    #[test]
    fn negotiation() {
        let h = |v: &str| {
            let mut m = HeaderMap::new();
            m.insert(header::ACCEPT_ENCODING, v.parse().unwrap());
            m
        };
        assert!(accepts(&h("gzip, deflate, br"), "br"));
        assert!(!accepts(&h("gzip, br;q=0"), "br"));
        assert!(!accepts(&h("brotli"), "br"));
        assert!(!accepts(&HeaderMap::new(), "gzip"));
    }
}
