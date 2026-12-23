//! A plain read-only server of a published repository. It gives out the
//! catalogue, its signature and the packages named there, and nothing else.

use crate::access::{Gate, guard};
use crate::repo::{CATALOG, Catalog, PACKAGES, SIGNATURE};
use axum::Router;
use axum::body::Body;
use axum::extract::{Path as Param, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use hyper::body::{Bytes, Frame, SizeHint};
use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, ready};
use tokio::fs::File;
use tokio::io::{AsyncRead, AsyncSeekExt, ReadBuf};

/// Part of a file as the body of an answer.
struct Part {
    file: File,
    left: u64,
    buf: Vec<u8>,
}

impl hyper::body::Body for Part {
    type Data = Bytes;
    type Error = std::io::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
        let this = self.get_mut();
        if this.left == 0 {
            return Poll::Ready(None);
        }
        let n = this.left.min(this.buf.len() as u64) as usize;
        let mut buf = ReadBuf::new(&mut this.buf[..n]);
        if let Err(e) = ready!(Pin::new(&mut this.file).poll_read(cx, &mut buf)) {
            return Poll::Ready(Some(Err(e)));
        }
        let got = buf.filled();
        if got.is_empty() {
            let e = std::io::ErrorKind::UnexpectedEof.into();
            return Poll::Ready(Some(Err(e)));
        }
        this.left -= got.len() as u64;
        Poll::Ready(Some(Ok(Frame::data(Bytes::copy_from_slice(got)))))
    }

    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact(self.left)
    }
}

/// `bytes=a-`, `bytes=a-b` or `bytes=-n`: the first byte and the length.
/// `Ok(None)` — the whole file, `Err` — nothing of it is in the file.
fn range(h: &HeaderMap, size: u64) -> Result<Option<(u64, u64)>, ()> {
    let Some(r) = h
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok()?.strip_prefix("bytes="))
    else {
        return Ok(None);
    };
    // Several ranges or nonsense may be answered with the whole file.
    let Some((a, b)) = r.trim().split_once('-') else {
        return Ok(None);
    };
    let (from, to) = match (a.parse::<u64>(), b.parse::<u64>()) {
        (Ok(a), Ok(b)) if a <= b => (a, b.min(size.saturating_sub(1))),
        (Ok(a), _) if b.is_empty() => (a, size.saturating_sub(1)),
        (_, Ok(n)) if a.is_empty() => (size.saturating_sub(n), size.saturating_sub(1)),
        _ => return Ok(None),
    };
    if from >= size || from > to {
        return Err(());
    }
    Ok(Some((from, to - from + 1)))
}

async fn send(path: &Path, kind: &'static str, method: &Method, h: &HeaderMap) -> Response {
    let open = async {
        let f = File::open(path).await?;
        let m = f.metadata().await?;
        Ok::<_, std::io::Error>((f, m))
    };
    let (mut file, meta) = match open.await {
        Ok((f, m)) if m.is_file() => (f, m),
        Ok(_) => return StatusCode::NOT_FOUND.into_response(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return StatusCode::NOT_FOUND.into_response();
        }
        Err(e) => {
            tracing::error!(path = %path.display(), error = %e, "cannot read");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };
    let size = meta.len();
    // Of the time and the size: enough to continue only the same file.
    let changed = (meta.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    let tag = format!("\"{changed:x}-{size:x}\"");
    let other = (h.get(header::IF_RANGE)).is_some_and(|v| v.as_bytes() != tag.as_bytes());
    let part = if other { Ok(None) } else { range(h, size) };
    let mut r = Response::builder()
        .header(header::CONTENT_TYPE, kind)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::ETAG, &tag)
        .header(header::CACHE_CONTROL, "no-cache")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    if h.get(header::IF_NONE_MATCH)
        .is_some_and(|v| v.as_bytes() == tag.as_bytes())
    {
        r = r.status(StatusCode::NOT_MODIFIED);
        return r.body(Body::empty()).unwrap_or_default();
    }
    let (from, left) = match part {
        Ok(None) => (0, size),
        Ok(Some((from, left))) => {
            let to = from + left - 1;
            r = r
                .status(StatusCode::PARTIAL_CONTENT)
                .header(header::CONTENT_RANGE, format!("bytes {from}-{to}/{size}"));
            (from, left)
        }
        Err(()) => {
            r = r
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{size}"));
            return r.body(Body::empty()).unwrap_or_default();
        }
    };
    r = r.header(header::CONTENT_LENGTH, HeaderValue::from(left));
    if method == Method::HEAD {
        return r.body(Body::empty()).unwrap_or_default();
    }
    if from > 0 && file.seek(SeekFrom::Start(from)).await.is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    let part = Part {
        file,
        left,
        buf: vec![0; 256 << 10],
    };
    r.body(Body::new(part)).unwrap_or_default()
}

/// The same for those who have a token, if the gate asks for one.
pub fn guarded(dir: PathBuf, gate: Arc<Gate>) -> Router {
    let ask = move |r: Request, next: Next| guard(gate.clone(), r, next);
    files(dir)
        .layer(axum::middleware::from_fn(ask))
        .merge(health())
}

/// The files of a repository; `/healthz` says that the process is alive.
pub fn router(dir: PathBuf) -> Router {
    files(dir).merge(health())
}

/// Tells nothing about the data, so it needs no token.
fn health() -> Router {
    Router::new().route("/healthz", get(|| async { "ok\n" }))
}

fn files(dir: PathBuf) -> Router {
    let dir = Arc::new(dir);
    let fixed = |name: &'static str, kind: &'static str| {
        get(
            move |State(dir): State<Arc<PathBuf>>, m: Method, h: HeaderMap| async move {
                send(&dir.join(name), kind, &m, &h).await
            },
        )
    };
    let package = |State(dir): State<Arc<PathBuf>>,
                   Param(name): Param<String>,
                   m: Method,
                   h: HeaderMap| async move {
        // Only what the catalogue names: a name with a path in it is not there.
        let text = tokio::fs::read(dir.join(CATALOG)).await.unwrap_or_default();
        let known = serde_json::from_slice::<Catalog>(&text)
            .is_ok_and(|c| c.packages.iter().any(|e| e.file == name));
        if !known || name.contains(['/', '\\']) || name.starts_with('.') {
            return StatusCode::NOT_FOUND.into_response();
        }
        let path = dir.join(PACKAGES).join(name);
        send(&path, "application/octet-stream", &m, &h).await
    };
    Router::new()
        .route(
            &format!("/{CATALOG}"),
            fixed(CATALOG, "application/json; charset=utf-8"),
        )
        .route(
            &format!("/{SIGNATURE}"),
            fixed(SIGNATURE, "application/octet-stream"),
        )
        .route(&format!("/{PACKAGES}/{{file}}"), get(package))
        .with_state(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        let r = |v: &str| {
            let mut h = HeaderMap::new();
            h.insert(header::RANGE, v.parse().unwrap());
            range(&h, 100)
        };
        assert_eq!(range(&HeaderMap::new(), 100), Ok(None));
        assert_eq!(r("bytes=0-"), Ok(Some((0, 100))));
        assert_eq!(r("bytes=40-"), Ok(Some((40, 60))));
        assert_eq!(r("bytes=40-49"), Ok(Some((40, 10))));
        assert_eq!(r("bytes=40-1000"), Ok(Some((40, 60))));
        assert_eq!(r("bytes=-10"), Ok(Some((90, 10))));
        assert_eq!(r("bytes=-1000"), Ok(Some((0, 100))));
        assert_eq!(r("bytes=100-"), Err(()));
        assert_eq!(r("bytes=-0"), Err(()));
        for whole in [
            "bytes=5-1",
            "bytes=a-b",
            "bytes=0-1,5-6",
            "lines=1-2",
            "bytes=7",
        ] {
            assert_eq!(r(whole), Ok(None), "{whole}");
        }
    }
}
