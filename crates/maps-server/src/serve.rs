//! Accepting connections: TLS, connection limit, orderly shutdown.

use crate::auth::Peer;
use crate::config::{Limits, Tls};
use anyhow::Context;
use axum::Router;
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use hyper_util::server::conn::auto;
use hyper_util::server::graceful::GracefulShutdown;
use hyper_util::service::TowerToHyperService;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;
use std::sync::{Arc, RwLock};
use std::time::{Duration, SystemTime};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpListener;
use tokio::sync::{Semaphore, watch};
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

pub async fn run(
    listener: TcpListener,
    tls: Option<TlsAcceptor>,
    router: Router,
    limits: Limits,
    permits: Arc<Semaphore>,
    metrics: Arc<crate::metrics::Metrics>,
    mut stop: watch::Receiver<bool>,
) {
    let builder = Arc::new(builder(&limits));
    let graceful = Arc::new(GracefulShutdown::new());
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
        let Ok(permit) = permits.clone().try_acquire_owned() else {
            metrics
                .rejected_connections
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            continue;
        };
        let _ = stream.set_nodelay(true);
        let (builder, tls) = (builder.clone(), tls.clone());
        let router = router.clone().layer(axum::Extension(Peer(peer)));
        let watcher = graceful.watcher();
        let handshake = limits.header_timeout;
        tokio::spawn(async move {
            let _permit = permit;
            match tls {
                None => connection(&builder, stream, router, watcher).await,
                Some(tls) => {
                    if let Ok(Ok(s)) = tokio::time::timeout(handshake, tls.accept(stream)).await {
                        connection(&builder, s, router, watcher).await;
                    }
                }
            }
        });
    }
    drop(listener);
    let Some(graceful) = Arc::into_inner(graceful) else {
        return;
    };
    tokio::select! {
        () = graceful.shutdown() => {}
        () = tokio::time::sleep(limits.shutdown_timeout) => {
            tracing::warn!("some requests did not finish before the shutdown deadline");
        }
    }
}

async fn connection<S>(
    builder: &auto::Builder<TokioExecutor>,
    stream: S,
    router: Router,
    watcher: hyper_util::server::graceful::Watcher,
) where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let service = TowerToHyperService::new(router);
    let conn = builder.serve_connection(TokioIo::new(stream), service);
    // Errors here are clients that went away or spoke something else.
    let _ = watcher.watch(conn.into_owned()).await;
}
