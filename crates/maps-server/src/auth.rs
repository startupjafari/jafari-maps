//! Who is asking, and may they: sessions, API keys, roles, CSRF, limits.
//! [`guard`] wraps every route, so access is declared in one table
//! ([`crate::routes`]) and cannot be forgotten in a handler.

use crate::App;
use crate::crypto::token_hash;
use crate::error::{ApiError, ApiResult};
use crate::net::{Client, OriginCheck, client_ip, ip_bucket, normalize_origin};
use crate::store::{Account, ActorKind, ApiKey, AuditEvent, Reader, Role, Scope, now};
use axum::extract::{MatchedPath, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The address of the TCP peer, set by the listener.
#[derive(Clone, Copy)]
pub struct Peer(pub SocketAddr);

/// The client address after trusted proxies.
#[derive(Clone, Copy)]
pub struct Ip(pub IpAddr);

/// What a route requires.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// Anybody: health, the sign-in itself, the web files.
    Open,
    /// Map data: anybody when `public_access` is on, else a session or a key.
    /// `heavy` also counts against the limit for expensive requests.
    Map { scope: Option<Scope>, heavy: bool },
    /// A signed-in user with at least this role; never a key.
    User(Role),
    /// A user with the role or a key with the scope.
    Org { role: Role, scope: Scope },
    /// An administrator of the first organization: map data is common to all.
    /// `change` also needs [`crate::Config::manage_data`].
    Data { role: Role, change: bool },
}

/// The verified identity, in the request extensions.
#[derive(Clone)]
pub enum Principal {
    Anonymous,
    User {
        account: Arc<Account>,
        session: [u8; 32],
    },
    Key(Arc<ApiKey>),
}

impl Principal {
    pub fn org(&self) -> ApiResult<&str> {
        match self {
            Self::Anonymous => Err(ApiError::unauthorized()),
            Self::User { account, .. } => Ok(&account.org.id),
            Self::Key(k) => Ok(&k.org),
        }
    }

    pub fn account(&self) -> ApiResult<&Account> {
        match self {
            Self::User { account, .. } => Ok(account),
            _ => Err(ApiError::unauthorized()),
        }
    }

    /// The account and the hash of the session token.
    pub fn session(&self) -> ApiResult<(&Account, &[u8; 32])> {
        match self {
            Self::User { account, session } => Ok((account, session)),
            _ => Err(ApiError::unauthorized()),
        }
    }

    /// As whom this principal looks at layers. A key stands for the lowest
    /// role that may do what its scopes allow, and is nobody by name.
    pub fn reader(&self) -> Reader {
        match self {
            Self::User { account, .. } => Reader {
                role: account.user.role,
                user: Some(account.user.id.clone()),
            },
            Self::Key(k) if k.scopes.contains(&Scope::LayersWrite) => Reader {
                role: Role::Editor,
                user: None,
            },
            _ => Reader {
                role: Role::Viewer,
                user: None,
            },
        }
    }

    /// An audit event by this principal in its organization.
    pub fn event(&self, action: &'static str, ip: Ip) -> AuditEvent {
        let mut e = AuditEvent::system(action);
        e.ip = Some(ip.0.to_string());
        match self {
            Self::Anonymous => e.actor = ActorKind::Anonymous,
            Self::User { account, .. } => {
                e.actor = ActorKind::User;
                e.org = Some(account.org.id.clone());
                e.actor_id = Some(account.user.id.clone());
                e.actor_name = Some(account.user.login.clone());
            }
            Self::Key(k) => {
                e.actor = ActorKind::Key;
                e.org = Some(k.org.clone());
                e.actor_id = Some(k.id.clone());
                e.actor_name = Some(k.name.clone());
            }
        }
        e
    }
}

/// Recently verified credentials, so that a burst of tile requests does not
/// become a burst of database reads. Everything is forgotten when users, keys
/// or sessions change here; changes made by another process (the command
/// line) are seen after [`CACHE_TTL`].
#[derive(Default)]
pub struct AuthCache(Mutex<CacheState>);

#[derive(Default)]
struct CacheState {
    generation: u64,
    found: HashMap<[u8; 32], (Instant, Principal)>,
    origins: Option<(Instant, Arc<Vec<String>>)>,
}

const CACHE_TTL: Duration = Duration::from_secs(10);
const CACHE_MAX: usize = 10_000;

impl AuthCache {
    fn state(&self) -> std::sync::MutexGuard<'_, CacheState> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn clear(&self) {
        let mut s = self.state();
        s.generation += 1;
        s.found.clear();
        s.origins = None;
    }

    fn get(&self, hash: &[u8; 32]) -> Result<Principal, u64> {
        let s = self.state();
        match s.found.get(hash) {
            Some((t, p)) if t.elapsed() < CACHE_TTL => Ok(p.clone()),
            _ => Err(s.generation),
        }
    }

    /// Ignored when something changed since the lookup began. False when another
    /// request with the same token has been first.
    fn put(&self, generation: u64, hash: [u8; 32], p: &Principal) -> bool {
        let mut s = self.state();
        let known = matches!(s.found.get(&hash), Some((t, _)) if t.elapsed() < CACHE_TTL);
        if s.generation == generation {
            if s.found.len() >= CACHE_MAX {
                s.found.clear();
            }
            s.found.insert(hash, (Instant::now(), p.clone()));
        }
        !known
    }
}

impl App {
    /// Runs a database call off the async threads.
    pub async fn db<T: Send + 'static>(
        &self,
        f: impl FnOnce(&dyn crate::store::Store) -> crate::store::Result<T> + Send + 'static,
    ) -> ApiResult<T> {
        let store = self.store.clone();
        tokio::task::spawn_blocking(move || f(&*store))
            .await
            .map_err(ApiError::internal)?
            .map_err(ApiError::from)
    }

    /// [`App::db`] for a change of users, keys or sessions.
    pub async fn db_auth<T: Send + 'static>(
        &self,
        f: impl FnOnce(&dyn crate::store::Store) -> crate::store::Result<T> + Send + 'static,
    ) -> ApiResult<T> {
        let out = self.db(f).await;
        self.cache.clear();
        out
    }

    /// Origins of all valid keys, for CORS.
    async fn key_origins(&self) -> ApiResult<Arc<Vec<String>>> {
        let generation = {
            let s = self.cache.state();
            if let Some((t, o)) = &s.origins
                && t.elapsed() < CACHE_TTL
            {
                return Ok(o.clone());
            }
            s.generation
        };
        let list = Arc::new(self.db(|s| s.key_origins(now())).await?);
        let mut s = self.cache.state();
        if s.generation == generation {
            s.origins = Some((Instant::now(), list.clone()));
        }
        Ok(list)
    }

    pub fn session_cookie_name(&self) -> &'static str {
        // The prefix makes browsers refuse the cookie from a subdomain or
        // over plain HTTP.
        if self.config.https() {
            "__Host-jmaps_session"
        } else {
            "jmaps_session"
        }
    }

    pub fn device_cookie_name(&self) -> &'static str {
        if self.config.https() {
            "__Host-jmaps_device"
        } else {
            "jmaps_device"
        }
    }

    /// `Set-Cookie` for this server; `max_age` 0 deletes.
    pub fn cookie(&self, name: &str, value: &str, max_age: i64) -> HeaderValue {
        let secure = if self.config.https() { "; Secure" } else { "" };
        HeaderValue::from_str(&format!(
            "{name}={value}; Path=/; Max-Age={max_age}; HttpOnly; SameSite=Strict{secure}"
        ))
        .unwrap_or(HeaderValue::from_static(""))
    }
}

pub fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|c| c.trim().split_once('='))
        .find(|(n, _)| *n == name)
        .map(|(_, v)| v)
}

enum Credential<'a> {
    Key(&'a str),
    Session(&'a str),
}

fn credential<'a>(app: &App, headers: &'a HeaderMap) -> ApiResult<Option<Credential<'a>>> {
    if let Some(v) = headers.get(header::AUTHORIZATION) {
        let token = v
            .to_str()
            .ok()
            .and_then(|v| v.split_once(' '))
            .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
            .map(|(_, t)| t.trim())
            .filter(|t| t.starts_with("jmk_"))
            .ok_or_else(ApiError::unauthorized)?;
        return Ok(Some(Credential::Key(token)));
    }
    Ok(cookie(headers, app.session_cookie_name()).map(Credential::Session))
}

/// `Ok(Anonymous)` without credentials or with a stale session: a visitor
/// whose session ended still sees a public map. A bad key is an error.
async fn identify(app: &App, headers: &HeaderMap, ip: IpAddr) -> ApiResult<Principal> {
    let Some(cred) = credential(app, headers)? else {
        return Ok(Principal::Anonymous);
    };
    let (is_key, token) = match cred {
        Credential::Key(t) => (true, t),
        Credential::Session(t) => (false, t),
    };
    let hash = token_hash(token);
    let generation = match app.cache.get(&hash) {
        Ok(p) => return Ok(p),
        Err(g) => g,
    };
    // Guessing tokens is hopeless, but each try costs a database read.
    let bad = Client::IpBadAuth(ip_bucket(ip));
    app.limiter
        .peek(bad.clone(), BAD_AUTH_PER_MIN)
        .map_err(|s| limited(app, s))?;
    let found = if is_key {
        app.db(move |s| s.key_by_hash(&hash))
            .await?
            .map(|k| Principal::Key(Arc::new(k)))
    } else {
        app.db(move |s| s.session_account(&hash, now()))
            .await?
            .map(|a| Principal::User {
                account: Arc::new(a),
                session: hash,
            })
    };
    match found {
        Some(p) => {
            app.cache.put(generation, hash, &p);
            Ok(p)
        }
        None if is_key => {
            let _ = app.limiter.take(bad, BAD_AUTH_PER_MIN);
            Err(ApiError::unauthorized())
        }
        // A browser sends the cookie of an ended session with everything it asks
        // for, hundreds of tiles at once. That is one bad token, not hundreds.
        None => {
            if app.cache.put(generation, hash, &Principal::Anonymous) {
                let _ = app.limiter.take(bad, BAD_AUTH_PER_MIN);
            }
            Ok(Principal::Anonymous)
        }
    }
}

/// Pays for work whose size is known only when it is done: a request for a few
/// objects is as good as free, however many there are, and one that reads half
/// a million of them is not. Counted apart from the search, so that a map full
/// of layers does not stop it.
pub struct Toll(Client, u32);

impl App {
    pub fn toll(&self, p: &Principal, ip: IpAddr) -> Toll {
        let l = &self.config.limits;
        match p {
            Principal::Anonymous => Toll(Client::IpWork(ip_bucket(ip)), l.ip_heavy_per_min),
            Principal::User { account, .. } => {
                let id = account.user.id.clone();
                Toll(Client::UserWork(id), l.user_heavy_per_min)
            }
            Principal::Key(k) => Toll(Client::KeyWork(k.id.clone()), k.rate_per_min),
        }
    }
}

impl Toll {
    /// Whether what was done before is paid for.
    pub fn open(&self, app: &App) -> ApiResult<()> {
        let r = app.limiter.owes_nothing(self.0.clone(), self.1);
        r.map_err(|s| limited(app, s))
    }

    /// `n` is in heavy requests.
    pub fn pay(&self, app: &App, n: f64) {
        app.limiter.charge(self.0.clone(), self.1, n);
    }

    /// For objects read from a source: 100 000 are one heavy request.
    pub fn pay_objects(&self, app: &App, n: u64) {
        self.pay(app, n as f64 / 100_000.0);
    }
}

const BAD_AUTH_PER_MIN: u32 = 120;

fn limited(app: &App, seconds: u64) -> ApiError {
    app.metrics.rate_limited.fetch_add(1, Relaxed);
    ApiError::rate_limited(seconds)
}

fn check_limits(app: &App, p: &Principal, ip: IpAddr, access: Access) -> ApiResult<()> {
    let l = &app.config.limits;
    let heavy = matches!(access, Access::Map { heavy: true, .. });
    let tile = matches!(
        access,
        Access::Map {
            scope: Some(Scope::Tiles),
            heavy: false
        }
    );
    let ip = ip_bucket(ip);
    let take = |c, n| app.limiter.take(c, n).map_err(|s| limited(app, s));
    match p {
        Principal::Anonymous if tile => take(Client::IpTiles(ip), l.ip_tiles_per_min)?,
        Principal::User { account, .. } if tile => {
            let id = account.user.id.clone();
            take(Client::UserTiles(id), l.user_tiles_per_min)?;
        }
        Principal::Anonymous => {
            take(Client::Ip(ip), l.ip_per_min)?;
            if heavy {
                take(Client::IpHeavy(ip), l.ip_heavy_per_min)?;
            }
        }
        Principal::User { account, .. } => {
            let id = &account.user.id;
            take(Client::User(id.clone()), l.user_per_min)?;
            if heavy {
                take(Client::UserHeavy(id.clone()), l.user_heavy_per_min)?;
            }
        }
        Principal::Key(k) => take(Client::Key(k.id.clone()), k.rate_per_min)?,
    }
    Ok(())
}

fn check_key(app: &App, k: &ApiKey, headers: &HeaderMap, scope: Option<Scope>) -> ApiResult<()> {
    if k.expired(now()) {
        return Err(ApiError::unauthorized());
    }
    if scope.is_some_and(|s| !k.scopes.contains(&s)) {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "scope_missing",
            "the key does not have the required scope",
        ));
    }
    let own_page = app.origins.check(headers) == OriginCheck::Same;
    let origin = headers.get(header::ORIGIN);
    let ok = if k.allowed_origins.is_empty() {
        origin.is_none() || own_page
    } else {
        own_page
            || origin
                .and_then(|o| o.to_str().ok())
                .is_some_and(|o| origin_allowed(&k.allowed_origins, o))
    };
    if !ok {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "origin_not_allowed",
            "the key is not allowed for this origin",
        ));
    }
    Ok(())
}

fn origin_allowed(allowed: &[String], origin: &str) -> bool {
    let origin = normalize_origin(origin);
    allowed
        .iter()
        .any(|a| a == "*" || Some(a.as_str()) == origin.as_deref())
}

fn unsafe_method(m: &Method) -> bool {
    !matches!(*m, Method::GET | Method::HEAD | Method::OPTIONS)
}

async fn authorize(app: &App, req: &Parts, ip: IpAddr, access: Access) -> ApiResult<Principal> {
    let headers = &req.headers;
    if access == Access::Open {
        // The sign-in itself must not be started by another site either.
        if unsafe_method(&req.method) && app.origins.check(headers) == OriginCheck::Foreign {
            return Err(csrf());
        }
        check_limits(app, &Principal::Anonymous, ip, access)?;
        return Ok(Principal::Anonymous);
    }
    let p = match identify(app, headers, ip).await {
        Ok(p) => p,
        Err(e) => {
            check_limits(app, &Principal::Anonymous, ip, access)?;
            return Err(e);
        }
    };
    // SameSite=Strict already stops other sites; the origin check also stops
    // sibling subdomains and old browsers.
    if unsafe_method(&req.method)
        && matches!(p, Principal::User { .. })
        && app.origins.check(headers) != OriginCheck::Same
    {
        return Err(csrf());
    }
    check_limits(app, &p, ip, access)?;
    match (access, &p) {
        (Access::Open, _) => {}
        (Access::Map { .. }, Principal::Anonymous) if app.config.public_access => {}
        (Access::Map { .. }, Principal::User { .. }) => {}
        (Access::Map { scope, .. }, Principal::Key(k)) => check_key(app, k, headers, scope)?,
        (Access::User(role) | Access::Org { role, .. }, Principal::User { account, .. }) => {
            if account.user.role < role {
                return Err(ApiError::forbidden());
            }
        }
        (Access::Org { scope, .. }, Principal::Key(k)) => check_key(app, k, headers, Some(scope))?,
        (Access::Data { role, change }, Principal::User { account, .. }) => {
            if account.user.role < role {
                return Err(ApiError::forbidden());
            }
            if !account.first_org || (change && !app.config.manage_data) {
                return Err(ApiError::new(
                    StatusCode::FORBIDDEN,
                    "data_locked",
                    "map data is managed by the first organization, when the server allows it",
                ));
            }
        }
        (Access::User(_) | Access::Data { .. }, Principal::Key(_)) => {
            return Err(ApiError::forbidden());
        }
        (_, Principal::Anonymous) => return Err(ApiError::unauthorized()),
    }
    Ok(p)
}

fn csrf() -> ApiError {
    ApiError::new(
        StatusCode::FORBIDDEN,
        "csrf",
        "the request does not come from a page of this server",
    )
}

/// Middleware of every API route.
pub async fn guard(
    State((app, access)): State<(Arc<App>, Access)>,
    req: Request,
    next: Next,
) -> Response {
    // The parts can be shared between threads, a body cannot.
    let (mut req, body) = req.into_parts();
    let ip = req.extensions.get::<Ip>().copied();
    let Some(ip) = ip else {
        return ApiError::internal("the client address is unknown").into_response();
    };
    let allowed = async {
        let p = authorize(&app, &req, ip.0, access).await?;
        if let Some(path) = req.extensions.get::<MatchedPath>() {
            app.check_skill(&p, path.as_str()).await?;
        }
        Ok::<_, ApiError>(p)
    };
    match allowed.await {
        Ok(p) => {
            req.extensions.insert(p);
            next.run(Request::from_parts(req, body)).await
        }
        Err(e) => e.into_response(),
    }
}

/// Outer middleware: finds the client address, answers preflights and adds
/// the CORS headers for origins that some key allows. Cookies never work
/// across origins: `Access-Control-Allow-Credentials` is never sent.
pub async fn cors(State(app): State<Arc<App>>, mut req: Request, next: Next) -> Response {
    let peer = req
        .extensions()
        .get::<Peer>()
        .map_or(IpAddr::from([0, 0, 0, 0]), |p| p.0.ip());
    let ip = client_ip(peer, req.headers(), &app.config.trusted_proxies);
    req.extensions_mut().insert(Ip(ip));

    let origin = req.headers().get(header::ORIGIN).cloned();
    let preflight = req.method() == Method::OPTIONS
        && req
            .headers()
            .contains_key(header::ACCESS_CONTROL_REQUEST_METHOD);
    let allowed = match origin.as_ref().and_then(|o| o.to_str().ok()) {
        Some(o) if req.uri().path().starts_with("/api/") => app
            .key_origins()
            .await
            .is_ok_and(|list| origin_allowed(&list, o)),
        _ => false,
    };
    let mut r = if preflight {
        // Preflights skip the guard, so they are counted here.
        let bucket = Client::Ip(ip_bucket(ip));
        match app.limiter.take(bucket, app.config.limits.ip_per_min) {
            Ok(()) => StatusCode::NO_CONTENT.into_response(),
            Err(s) => limited(&app, s).into_response(),
        }
    } else {
        next.run(req).await
    };
    let h = r.headers_mut();
    if allowed && let Some(o) = origin {
        h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, o);
        h.insert(
            header::ACCESS_CONTROL_EXPOSE_HEADERS,
            HeaderValue::from_static("etag, retry-after, x-picture-day, x-request-id"),
        );
        if preflight {
            h.insert(
                header::ACCESS_CONTROL_ALLOW_METHODS,
                HeaderValue::from_static("GET, POST, PUT, PATCH, DELETE"),
            );
            h.insert(
                header::ACCESS_CONTROL_ALLOW_HEADERS,
                HeaderValue::from_static("authorization, content-type, if-none-match"),
            );
            h.insert(
                header::ACCESS_CONTROL_MAX_AGE,
                HeaderValue::from_static("600"),
            );
        }
    }
    // Always: a cached answer without the CORS header must not be reused for
    // an origin that needs it.
    h.append(header::VARY, HeaderValue::from_static("Origin"));
    r
}
