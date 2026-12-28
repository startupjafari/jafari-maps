//! A small HTTP client that shows exactly what is sent.

use axum::http::{HeaderMap, Request};
use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper_util::rt::TokioIo;
use serde_json::Value;
use std::net::SocketAddr;

#[derive(Clone)]
pub struct Client {
    pub addr: SocketAddr,
    pub cookies: Vec<(String, String)>,
    /// Sent with every request.
    pub headers: Vec<(String, String)>,
    /// Sent with unsafe methods, as a browser does; `None` sends nothing.
    pub origin: Option<String>,
}

#[derive(Debug)]
pub struct Reply {
    pub status: u16,
    pub headers: HeaderMap,
    pub body: Bytes,
}

impl Reply {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&self.body)))
    }

    pub fn code(&self) -> String {
        self.json()["error"]["code"].as_str().unwrap().to_owned()
    }

    pub fn header(&self, name: &str) -> &str {
        self.headers.get(name).map_or("", |v| v.to_str().unwrap())
    }
}

impl Client {
    pub fn new(addr: SocketAddr) -> Self {
        Self {
            addr,
            cookies: Vec::new(),
            headers: Vec::new(),
            origin: Some(format!("http://{addr}")),
        }
    }

    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    pub fn bearer(mut self, key: &str) -> Self {
        self.origin = None;
        self.header("authorization", &format!("Bearer {key}"))
    }

    pub fn origin(mut self, origin: Option<&str>) -> Self {
        self.origin = origin.map(str::to_owned);
        self
    }

    pub fn request(
        &self,
        method: &str,
        path: &str,
        kind: &str,
        body: Vec<u8>,
    ) -> Request<Full<Bytes>> {
        let mut r = Request::builder()
            .method(method)
            .uri(path)
            .header("host", self.addr.to_string());
        if !body.is_empty() {
            r = r.header("content-type", kind);
        }
        if let Some(o) = self.origin.as_ref().filter(|_| method != "GET") {
            r = r.header("origin", o);
        }
        if !self.cookies.is_empty() {
            let all: Vec<_> = self
                .cookies
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect();
            r = r.header("cookie", all.join("; "));
        }
        for (k, v) in &self.headers {
            r = r.header(k, v);
        }
        r.body(Full::new(body.into())).unwrap()
    }

    pub async fn send(&mut self, method: &str, path: &str, kind: &str, body: Vec<u8>) -> Reply {
        let req = self.request(method, path, kind, body.clone());
        let io = tokio::net::TcpStream::connect(self.addr).await.unwrap();
        let r = exchange(io, req).await;
        let kind = r.header("content-type");
        super::contract::check(method, path, &body, r.status, kind, &r.body);
        for v in r.headers.get_all("set-cookie") {
            let v = v.to_str().unwrap();
            let (name, rest) = v.split_once('=').unwrap();
            let value = rest.split(';').next().unwrap();
            self.cookies.retain(|c| c.0 != name);
            if !value.is_empty() {
                self.cookies.push((name.into(), value.into()));
            }
        }
        r
    }

    pub async fn get(&mut self, path: &str) -> Reply {
        self.send("GET", path, "", vec![]).await
    }

    pub async fn post(&mut self, path: &str, body: Value) -> Reply {
        self.json("POST", path, body).await
    }

    pub async fn json(&mut self, method: &str, path: &str, body: Value) -> Reply {
        self.send(method, path, "application/json", body.to_string().into())
            .await
    }

    pub async fn delete(&mut self, path: &str) -> Reply {
        self.send("DELETE", path, "", vec![]).await
    }
}

pub async fn exchange<S>(io: S, req: Request<Full<Bytes>>) -> Reply
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let (mut send, conn) = hyper::client::conn::http1::handshake(TokioIo::new(io))
        .await
        .unwrap();
    tokio::spawn(conn);
    let r = send.send_request(req).await.unwrap();
    let (parts, body) = r.into_parts();
    Reply {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body: body.collect().await.unwrap().to_bytes(),
    }
}
