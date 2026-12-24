//! Accepting connections: TLS, their limit, an orderly end. The server of maps
//! does the same in its `serve.rs`; the hub does not depend on it.

use crate::access::Peer;
use anyhow::Context;
use axum::{Extension, Router};
use clitext::tr;
use hyper::server::conn::http1;
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::server::graceful::{GracefulShutdown, Watcher};
use hyper_util::service::TowerToHyperService;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;
use std::path::PathBuf;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, SystemTime};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tokio_rustls::TlsAcceptor;

#[derive(Clone, Debug)]
pub struct Tls {
    /// PEM certificate chain, leaf first.
    pub cert: PathBuf,
    /// PEM private key.
    pub key: PathBuf,
}

#[derive(Clone, Debug)]
pub struct Limits {
    /// The rest is refused at once.
    pub connections: usize,
    /// For the TLS handshake, and for the head of a request; also ends idle
    /// connections.
    pub header_timeout: Duration,
    /// How often the files of the certificate are looked at.
    pub reload_interval: Duration,
    /// Downloads can be continued, so nobody waits long for them at the end.
    pub shutdown_timeout: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            // Two descriptors for a download; a service often has 1024.
            connections: 256,
            header_timeout: Duration::from_secs(15),
            reload_interval: Duration::from_secs(5),
            shutdown_timeout: Duration::from_secs(5),
        }
    }
}

/// Time and size of the certificate and of the key.
type Stamp = [Option<(SystemTime, u64)>; 2];

/// The certificate, read again when its files change.
#[derive(Debug)]
pub struct CertStore {
    files: Tls,
    current: RwLock<(Arc<CertifiedKey>, Stamp)>,
}

impl CertStore {
    fn load(files: &Tls) -> anyhow::Result<CertifiedKey> {
        let cert = files.cert.display();
        let chain = CertificateDer::pem_file_iter(&files.cert)
            .and_then(Iterator::collect::<Result<Vec<_>, _>>)
            .with_context(
                || tr!(kk: "{cert} сертификаты", ru: "сертификат {cert}", en: "certificate {cert}"),
            )?;
        anyhow::ensure!(
            !chain.is_empty(),
            tr!(kk: "{cert} ішінде сертификат жоқ", ru: "в {cert} нет сертификата", en: "no certificate in {cert}")
        );
        let path = files.key.display();
        let what =
            || tr!(kk: "{path} жабық кілті", ru: "закрытый ключ {path}", en: "private key {path}");
        let key = PrivateKeyDer::from_pem_file(&files.key).with_context(what)?;
        let key = rustls::crypto::ring::sign::any_supported_type(&key).with_context(what)?;
        let pair = CertifiedKey::new(chain, key);
        pair.keys_match()
            .with_context(|| tr!(
                kk: "сертификат пен кілт бір-біріне сәйкес емес", ru: "сертификат и ключ не от одной пары",
                en: "the certificate and the key do not belong together"))?;
        Ok(pair)
    }

    fn stamp(files: &Tls) -> Stamp {
        [&files.cert, &files.key].map(|p| {
            let m = std::fs::metadata(p).ok()?;
            Some((m.modified().ok()?, m.len()))
        })
    }

    pub fn open(files: Tls) -> anyhow::Result<Arc<Self>> {
        let stamp = Self::stamp(&files);
        Ok(Arc::new(Self {
            current: RwLock::new((Arc::new(Self::load(&files)?), stamp)),
            files,
        }))
    }

    /// Takes over a renewed certificate; keeps the old one if it is unusable.
    fn refresh(&self) {
        let stamp = Self::stamp(&self.files);
        if stamp
            == (self.current.read())
                .unwrap_or_else(PoisonError::into_inner)
                .1
        {
            return;
        }
        // Half-written pairs fail here and are tried again next time.
        match Self::load(&self.files) {
            Ok(k) => {
                let mut c = (self.current.write()).unwrap_or_else(PoisonError::into_inner);
                *c = (Arc::new(k), stamp);
                tracing::info!("TLS certificate reloaded");
            }
            Err(e) => tracing::error!(error = %format!("{e:#}"), "TLS certificate not reloaded"),
        }
    }

    fn acceptor(self: &Arc<Self>) -> anyhow::Result<TlsAcceptor> {
        #[allow(deprecated, reason = "the same provider as in the server of maps")]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let mut c = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()?
            .with_no_client_auth()
            .with_cert_resolver(self.clone());
        c.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(TlsAcceptor::from(Arc::new(c)))
    }
}

impl ResolvesServerCert for CertStore {
    fn resolve(&self, _: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        let c = self.current.read().unwrap_or_else(PoisonError::into_inner);
        Some(c.0.clone())
    }
}

/// Serves until `stop` completes; with `certs` only over TLS.
pub async fn run(
    listener: TcpListener,
    certs: Option<Arc<CertStore>>,
    router: Router,
    limits: Limits,
    stop: impl Future<Output = ()>,
) -> anyhow::Result<()> {
    let acceptor = certs.as_ref().map(CertStore::acceptor).transpose()?;
    let mut builder = http1::Builder::new();
    builder
        .timer(TokioTimer::new())
        .header_read_timeout(limits.header_timeout)
        .max_buf_size(64 << 10);
    let permits = Arc::new(Semaphore::new(limits.connections));
    let graceful = GracefulShutdown::new();
    let mut renewal = tokio::time::interval(limits.reload_interval);
    let mut full = false;
    tokio::pin!(stop);
    loop {
        let (stream, from) = tokio::select! {
            r = listener.accept() => match r {
                Ok(found) => found,
                Err(e) => {
                    // Out of descriptors, or the client is gone already.
                    tracing::warn!(error = %e, "accept failed");
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    continue;
                }
            },
            _ = renewal.tick() => {
                if let Some(c) = certs.clone() {
                    tokio::task::spawn_blocking(move || c.refresh());
                }
                continue;
            }
            () = &mut stop => break,
        };
        let Ok(permit) = permits.clone().try_acquire_owned() else {
            if !full {
                tracing::warn!(limit = limits.connections, "too many connections");
            }
            full = true;
            continue;
        };
        full = false;
        let _ = stream.set_nodelay(true);
        let (builder, router, tls) = (builder.clone(), router.clone(), acceptor.clone());
        let router = router.layer(Extension(Peer(from.ip())));
        let watcher = graceful.watcher();
        tokio::spawn(async move {
            let _permit = permit;
            let Some(tls) = tls else {
                return connection(&builder, stream, router, watcher).await;
            };
            match tokio::time::timeout(limits.header_timeout, tls.accept(stream)).await {
                Ok(Ok(s)) => connection(&builder, s, router, watcher).await,
                Ok(Err(e)) => tracing::debug!(error = %e, "no TLS connection"),
                Err(_) => tracing::debug!("no TLS connection in time"),
            }
        });
    }
    drop(listener);
    let _ = tokio::time::timeout(limits.shutdown_timeout, graceful.shutdown()).await;
    Ok(())
}

async fn connection<S>(builder: &http1::Builder, stream: S, router: Router, watcher: Watcher)
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let conn = builder.serve_connection(TokioIo::new(stream), TowerToHyperService::new(router));
    // Errors here are clients that went away or spoke something else.
    let _ = watcher.watch(conn).await;
}
