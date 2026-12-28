//! Jafari Maps Server: the HTTP API, access control and the web application
//! in one process without external services.
//!
//! [`run`] serves until a signal; [`start`] returns a [`Handle`] for tests and
//! for embedding. Maintenance is in [`backup`](mod@backup).

mod analytics;
mod api;
mod auth;
pub mod backup;
mod borders;
mod catalog;
mod checked;
mod config;
mod crypto;
mod data;
mod desk;
mod error;
mod events;
mod features;
mod geojson;
mod jobs;
mod ldap;
mod made;
mod metrics;
mod nano;
mod net;
mod outbox;
mod planet;
mod pool;
pub mod regions;
mod routes;
mod serve;
mod shown;
mod sources;
mod store;
mod terrain;
mod totp;
mod tracks;
mod uploads;
mod voice;
mod web;
mod world;

pub use config::{Config, KeySource, Limits, Mode, Tls};
pub use ldap::LdapConfig;
pub use net::IpNet;

use anyhow::Context;
use auth::AuthCache;
use axum::extract::{MatchedPath, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use data::Catalog;
use error::ApiError;
use metrics::Metrics;
use net::{GuessThrottle, Origins, RateLimiter};
use pool::Pool;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;
use store::Store;
use tokio::sync::{Semaphore, watch};

/// Everything the handlers share.
struct App {
    config: Config,
    store: Arc<dyn Store>,
    catalog: Arc<Catalog>,
    /// External sources; `None` when they are switched off.
    engine: Option<Arc<dataengine::Engine>>,
    /// What the layers of sources look like now, for a moment.
    shown: shown::Cache,
    /// Which records of several sources are of one event.
    same: catalog::same::Cache,
    statistics: api::statistics::Cache,
    analytics: api::analytics::Cache,
    heights: terrain::HeightCache,
    /// Tiles where countries meet.
    world_tiles: Arc<world::tiles::TileCache>,
    cache: AuthCache,
    origins: Origins,
    /// Who may show the page for other sites.
    frames: api::embed::Frames,
    limiter: RateLimiter,
    guesses: GuessThrottle,
    metrics: Arc<Metrics>,
    started: i64,
    search_pool: Pool,
    /// What is at a point: short work that must not wait behind searches.
    reverse_pool: Pool,
    route_pool: Pool,
    /// Reads external sources: a large one must not hold the search.
    source_pool: Pool,
    /// Draws pictures of models.
    picture_pool: Pool,
    /// Pictures the outside is asked for: whoever waits there keeps nobody else.
    near_pool: Pool,
    /// Puts tiles of the world together.
    tile_pool: Pool,
    hash_permits: Arc<Semaphore>,
    layer_permits: Arc<Semaphore>,
    /// Imports, exports and trials of sources.
    source_permits: Arc<Semaphore>,
    /// Frames of cameras: each may wait for a slow camera.
    frame_permits: Arc<Semaphore>,
    /// Satellites, aircraft and ships: the same.
    live_permits: Arc<Semaphore>,
    /// Nano thinks of one request at a time, the others wait.
    nano_permits: Semaphore,
    satellites: api::live::Ready,
    updates: api::updates::Cache,
    nano: Option<nano::Nano>,
    /// What an encyclopedia says; without the file nothing is known.
    know: Option<know::Know>,
    rules: desk::Cache,
    voice: voice::Voice,
    connections: Arc<Semaphore>,
    setup_token: Option<blake3::Hash>,
    directory: Option<Arc<ldap::Directory>>,
    jobs: Arc<jobs::Jobs>,
    uploads: uploads::Uploads,
    packages: api::data_center::PackageCache,
    pictures: api::fields::PicturesCache,
    /// Switching and deleting versions of datasets, one at a time.
    versions: std::sync::Mutex<()>,
    events: events::State,
    tracks: tracks::Tracks,
    outbox: outbox::Outbox,
}

impl App {
    /// Looks for new data and records what changed; blocking.
    fn refresh_data(&self) {
        let before = self.catalog.world().map(|w| w.version.clone());
        for e in self.catalog.refresh() {
            if let Err(e) = self.store.audit(e) {
                tracing::error!(error = %e, "cannot write the audit log");
            }
        }
        let Some(world) = self.catalog.world() else {
            return;
        };
        if before.as_ref() == Some(&world.version) {
            return;
        }
        // The server is gone, or there is another world.
        let (catalog, version) = (Arc::downgrade(&self.catalog), world.version.clone());
        let old = move || {
            let now = catalog.upgrade().and_then(|c| c.world());
            now.is_none_or(|w| w.version != version)
        };
        let (cache, tiles) = (self.world_tiles.clone(), (world.clone(), old.clone()));
        let words = (world.clone(), old.clone());
        let work = std::thread::Builder::new().name("world".into());
        let made = work.spawn(move || {
            cache.tidy();
            tiles.0.prepare(&cache, tiles.1);
        });
        if let Err(e) = made {
            tracing::warn!(error = %e, "tiles of the world are not made in advance");
        }
        let work = std::thread::Builder::new().name("words".into());
        if let Err(e) = work.spawn(move || words.0.warm_search(words.1)) {
            tracing::warn!(error = %e, "dictionaries are not read in advance");
        }
        let work = std::thread::Builder::new().name("borders".into());
        if let Err(e) = work.spawn(move || world.learn_borders(old)) {
            tracing::warn!(error = %e, "borders are not looked through in advance");
        }
    }
}

/// A running server.
pub struct Handle {
    addr: SocketAddr,
    setup_token: Option<String>,
    app: Arc<App>,
    stop: watch::Sender<bool>,
    server: tokio::task::JoinHandle<()>,
    watcher: tokio::task::JoinHandle<()>,
    people: tokio::task::JoinHandle<()>,
    events: tokio::task::JoinHandle<()>,
    _lock: backup::StateLock,
}

impl Handle {
    /// The address in use; useful when port 0 was asked for.
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// The one-time token for the first organization, while there is none.
    pub fn setup_token(&self) -> Option<&str> {
        self.setup_token.as_deref()
    }

    /// Looks for new data now instead of at the next interval.
    pub async fn reload(&self) {
        let app = self.app.clone();
        let _ = tokio::task::spawn_blocking(move || app.refresh_data()).await;
    }

    /// Stops accepting, lets running requests finish and closes everything.
    pub async fn shutdown(self) {
        let _ = self.stop.send(true);
        self.app.outbox.stop();
        let _ = self.server.await;
        let _ = self.watcher.await;
        let _ = self.people.await;
        let _ = self.events.await;
        let app = self.app.clone();
        let _ = tokio::task::spawn_blocking(move || {
            app.jobs.stop();
            if let Some(e) = &app.engine {
                e.stop();
            }
        })
        .await;
    }
}

/// Serves until Ctrl-C or SIGTERM. The setup token is printed to the
/// console, not to the log: logs are collected and read by others.
pub async fn run(config: Config) -> anyhow::Result<()> {
    let handle = start(config).await?;
    if let Some(t) = handle.setup_token() {
        eprintln!(
            "\nThis server has no organization yet. Open it in a browser and enter\n\
             this one-time setup token (a new one is made at every start):\n\n    {t}\n"
        );
    }
    signal().await?;
    tracing::info!("shutting down");
    handle.shutdown().await;
    Ok(())
}

async fn signal() -> anyhow::Result<()> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut term = signal(SignalKind::terminate())?;
        tokio::select! {
            r = tokio::signal::ctrl_c() => r?,
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    tokio::signal::ctrl_c().await?;
    Ok(())
}

/// Opens the state, binds the address and begins to serve. Datasets are
/// opened in the background; `/readyz` tells when.
pub async fn start(config: Config) -> anyhow::Result<Handle> {
    config.check_network()?;
    let origins = Origins::new(config.public_url.as_deref(), &config.trusted_origins)?;
    let certs = config
        .tls
        .as_ref()
        .map(serve::CertStore::open)
        .transpose()?;
    let acceptor = certs.as_ref().map(|c| c.acceptor()).transpose()?;
    let directory = config
        .ldap
        .clone()
        .map(|l| ldap::Directory::new(l, config.mode))
        .transpose()?
        .map(Arc::new);
    let c = config.clone();
    let catalog = Arc::new(Catalog::new(
        &config.data_dir,
        &config.state_dir,
        config.verify_data,
    ));
    let maps = catalog.clone();
    let (lock, store, configured, jobs, uploads, engine) = tokio::task::spawn_blocking(move || {
        let lock = backup::lock_state(&c.state_dir)?;
        let store = backup::open_store(&c)?;
        let configured = store.configured()?;
        crypto::dummy_hash();
        let store: Arc<dyn Store> = Arc::new(store);
        let uploads = if c.manage_data {
            let dir = c.data_dir.join("packages");
            std::fs::create_dir_all(&dir)
                .and_then(|()| tempfile::tempfile_in(&dir))
                .with_context(|| {
                    format!(
                        "managing data needs a writable directory: {}",
                        dir.display()
                    )
                })?;
            api::data_center::sweep(&c.data_dir);
            uploads::Uploads::open(&c.data_dir, c.limits.uploads)
        } else {
            uploads::Uploads::none(&c.data_dir)
        };
        let engine = if c.sources {
            Some(sources::open(&c, maps)?)
        } else {
            None
        };
        let jobs = Arc::new(jobs::Jobs::open(&c, store.clone())?);
        anyhow::Ok((lock, store, configured, jobs, uploads, engine))
    })
    .await??;
    let setup_token = (!configured).then(crypto::new_token);
    let l = config.limits.clone();
    let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
    let app = Arc::new(App {
        store,
        directory,
        jobs,
        uploads,
        packages: Default::default(),
        pictures: Default::default(),
        versions: Default::default(),
        events: Default::default(),
        tracks: tracks::Tracks::new(&config)?,
        outbox: outbox::Outbox::new(&config),
        catalog,
        engine,
        shown: Default::default(),
        same: Default::default(),
        statistics: Default::default(),
        analytics: Default::default(),
        heights: terrain::HeightCache::new(l.height_cache_bytes),
        cache: AuthCache::default(),
        origins,
        frames: Default::default(),
        limiter: RateLimiter::default(),
        guesses: GuessThrottle::new(l.login_failures),
        metrics: Arc::default(),
        started: store::now(),
        search_pool: Pool::new("search", l.search_threads, l.search_queue, l.search_timeout)?,
        reverse_pool: Pool::new(
            "reverse",
            (cores / 2).clamp(1, 4),
            l.search_queue,
            l.search_timeout,
        )?,
        source_pool: Pool::new(
            "sources",
            (cores / 2).clamp(1, 4),
            l.search_queue,
            l.search_timeout,
        )?,
        near_pool: Pool::new("near", 6, 256, l.route_timeout)?,
        picture_pool: Pool::new("pictures", (cores / 2).clamp(1, 4), 512, l.route_timeout)?,
        world_tiles: Arc::new(world::tiles::TileCache::new(config.state_dir.join("world"))),
        tile_pool: Pool::new("tiles", (cores / 2).clamp(1, 4), 512, l.route_timeout)?,
        route_pool: Pool::new("route", l.route_threads, l.route_queue, l.route_timeout)?,
        hash_permits: Arc::new(Semaphore::new(cores.clamp(1, 4))),
        layer_permits: Arc::new(Semaphore::new(2)),
        source_permits: Arc::new(Semaphore::new(2)),
        frame_permits: Arc::new(Semaphore::new(8)),
        live_permits: Arc::new(Semaphore::new(8)),
        nano_permits: Semaphore::new(1),
        satellites: Default::default(),
        updates: Default::default(),
        nano: nano::Nano::new(&config),
        know: api::know::open(&config.data_dir),
        rules: desk::Cache::default(),
        voice: voice::Voice::new(&config),
        connections: Arc::new(Semaphore::new(l.max_connections)),
        setup_token: setup_token.as_ref().map(|t| blake3::hash(t.as_bytes())),
        config,
    });
    let listener = tokio::net::TcpListener::bind(app.config.listen)
        .await
        .with_context(|| format!("cannot listen on {}", app.config.listen))?;
    let addr = listener.local_addr()?;
    app.load_frames();
    app.jobs.attach(&app);
    if app.config.manage_data {
        app.jobs.start()?;
    }
    // Only now: a server that could not start must not have asked anybody.
    if let Some(e) = &app.engine {
        e.start();
    }
    let (stop, stopped) = watch::channel(false);
    let server = tokio::spawn(serve::run(
        listener,
        acceptor,
        service(&app),
        serve::Gate {
            limits: l,
            proxies: app.config.trusted_proxies.clone(),
            permits: app.connections.clone(),
            metrics: app.metrics.clone(),
        },
        stopped.clone(),
    ));
    let watcher = tokio::spawn(watch_files(app.clone(), certs, stopped.clone()));
    let people = tokio::spawn(watch_people(app.clone(), stopped.clone()));
    tokio::spawn(sweep_tracks(app.clone(), stopped.clone()));
    tokio::spawn(write_briefs(app.clone(), stopped.clone()));
    tokio::spawn(send_messages(app.clone(), stopped.clone()));
    tokio::spawn(desk::bot::run(app.clone(), stopped.clone()));
    let events = tokio::spawn(watch_events(app.clone(), stopped));
    tracing::info!(%addr, tls = app.config.tls.is_some(), "listening");
    if !app.config.https() && !addr.ip().is_loopback() {
        tracing::warn!("passwords and positions travel unencrypted: configure TLS or public_url");
    }
    Ok(Handle {
        addr,
        setup_token,
        app,
        stop,
        server,
        watcher,
        people,
        events,
        _lock: lock,
    })
}

async fn watch_files(
    app: Arc<App>,
    certs: Option<Arc<serve::CertStore>>,
    mut stop: watch::Receiver<bool>,
) {
    loop {
        let (a, c) = (app.clone(), certs.clone());
        let done = tokio::task::spawn_blocking(move || {
            a.refresh_data();
            if let Some(c) = c {
                c.refresh();
            }
            api::analytics::prepare(&a);
        });
        if let Err(e) = done.await {
            tracing::error!(error = %e, "refreshing the data failed");
        }
        tokio::select! {
            () = tokio::time::sleep(app.config.reload_interval) => {}
            () = serve::stopped(&mut stop) => return,
        }
    }
}

/// Ends the sessions of people the directory does not let in any more and
/// follows changes of their groups.
async fn watch_people(app: Arc<App>, mut stop: watch::Receiver<bool>) {
    let Some(directory) = &app.directory else {
        return;
    };
    let mut heard = Instant::now();
    loop {
        tokio::select! {
            () = tokio::time::sleep(directory.recheck_every()) => {}
            () = serve::stopped(&mut stop) => return,
        }
        let done = tokio::select! {
            r = app.recheck_people(directory, &mut heard) => r,
            () = serve::stopped(&mut stop) => return,
        };
        if let Err(e) = done {
            tracing::error!(code = e.code, "cannot check the people from the directory");
        }
    }
}

/// Forgets old tracks; apart from the rules, which may take their time.
async fn sweep_tracks(app: Arc<App>, mut stop: watch::Receiver<bool>) {
    loop {
        let a = app.clone();
        let sweep = move || {
            a.sweep_journal()?;
            a.sweep_tracks()
        };
        match tokio::task::spawn_blocking(sweep).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => tracing::error!(error = %format!("{e:#}"), "cannot forget old tracks"),
            Err(e) => tracing::error!(error = %e, "forgetting old tracks failed"),
        }
        tokio::select! {
            () = tokio::time::sleep(tracks::SWEEP) => {}
            () = serve::stopped(&mut stop) => return,
        }
    }
}

/// Makes the briefs of the morning, each at its hour.
async fn write_briefs(app: Arc<App>, mut stop: watch::Receiver<bool>) {
    loop {
        tokio::select! {
            () = tokio::time::sleep(app.config.reload_interval.max(std::time::Duration::from_secs(30))) => {}
            () = serve::stopped(&mut stop) => return,
        }
        let a = app.clone();
        match tokio::task::spawn_blocking(move || a.make_briefs()).await {
            Ok(Ok(_)) => {}
            Ok(Err(e)) => tracing::error!(error = %format!("{e:#}"), "cannot make the briefs"),
            Err(e) => tracing::error!(error = %e, "making the briefs failed"),
        }
    }
}

/// Sends what waits for the outside; apart from the rules, which must not wait
/// for the server of somebody else.
async fn send_messages(app: Arc<App>, mut stop: watch::Receiver<bool>) {
    loop {
        tokio::select! {
            () = tokio::time::sleep(app.config.reload_interval) => {}
            () = app.outbox.wake.notified() => {}
            () = serve::stopped(&mut stop) => return,
        }
        let a = app.clone();
        match tokio::task::spawn_blocking(move || a.send_messages()).await {
            Ok(Ok(_)) => {}
            Ok(Err(e)) => tracing::error!(error = %format!("{e:#}"), "cannot send messages"),
            Err(e) => tracing::error!(error = %e, "sending messages failed"),
        }
    }
}

/// Compares events with the rules of organizations.
async fn watch_events(app: Arc<App>, mut stop: watch::Receiver<bool>) {
    let mut seen = events::check::Seen::default();
    loop {
        let a = app.clone();
        let done = tokio::task::spawn_blocking(move || {
            if let Err(e) = a.check_events(&mut seen) {
                tracing::error!(error = %format!("{e:#}"), "cannot check the events");
            }
            seen
        });
        seen = match done.await {
            Ok(s) => s,
            Err(e) => {
                tracing::error!(error = %e, "checking the events failed");
                events::check::Seen::default()
            }
        };
        tokio::select! {
            () = tokio::time::sleep(app.config.reload_interval) => {}
            () = serve::stopped(&mut stop) => return,
        }
    }
}

fn service(app: &Arc<App>) -> axum::Router {
    routes::router(app)
        .layer(from_fn_with_state(app.clone(), auth::cors))
        .layer(from_fn_with_state(app.clone(), envelope))
        .with_state(app.clone())
}

/// The outermost layer: request id, deadline, security headers, access log.
///
/// The log has the route template instead of the path and no query and no
/// address, because tile paths and search queries tell where somebody is.
async fn envelope(State(app): State<Arc<App>>, req: Request, next: Next) -> Response {
    let start = Instant::now();
    let method = req.method().clone();
    let route = req
        .extensions()
        .get::<MatchedPath>()
        .map_or("other".to_owned(), |m| m.as_str().to_owned());
    let id = crypto::hex(&crypto::random::<8>());
    let api = req.uri().path().starts_with("/api/");
    let frame = (req.uri().path() == api::embed::PAGE)
        .then(|| app.frames.policy())
        .flatten();
    let limits = &app.config.limits;
    let long = [
        "/api/v1/sources/test",
        "/api/v1/sources/import",
        "/api/v1/sources/{id}/export",
    ];
    let limit = if route.starts_with("/api/v1/data/") || long.contains(&&route[..]) {
        limits.data_timeout
    } else {
        limits.request_timeout
    };
    let mut r = match tokio::time::timeout(limit, next.run(req)).await {
        Ok(r) => r,
        Err(_) => ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "timeout",
            "the request took too long",
        )
        .retry(5)
        .into_response(),
    };
    security_headers(&app.config, &mut r, api);
    if let Some(csp) = frame {
        // The policy names the sites; the older header knows only "nobody".
        r.headers_mut().remove("x-frame-options");
        r.headers_mut().insert("content-security-policy", csp);
    }
    if let Ok(v) = HeaderValue::from_str(&id) {
        r.headers_mut().insert("x-request-id", v);
    }
    let took = start.elapsed();
    let status = r.status().as_u16();
    app.metrics.record(&method, &route, status, took);
    tracing::info!(
        target: "maps_server::access",
        id, %method, route, status, ms = took.as_secs_f64() * 1e3,
    );
    r
}

/// The map engine is WebAssembly and may use blob workers; nothing else is
/// allowed beyond the server's own files.
const CSP: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; \
    style-src 'self'; style-src-attr 'unsafe-inline'; img-src 'self' data: blob:; \
    font-src 'self'; connect-src 'self'; worker-src 'self' blob:; object-src 'none'; \
    base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

fn security_headers(config: &Config, r: &mut Response, api: bool) {
    let h = r.headers_mut();
    let mut set = |name: &'static str, value: &'static str| {
        h.insert(name, HeaderValue::from_static(value));
    };
    set("x-content-type-options", "nosniff");
    set("referrer-policy", "same-origin");
    set("cross-origin-resource-policy", "same-origin");
    set("cross-origin-opener-policy", "same-origin");
    set("x-frame-options", "DENY");
    set(
        "permissions-policy",
        "geolocation=(self), camera=(), microphone=(self), payment=(), usb=()",
    );
    set(
        "content-security-policy",
        if api {
            "default-src 'none'; frame-ancestors 'none'"
        } else {
            CSP
        },
    );
    if config.https() {
        set("strict-transport-security", "max-age=31536000");
    }
    // Whatever does not say otherwise must not be stored anywhere.
    h.entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
}

#[cfg(test)]
mod tests;
