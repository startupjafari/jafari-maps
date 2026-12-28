//! Accepting connections: TLS, connection limit, orderly shutdown.

use crate::auth::Peer;
use crate::config::{Limits, Tls};
use crate::metrics::Metrics;
use crate::net::{IpNet, ip_bucket};
use anyhow::Context;
use axum::Router;
use axum::body::{Body, HttpBody};
use hyper::body::{Frame, SizeHint};
use hyper::service::Service;
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use hyper_util::server::conn::auto;
use hyper_util::service::TowerToHyperService;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;
use std::collections::HashMap;
use std::net::IpAddr;
use std::pin::{Pin, pin};
use std::sync::{Arc, Mutex, RwLock};
use std::task::Poll;
use std::time::{Duration, SystemTime};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpListener;
use tokio::sync::{Semaphore, watch};
use tokio::time::Instant;
use tokio_rustls::TlsAcceptor;

/// The certificate, read again when its files change.
#[derive(Debug)]
pub struct CertStore {
    files: Tls,
    current: RwLock<(Arc<CertifiedKey>, Option<SystemTime>)>,
}

impl CertStore {
    fn load(files: &Tls) -> anyhow::Result<CertifiedKey> {
        let chain = CertificateDer::pem_file_iter(&files.cert)
            .and_then(Iterator::collect::<Result<Vec<_>, _>>)
            .with_context(|| format!("certificate {}", files.cert.display()))?;
        anyhow::ensure!(
            !chain.is_empty(),
            "no certificate in {}",
            files.cert.display()
        );
        let key = PrivateKeyDer::from_pem_file(&files.key)
            .with_context(|| format!("private key {}", files.key.display()))?;
        let key = rustls::crypto::ring::sign::any_supported_type(&key)?;
        let pair = CertifiedKey::new(chain, key);
        pair.keys_match()
            .context("the certificate and the key do not belong together")?;
        Ok(pair)
    }

    fn changed(files: &Tls) -> Option<SystemTime> {
        let t = |p| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        t(&files.cert).max(t(&files.key))
    }

    pub fn open(files: &Tls) -> anyhow::Result<Arc<Self>> {
        Ok(Arc::new(Self {
            current: RwLock::new((Arc::new(Self::load(files)?), Self::changed(files))),
            files: files.clone(),
        }))
    }

    /// Takes over a renewed certificate; keeps the old one if it is unusable.
    pub fn refresh(&self) {
        let time = Self::changed(&self.files);
        if time == self.current.read().unwrap_or_else(|e| e.into_inner()).1 {
            return;
        }
        // Half-written pairs fail here and are tried again next time.
        match Self::load(&self.files) {
            Ok(k) => {
                *self.current.write().unwrap_or_else(|e| e.into_inner()) = (Arc::new(k), time);
                tracing::info!("TLS certificate reloaded");
            }
            Err(e) => tracing::error!(error = %format!("{e:#}"), "TLS certificate not reloaded"),
        }
    }

    pub fn acceptor(self: &Arc<Self>) -> anyhow::Result<TlsAcceptor> {
        #[allow(
            deprecated,
            reason = "ring is chosen because it needs no cmake; it lacks hybrid post-quantum key exchange"
        )]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let mut c = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()?
            .with_no_client_auth()
            .with_cert_resolver(self.clone());
        c.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
        Ok(TlsAcceptor::from(Arc::new(c)))
    }
}

impl ResolvesServerCert for CertStore {
    fn resolve(&self, _: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        Some(
            self.current
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .0
                .clone(),
        )
    }
}

fn builder(limits: &Limits) -> auto::Builder<TokioExecutor> {
    let mut b = auto::Builder::new(TokioExecutor::new());
    b.http1()
        .timer(TokioTimer::new())
        // Also closes idle keep-alive connections.
        .header_read_timeout(limits.header_timeout)
        .max_buf_size(64 << 10);
    b.http2()
        .timer(TokioTimer::new())
        .max_concurrent_streams(128)
        .max_header_list_size(32 << 10)
        .keep_alive_interval(Duration::from_secs(30))
        .keep_alive_timeout(Duration::from_secs(20));
    b
}

/// Completes on shutdown, also when the handle was dropped.
pub async fn stopped(stop: &mut watch::Receiver<bool>) {
    let _ = stop.wait_for(|s| *s).await;
}

/// Connections by address, so that one client cannot take all of them.
#[derive(Default)]
struct Crowd(Mutex<HashMap<IpAddr, usize>>);

struct Seat(Arc<Crowd>, IpAddr);

impl Crowd {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<IpAddr, usize>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn enter(self: &Arc<Self>, ip: IpAddr, most: usize) -> Option<Seat> {
        let mut all = self.lock();
        let n = all.entry(ip).or_default();
        if *n >= most {
            return None;
        }
        *n += 1;
        Some(Seat(self.clone(), ip))
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        let mut all = self.0.lock();
        if let Some(n) = all.get_mut(&self.1) {
            *n -= 1;
            if *n == 0 {
                all.remove(&self.1);
            }
        }
    }
}

/// Who is let in, and for how long.
pub struct Gate {
    pub limits: Limits,
    pub proxies: Vec<IpNet>,
    pub permits: Arc<Semaphore>,
    pub metrics: Arc<Metrics>,
}

pub async fn run(
    listener: TcpListener,
    tls: Option<TlsAcceptor>,
    router: Router,
    gate: Gate,
    mut stop: watch::Receiver<bool>,
) {
    let limits = &gate.limits;
    let builder = Arc::new(builder(limits));
    let crowd = Arc::new(Crowd::default());
    // Every connection holds a sender; the last one gone ends the wait.
    let (alive, mut all_gone) = tokio::sync::mpsc::channel::<()>(1);
    loop {
        let (stream, peer) = tokio::select! {
            r = listener.accept() => match r {
                Ok(v) => v,
                Err(e) => {
                    // Out of descriptors, or the client is gone already.
                    tracing::warn!(error = %e, "accept failed");
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    continue;
                }
            },
            () = stopped(&mut stop) => break,
        };
        // Refusing at once is better than an invisible queue.
        let permit = gate.permits.clone().try_acquire_owned().ok();
        let ip = peer.ip().to_canonical();
        let most = match gate.proxies.iter().any(|n| n.contains(ip)) {
            true => usize::MAX,
            false => limits.ip_connections,
        };
        let seat = crowd.enter(ip_bucket(ip), most);
        let (Some(permit), Some(seat)) = (permit, seat) else {
            gate.metrics
                .rejected_connections
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            continue;
        };
        let _ = stream.set_nodelay(true);
        let (builder, tls) = (builder.clone(), tls.clone());
        let router = router.clone().layer(axum::Extension(Peer(peer)));
        let (handshake, idle) = (limits.header_timeout, limits.idle_timeout);
        let (alive, stop) = (alive.clone(), stop.clone());
        tokio::spawn(async move {
            let _held = (permit, seat, alive);
            match tls {
                None => connection(&builder, stream, router, idle, stop).await,
                Some(tls) => {
                    if let Ok(Ok(s)) = tokio::time::timeout(handshake, tls.accept(stream)).await {
                        connection(&builder, s, router, idle, stop).await;
                    }
                }
            }
        });
    }
    drop((listener, alive));
    tokio::select! {
        _ = all_gone.recv() => {}
        () = tokio::time::sleep(limits.shutdown_timeout) => {
            tracing::warn!("some requests did not finish before the shutdown deadline");
        }
    }
}

/// Requests at work and the moment the last one ended.
struct Activity(Mutex<(usize, Instant)>);

impl Activity {
    fn change(&self, f: impl FnOnce(usize) -> usize) {
        let mut a = self.0.lock().unwrap_or_else(|e| e.into_inner());
        *a = (f(a.0), Instant::now());
    }

    /// When the connection will have been idle for so long.
    fn idle_at(&self, limit: Duration) -> Instant {
        match *self.0.lock().unwrap_or_else(|e| e.into_inner()) {
            (0, since) => since + limit,
            _ => Instant::now() + limit,
        }
    }
}

struct Working(Arc<Activity>);

impl Drop for Working {
    fn drop(&mut self) {
        self.0.change(|n| n - 1);
    }
}

/// An answer is at work until its last byte is taken.
struct Held {
    body: Body,
    _working: Working,
}

impl HttpBody for Held {
    type Data = <Body as HttpBody>::Data;
    type Error = <Body as HttpBody>::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        Pin::new(&mut self.body).poll_frame(cx)
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}

async fn connection<S>(
    builder: &auto::Builder<TokioExecutor>,
    stream: S,
    router: Router,
    idle: Duration,
    mut stop: watch::Receiver<bool>,
) where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let activity = Arc::new(Activity(Mutex::new((0, Instant::now()))));
    let seen = activity.clone();
    let service = hyper::service::service_fn(move |r| {
        seen.change(|n| n + 1);
        let (working, router) = (Working(seen.clone()), router.clone());
        async move {
            let r = TowerToHyperService::new(router).call(r).await?;
            Ok::<_, std::convert::Infallible>(r.map(|body| Held {
                body,
                _working: working,
            }))
        }
    });
    let mut conn = pin!(builder.serve_connection(TokioIo::new(stream), service));
    // A client of HTTP/2 that answers pings would stay for ever otherwise.
    loop {
        let until = activity.idle_at(idle);
        // Errors here are clients that went away or spoke something else.
        tokio::select! {
            _ = conn.as_mut() => return,
            () = tokio::time::sleep_until(until) => {}
            () = stopped(&mut stop) => break,
        }
        if activity.idle_at(idle) <= Instant::now() {
            break;
        }
    }
    // What is being answered is finished; a client that does not say goodbye
    // is not waited for longer than that.
    conn.as_mut().graceful_shutdown();
    loop {
        let until = activity.idle_at(idle);
        tokio::select! {
            _ = conn.as_mut() => return,
            () = tokio::time::sleep_until(until) => {}
        }
        if activity.idle_at(idle) <= Instant::now() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_address_has_its_share() {
        let crowd = Arc::new(Crowd::default());
        let [a, b] = [1, 2].map(|n| IpAddr::from([192, 0, 2, n]));
        let first = crowd.enter(a, 2);
        let second = crowd.enter(a, 2);
        assert!(first.is_some() && second.is_some());
        assert!(crowd.enter(a, 2).is_none());
        assert!(crowd.enter(b, 2).is_some(), "others are not affected");
        drop(first);
        assert!(crowd.enter(a, 2).is_some());
        drop(second);
        assert!(crowd.lock().is_empty(), "addresses are forgotten");
    }
}
