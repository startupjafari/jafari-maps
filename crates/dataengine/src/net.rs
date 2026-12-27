//! The only place where requests leave the program, see the contract, part 5.

mod address;
mod dial;
mod listen;
mod transport;
mod trust;

use crate::time;
use address::Url;
use std::collections::HashMap;
use std::fmt;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::IpAddr;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use transport::{Checked, Lookup, Watch, Zone};
use ureq::http::Response;
use ureq::unversioned::transport::{
    ConnectProxyConnector, Connector, RustlsConnector, TcpConnector,
};
use ureq::{Agent, Body};
use zeroize::Zeroizing;

pub use dial::Secure;
pub(crate) use transport::{Cancelling, cancelled};
pub use trust::Ca;

#[derive(Clone, Debug, Default)]
pub struct Policy {
    /// No connection is opened to anything outside `internal`.
    pub air_gapped: bool,
    /// Networks of the organization: address and prefix length.
    pub internal: Vec<(IpAddr, u8)>,
    /// Certificate authority of the organization. It vouches only for
    /// addresses in `internal`, never for servers of the Internet.
    pub ca: Option<Ca>,
    /// `http://host:port` of the agreed gateway.
    pub gateway: Option<String>,
    /// Goes to `User-Agent` for sources that ask for it.
    pub contact: Option<String>,
}

/// No variant carries an address: it may contain a key.
#[derive(Debug, thiserror::Error)]
pub enum NetError {
    #[error("not a valid address")]
    BadAddress,
    #[error("not a valid header")]
    BadHeader,
    #[error("this address may not be used")]
    AddressForbidden,
    #[error("the installation is air-gapped")]
    AirGapped,
    #[error("the name cannot be resolved")]
    NameNotFound,
    #[error("the server answered {0}")]
    Http(u16),
    /// 429 or 503 with `Retry-After`: ask again not earlier than after that.
    #[error("the server answered {status} and wants a pause of {} s", .after.as_secs())]
    RetryLater { status: u16, after: Duration },
    #[error("the answer is larger than allowed")]
    TooLarge,
    #[error("no answer in time")]
    Timeout,
    #[error("cannot connect")]
    Connect,
    #[error("no trusted encrypted connection")]
    Tls,
    #[error("the certificate of the server is not of a trusted authority")]
    CertificateUntrusted,
    #[error("the certificate of the server has expired or is not valid yet")]
    CertificateExpired,
    #[error("the certificate is of a server with another name")]
    CertificateName,
    #[error("a wrong redirect")]
    Redirect,
    #[error("the answer is damaged or was cut")]
    Damaged,
    #[error("cancelled")]
    Cancelled,
    #[error("cannot write the file: {0}")]
    File(std::io::Error),
}

impl NetError {
    /// Stable code for the journal and the API.
    pub fn code(&self) -> String {
        match self {
            Self::BadAddress => "bad_address",
            Self::BadHeader => "bad_header",
            Self::AddressForbidden => "address_forbidden",
            Self::AirGapped => "air_gapped",
            Self::NameNotFound => "name_not_found",
            Self::Http(s) | Self::RetryLater { status: s, .. } => return format!("http_{s}"),
            Self::TooLarge => "too_large",
            Self::Timeout => "timeout",
            Self::Connect => "connect",
            Self::Tls => "tls",
            Self::CertificateUntrusted => "certificate_untrusted",
            Self::CertificateExpired => "certificate_expired",
            Self::CertificateName => "certificate_name",
            Self::Redirect => "bad_redirect",
            Self::Damaged => "damaged_answer",
            Self::Cancelled => "cancelled",
            Self::File(_) => "file",
        }
        .into()
    }
}

/// One request: `Get { url, ..Get::default() }`.
#[derive(Clone, Default)]
pub struct Get {
    pub url: String,
    /// Like the key, sent only to the server of `url`, not after a redirect
    /// to another one.
    pub headers: Vec<(String, String)>,
    /// Name of a header and the key in it.
    pub key: Option<(String, Zeroizing<String>)>,
    /// The address has to be in the networks of the organization.
    pub internal: bool,
    /// Adds the contact of the owner to `User-Agent`.
    pub contact: bool,
    /// Limit before and after decompression; 0 is 100 MB.
    pub max_bytes: u64,
    /// From an earlier [`Reply`]: makes the request conditional.
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    /// Only these bytes, the last one included. A server that sends the whole
    /// file instead is [`NetError::Damaged`].
    pub range: Option<(u64, u64)>,
    /// For everything together, with redirects and repeats; `None` is a minute.
    pub timeout: Option<Duration>,
    pub cancel: Option<Arc<AtomicBool>>,
    /// Not repeated after a failure: the source counts requests.
    pub once: bool,
    /// JSON to be sent with `POST` instead of a `GET`; not after a redirect.
    pub json: Option<Vec<u8>>,
    /// The same with a content type of its own.
    pub form: Option<(String, Vec<u8>)>,
    /// Not a request: the address is listened to. Headers and a key do not go
    /// with it.
    pub listen: Option<Listen>,
}

/// What a broker of MQTT is asked for, and for how long.
#[derive(Clone, Debug)]
pub struct Listen {
    pub topic: String,
    pub time: Duration,
}

impl fmt::Debug for Get {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Get")
            .field("internal", &self.internal)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Reply {
    /// 200..=299 or 304, the rest is an error.
    pub status: u16,
    pub not_modified: bool,
    /// Decompressed; empty for 304.
    pub bytes: Vec<u8>,
    /// Before decompression.
    pub transferred: u64,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    /// Lower case, without parameters.
    pub content_type: Option<String>,
}

impl fmt::Debug for Reply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Reply")
            .field("status", &self.status)
            .field("bytes", &self.bytes.len())
            .finish_non_exhaustive()
    }
}

const DEFAULT_MAX: u64 = 100_000_000;
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);
const REDIRECTS: usize = 3;
/// Repeats of a request, and of a download without any new data.
const REPEATS: u32 = 3;
/// A longer `Retry-After` is left to the schedule of the caller.
const LONGEST_WAIT: Duration = Duration::from_secs(20);

/// Numbers that tests make smaller.
#[derive(Clone, Copy)]
struct Pace {
    connect: Duration,
    stall: Duration,
    pause: Duration,
    /// A download slower than [`SLOWEST`] bytes in this time is broken.
    window: Duration,
}

const SLOWEST: u64 = 64_000;

impl Default for Pace {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(15),
            stall: Duration::from_secs(30),
            pause: Duration::from_secs(1),
            window: Duration::from_secs(60),
        }
    }
}

/// Load of one server.
struct Load {
    active: u32,
    /// Requests that may start at once; refilled with time.
    tokens: f64,
    updated: Instant,
    /// From `Retry-After`: the status and the end of the pause.
    closed: Option<(u16, Instant)>,
}

const PARALLEL: u32 = 2;
const PER_SECOND: f64 = 5.0;
const BURST: f64 = 10.0;

struct Inner {
    policy: Policy,
    pace: Pace,
    /// `None` if the address of the gateway is wrong: nothing goes around it.
    public: Option<Agent>,
    internal: Agent,
    lookup: Lookup,
    hosts: Mutex<HashMap<String, Load>>,
}

/// Cheap to clone; clones share connections and the limits of servers.
///
/// With a gateway, requests to the Internet go through it as `CONNECT`, and it
/// is the gateway that resolves names. Checked here in that case: `https`, the
/// port, addresses written as numbers, names that are never public, every
/// redirect, and the certificate of the source (TLS goes through the gateway
/// untouched). Not checked: which address the gateway connects to; it has to
/// refuse private networks itself. Internal sources never use the gateway.
#[derive(Clone)]
pub struct Client {
    inner: Arc<Inner>,
}

impl Client {
    pub fn new(policy: Policy) -> Self {
        Self::build(policy, Pace::default(), transport::system_lookup())
    }

    fn build(policy: Policy, pace: Pace, lookup: Lookup) -> Self {
        let agent = |zone: Zone, proxy: Option<ureq::Proxy>| {
            let resolver = Checked {
                zone,
                nets: policy.internal.clone(),
                lookup: lookup.clone(),
            };
            let ca = policy.ca.as_ref().filter(|_| zone == Zone::Internal);
            make_agent(resolver, proxy, ca, pace)
        };
        let public = match policy.gateway.as_deref().filter(|_| !policy.air_gapped) {
            None => Some(agent(Zone::Public, None)),
            Some(g) => ureq::Proxy::new(g)
                .ok()
                .filter(|p| {
                    use ureq::ProxyProtocol::{Http, Https};
                    matches!(p.protocol(), Http | Https)
                })
                .map(|p| agent(Zone::Gateway, Some(p))),
        };
        let internal = agent(Zone::Internal, None);
        Self {
            inner: Arc::new(Inner {
                policy,
                pace,
                public,
                internal,
                lookup,
                hosts: Mutex::default(),
            }),
        }
    }

    pub fn get(&self, get: &Get) -> Result<Reply, NetError> {
        let _flag = Cancelling::new(get.cancel.clone());
        let end = Instant::now() + get.timeout.unwrap_or(DEFAULT_TIMEOUT);
        let max = limit(get);
        if let Some(l) = &get.listen {
            return self.listen(get, l, max, end);
        }
        let mut tries = 0;
        loop {
            let result = self
                .send(get, None, Some(end))
                .and_then(|r| match get.range {
                    Some(part) if !is_part(&r, part) => Err(NetError::Damaged.into()),
                    _ => read_reply(r, max),
                });
            match result {
                Err(e) if e.repeat && !get.once && tries < REPEATS => {
                    let wait = self.inner.pace.pause * 2u32.pow(tries);
                    tries += 1;
                    pause(e.after.unwrap_or(wait), Some(end))?;
                }
                other => return other.map_err(|e| e.error),
            }
        }
    }

    /// Continues the file at `offset` and returns its whole length.
    pub fn download(
        &self,
        url: &str,
        internal: bool,
        file: &mut File,
        offset: u64,
        max: u64,
    ) -> Result<u64, NetError> {
        let get = Get {
            url: url.into(),
            internal,
            max_bytes: max,
            ..Get::default()
        };
        self.download_with(&get, file, offset, &mut |_| {})
    }

    /// The same with headers, a flag to cancel and progress: bytes of the
    /// file so far. Without `timeout` only a stalled connection ends it. The
    /// file is continued only if it is still the one with `etag`; without an
    /// `etag` the caller has to compare a checksum.
    pub fn download_with(
        &self,
        get: &Get,
        file: &mut File,
        offset: u64,
        progress: &mut dyn FnMut(u64),
    ) -> Result<u64, NetError> {
        let _flag = Cancelling::new(get.cancel.clone());
        let end = get.timeout.map(|t| Instant::now() + t);
        let length = file.metadata().map_err(NetError::File)?.len();
        let mut part = Part {
            at: offset.min(length),
            etag: get.etag.clone(),
            max: limit(get),
            restarts: 0,
            window: self.inner.pace.window,
        };
        let mut tries = 0;
        loop {
            let before = part.at;
            let e = match self
                .send(get, Some((part.at, part.etag.as_deref())), end)
                .and_then(|r| part.receive(r, file, progress))
            {
                Ok(Some(total)) => return Ok(total),
                Ok(None) => continue, // from the beginning, a limited number of times
                Err(e) => e,
            };
            if part.at > before {
                tries = 0;
            }
            if !e.repeat || tries >= REPEATS {
                return Err(e.error);
            }
            let wait = self.inner.pace.pause * 2u32.pow(tries);
            tries += 1;
            pause(e.after.unwrap_or(wait), end)?;
        }
    }

    /// One exchange with its redirects. `range` is for downloads: the offset
    /// and the tag of the file there.
    fn send(
        &self,
        get: &Get,
        range: Option<(u64, Option<&str>)>,
        end: Option<Instant>,
    ) -> Result<Exchange, Failure> {
        let first = Url::parse(&get.url)?;
        let mut url = first.clone();
        for _ in 0..=REDIRECTS {
            let agent = self.permit(&url, get.internal)?;
            let slot = self.enter(&url, get.internal, end)?;
            let left = end.map(|e| e.saturating_duration_since(Instant::now()));
            let mut headers = vec![("user-agent", self.user_agent(get.contact))];
            // Whoever a redirect leads to does not get the headers: the key
            // may be in any of them.
            if url.same_server(&first) {
                for (k, v) in &get.headers {
                    header_ok(k, v)?;
                    headers.retain(|(name, _)| !name.eq_ignore_ascii_case(k));
                    headers.push((k, v.clone()));
                }
                if let Some((k, v)) = &get.key {
                    header_ok(k, v)?;
                    // The request keeps a copy; it is short-lived.
                    headers.push((k, v.to_string()));
                }
            }
            match range {
                None if get.range.is_some() => {
                    let (from, to) = get.range.unwrap_or_default();
                    headers.push(("accept-encoding", "identity".into()));
                    headers.push(("range", format!("bytes={from}-{to}")));
                }
                None => {
                    headers.push(("accept-encoding", "gzip".into()));
                    let condition = [
                        ("if-none-match", &get.etag),
                        ("if-modified-since", &get.last_modified),
                    ];
                    for (k, v) in condition {
                        if let Some(v) = v.as_ref().filter(|v| header_ok(k, v).is_ok()) {
                            headers.push((k, v.clone()));
                        }
                    }
                }
                Some((at, etag)) => {
                    headers.push(("accept-encoding", "identity".into()));
                    if at > 0 {
                        headers.push(("range", format!("bytes={at}-")));
                        // A weak tag cannot vouch for bytes.
                        if let Some(t) = etag.filter(|t| t.starts_with('"')) {
                            headers.push(("if-range", t.into()));
                        }
                    }
                }
            }
            let body = match (&get.json, &get.form) {
                (Some(json), _) => Some(("application/json", json)),
                (None, Some((kind, form))) => Some((kind.as_str(), form)),
                (None, None) => None,
            };
            let response = match body {
                None => {
                    let r = agent.get(url.text()).config().timeout_global(left);
                    headers
                        .iter()
                        .fold(r.build(), |r, (k, v)| r.header(*k, v))
                        .call()
                }
                Some((kind, body)) => {
                    let r = agent.post(url.text()).config().timeout_global(left);
                    headers
                        .iter()
                        .fold(r.build(), |r, (k, v)| r.header(*k, v))
                        .header("content-type", kind)
                        .send(&body[..])
                }
            }
            .map_err(|e| failure(&e))?;
            let status = response.status().as_u16();
            match status {
                200..=299 | 304 => {
                    return Ok(Exchange {
                        response,
                        _slot: slot,
                    });
                }
                301 | 302 | 303 | 307 | 308 if body.is_none() => {
                    let to = header(&response, "location").ok_or(NetError::Redirect)?;
                    url = url.join(&to).map_err(|_| NetError::Redirect)?;
                }
                416 if range.is_some() => {
                    return Ok(Exchange {
                        response,
                        _slot: slot,
                    });
                }
                429 | 503 => return Err(self.closed(&url, status, &response, end)),
                500..=599 => return Err(Failure::repeat(NetError::Http(status))),
                _ => return Err(NetError::Http(status).into()),
            }
        }
        Err(NetError::Redirect.into())
    }

    /// The policy, before anything is resolved.
    fn permit(&self, url: &Url, internal: bool) -> Result<&Agent, NetError> {
        let policy = &self.inner.policy;
        if internal {
            address::check(url, true, &policy.internal)?;
            return Ok(&self.inner.internal);
        }
        if policy.air_gapped {
            return Err(NetError::AirGapped);
        }
        address::check(url, false, &[])?;
        self.inner.public.as_ref().ok_or(NetError::Connect)
    }

    fn user_agent(&self, contact: bool) -> String {
        let own = concat!("jafari-maps/", env!("CARGO_PKG_VERSION"));
        let contact = self.inner.policy.contact.as_deref().filter(|_| contact);
        match contact.map(str::trim).filter(|c| !c.is_empty()) {
            Some(c) if header_ok("user-agent", c).is_ok() => format!("{own} ({c})"),
            _ => own.into(),
        }
    }

    /// Waits until the server may be asked again.
    fn enter(&self, url: &Url, internal: bool, end: Option<Instant>) -> Result<Slot, NetError> {
        let name = url.host_text();
        // Machines of the organization are its own business.
        let more = if internal { 4 } else { 1 };
        let (burst, rate) = (BURST * f64::from(more), PER_SECOND * f64::from(more));
        loop {
            let now = Instant::now();
            let wait = {
                let mut hosts = self.inner.lock();
                if hosts.len() > 1000 {
                    hosts.retain(|_, l| l.active > 0 || l.closed.is_some_and(|(_, t)| t > now));
                }
                let l = hosts.entry(name.clone()).or_insert(Load {
                    active: 0,
                    tokens: burst,
                    updated: now,
                    closed: None,
                });
                let passed = now.saturating_duration_since(l.updated).as_secs_f64();
                l.tokens = (l.tokens + passed * rate).min(burst);
                l.updated = now;
                l.closed = l.closed.filter(|(_, until)| *until > now);
                if let Some((status, until)) = l.closed {
                    let after = until - now;
                    if after > LONGEST_WAIT || end.is_some_and(|e| until >= e) {
                        return Err(NetError::RetryLater { status, after });
                    }
                    after
                } else if l.active >= PARALLEL * more {
                    Duration::from_millis(20)
                } else if l.tokens < 1.0 {
                    Duration::from_secs_f64((1.0 - l.tokens) / rate)
                } else {
                    l.tokens -= 1.0;
                    l.active += 1;
                    return Ok(Slot {
                        inner: self.inner.clone(),
                        name,
                    });
                }
            };
            pause(wait, end)?;
        }
    }

    fn closed(&self, url: &Url, status: u16, r: &Response<Body>, end: Option<Instant>) -> Failure {
        let Some(after) = header(r, "retry-after").and_then(|v| retry_after(&v)) else {
            return Failure::repeat(NetError::Http(status));
        };
        let until = Instant::now() + after;
        if let Some(l) = self.inner.lock().get_mut(&url.host_text()) {
            l.closed = Some((status, until));
        }
        Failure {
            error: NetError::RetryLater { status, after },
            repeat: after <= LONGEST_WAIT && end.is_none_or(|e| until < e),
            after: Some(after),
        }
    }
}

impl Inner {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Load>> {
        self.hosts.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A running request to a server.
struct Slot {
    inner: Arc<Inner>,
    name: String,
}

impl Drop for Slot {
    fn drop(&mut self) {
        if let Some(l) = self.inner.lock().get_mut(&self.name) {
            l.active = l.active.saturating_sub(1);
        }
    }
}

struct Exchange {
    response: Response<Body>,
    _slot: Slot,
}

struct Failure {
    error: NetError,
    /// Another attempt may help.
    repeat: bool,
    after: Option<Duration>,
}

impl Failure {
    fn repeat(error: NetError) -> Self {
        Self {
            error,
            repeat: true,
            after: None,
        }
    }
}

impl From<NetError> for Failure {
    fn from(error: NetError) -> Self {
        Self {
            error,
            repeat: false,
            after: None,
        }
    }
}

#[allow(deprecated)]
fn make_agent(resolver: Checked, proxy: Option<ureq::Proxy>, ca: Option<&Ca>, pace: Pace) -> Agent {
    // The provider is the one the server uses.
    let tls = ureq::tls::TlsConfig::builder()
        .root_certs(ca.map_or(ureq::tls::RootCerts::PlatformVerifier, Ca::roots))
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .build();
    let config = Agent::config_builder()
        .https_only(resolver.zone != Zone::Internal)
        .http_status_as_error(false)
        .max_redirects(0)
        .max_redirects_will_error(false)
        // Also turns off the variables of the environment.
        .proxy(proxy)
        .tls_config(tls)
        .user_agent(concat!("jafari-maps/", env!("CARGO_PKG_VERSION")))
        .timeout_resolve(Some(pace.connect))
        .timeout_connect(Some(pace.connect))
        .timeout_send_request(Some(pace.connect))
        .max_idle_connections_per_host(PARALLEL as usize)
        .build();
    Agent::with_parts(config, connector(pace), resolver)
}

/// Every connection to the outside is made by one of these.
fn connector(pace: Pace) -> impl Connector<()> {
    ().chain(ConnectProxyConnector::default())
        .chain(TcpConnector::default())
        .chain(Watch { stall: pace.stall })
        .chain(RustlsConnector::default())
}

fn limit(get: &Get) -> u64 {
    if get.max_bytes == 0 {
        DEFAULT_MAX
    } else {
        get.max_bytes
    }
}

/// Neither splits the request nor changes how it is sent.
fn header_ok(name: &str, value: &str) -> Result<(), NetError> {
    const OURS: [&str; 10] = [
        "host",
        "content-length",
        "transfer-encoding",
        "connection",
        "upgrade",
        "te",
        "accept-encoding",
        "range",
        "proxy-authorization",
        "expect",
    ];
    let token = |b: u8| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b);
    let ok = !name.is_empty()
        && name.bytes().all(token)
        && !OURS.iter().any(|o| o.eq_ignore_ascii_case(name))
        && value.bytes().all(|b| b >= b' ' && b != 0x7f);
    ok.then_some(()).ok_or(NetError::BadHeader)
}

fn header(r: &Response<Body>, name: &str) -> Option<String> {
    let v = r.headers().get(name)?.to_str().ok()?.trim();
    (!v.is_empty() && v.len() <= 8192).then(|| v.to_owned())
}

/// Seconds or a date of HTTP; at most a day.
fn retry_after(v: &str) -> Option<Duration> {
    let secs = match v.parse::<u64>() {
        Ok(s) => s,
        Err(_) => {
            let left = time::rfc2822(v)? - jiff::Timestamp::now().as_second();
            u64::try_from(left).unwrap_or(0)
        }
    };
    Some(Duration::from_secs(secs.min(86_400)))
}

fn pause(time: Duration, end: Option<Instant>) -> Result<(), NetError> {
    let until = Instant::now() + time;
    loop {
        if cancelled() {
            return Err(NetError::Cancelled);
        }
        let now = Instant::now();
        if end.is_some_and(|e| now >= e) {
            return Err(NetError::Timeout);
        }
        if now >= until {
            return Ok(());
        }
        std::thread::sleep((until - now).min(Duration::from_millis(100)));
    }
}

fn failure(e: &ureq::Error) -> Failure {
    use ureq::Error as E;
    if cancelled() {
        return NetError::Cancelled.into();
    }
    match e {
        E::Other(o) if o.is::<transport::Forbidden>() => NetError::AddressForbidden.into(),
        E::HostNotFound => Failure::repeat(NetError::NameNotFound),
        // The time of a request is over, that of a download is not.
        E::Timeout(_) => Failure::repeat(NetError::Timeout),
        E::Rustls(e) => trust::failure(e).into(),
        E::Tls(_) | E::Pem(_) | E::TlsRequired => NetError::Tls.into(),
        E::Io(e) => io_failure(e),
        E::ConnectProxyFailed(_) | E::ConnectionFailed => Failure::repeat(NetError::Connect),
        E::BadUri(_) | E::Http(_) | E::RequireHttpsOnly(_) => NetError::BadAddress.into(),
        E::LargeResponseHeader(..) => NetError::TooLarge.into(),
        _ => Failure::repeat(NetError::Damaged),
    }
}

fn io_failure(e: &std::io::Error) -> Failure {
    use std::io::ErrorKind as K;
    if cancelled() {
        return NetError::Cancelled.into();
    }
    if let Some(inner) = e.get_ref() {
        if let Some(e) = inner.downcast_ref::<rustls::Error>() {
            return trust::failure(e).into();
        }
        if let Some(e) = inner.downcast_ref::<ureq::Error>() {
            return failure(e);
        }
    }
    match e.kind() {
        K::TimedOut | K::WouldBlock => Failure::repeat(NetError::Timeout),
        K::UnexpectedEof | K::ConnectionReset | K::ConnectionAborted | K::BrokenPipe => {
            Failure::repeat(NetError::Damaged)
        }
        _ => Failure::repeat(NetError::Connect),
    }
}

/// Counts what came over the network and stops above the limit.
struct Metered<R> {
    inner: R,
    count: u64,
    max: u64,
    failure: Option<Failure>,
}

impl<R: Read> Read for Metered<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let stop = |s: &mut Self, f: Failure| {
            s.failure = Some(f);
            Err(std::io::Error::other("stopped"))
        };
        if cancelled() {
            return stop(self, NetError::Cancelled.into());
        }
        let n = match self.inner.read(buf) {
            Ok(n) => n,
            Err(e) => {
                let f = io_failure(&e);
                return stop(self, f);
            }
        };
        self.count += n as u64;
        if self.count > self.max {
            return stop(self, NetError::TooLarge.into());
        }
        Ok(n)
    }
}

fn length(r: &Response<Body>) -> Option<u64> {
    header(r, "content-length")?.parse().ok()
}

/// Whether the answer is the asked part and nothing else.
fn is_part(e: &Exchange, (from, to): (u64, u64)) -> bool {
    let range = header(&e.response, "content-range");
    let part = range.as_deref().and_then(|r| r.split('/').next());
    let status = e.response.status();
    // What an error is, is told later.
    !status.is_success() || (status == 206 && part == Some(&format!("bytes {from}-{to}")))
}

fn read_reply(e: Exchange, max: u64) -> Result<Reply, Failure> {
    let r = e.response;
    let status = r.status().as_u16();
    let mut reply = Reply {
        status,
        not_modified: status == 304,
        etag: header(&r, "etag"),
        last_modified: header(&r, "last-modified"),
        content_type: header(&r, "content-type")
            .and_then(|v| v.split(';').next().map(|t| t.trim().to_ascii_lowercase())),
        ..Reply::default()
    };
    if status == 304 {
        return Ok(reply);
    }
    if length(&r).is_some_and(|l| l > max) {
        return Err(NetError::TooLarge.into());
    }
    let gzip = match header(&r, "content-encoding").map(|v| v.to_ascii_lowercase()) {
        None => false,
        Some(v) if v == "identity" => false,
        Some(v) if v == "gzip" || v == "x-gzip" => true,
        Some(_) => return Err(NetError::Damaged.into()),
    };
    let mut wire = Metered {
        inner: r.into_body().into_reader(),
        count: 0,
        max,
        failure: None,
    };
    let result = if gzip {
        flate2::read::MultiGzDecoder::new(&mut wire)
            .take(max + 1)
            .read_to_end(&mut reply.bytes)
    } else {
        wire.read_to_end(&mut reply.bytes)
    };
    reply.transferred = wire.count;
    if let Some(f) = wire.failure {
        return Err(f);
    }
    if reply.bytes.len() as u64 > max {
        return Err(NetError::TooLarge.into());
    }
    match result {
        Ok(_) => Ok(reply),
        Err(_) => Err(NetError::Damaged.into()), // broken compression
    }
}

/// A file while it is downloaded.
struct Part {
    at: u64,
    etag: Option<String>,
    max: u64,
    restarts: u32,
    window: Duration,
}

impl Part {
    /// The whole length, or `None` if the file has to be started again.
    fn receive(
        &mut self,
        e: Exchange,
        file: &mut File,
        progress: &mut dyn FnMut(u64),
    ) -> Result<Option<u64>, Failure> {
        let r = e.response;
        let etag = header(&r, "etag");
        let again = |part: &mut Self| {
            part.restarts += 1;
            if part.restarts > 3 {
                return Err(NetError::Damaged.into());
            }
            (part.at, part.etag) = (0, None);
            Ok(None)
        };
        if header(&r, "content-encoding").is_some_and(|v| !v.eq_ignore_ascii_case("identity")) {
            return Err(NetError::Damaged.into());
        }
        let total = match r.status().as_u16() {
            206 => {
                let range = header(&r, "content-range").and_then(|v| content_range(&v));
                let Some((Some(from), total)) = range else {
                    return Err(NetError::Damaged.into());
                };
                let other = |t: &String| etag.as_ref().is_some_and(|e| e != t);
                if from != self.at || self.etag.as_ref().is_some_and(other) {
                    return again(self);
                }
                total
            }
            200 => {
                self.at = 0; // no ranges here, or another file
                length(&r)
            }
            416 => {
                let range = header(&r, "content-range").and_then(|v| content_range(&v));
                return match range {
                    Some((None, Some(total))) if total == self.at && total <= self.max => {
                        file.set_len(total).map_err(NetError::File)?;
                        Ok(Some(total))
                    }
                    _ if self.at > 0 => again(self),
                    _ => Err(NetError::Http(416).into()),
                };
            }
            s => return Err(NetError::Http(s).into()),
        };
        if total.is_some_and(|t| t > self.max) {
            return Err(NetError::TooLarge.into());
        }
        self.etag = etag;
        file.set_len(self.at).map_err(NetError::File)?;
        file.seek(SeekFrom::Start(self.at))
            .map_err(NetError::File)?;
        let mut wire = Metered {
            inner: r.into_body().into_reader(),
            count: 0,
            max: self.max - self.at.min(self.max),
            failure: None,
        };
        let mut buf = vec![0; 1 << 16];
        let (mut since, mut mark) = (Instant::now(), self.at);
        loop {
            let n = match wire.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(_) => {
                    let lost = Failure::repeat(NetError::Damaged);
                    return Err(wire.failure.unwrap_or(lost));
                }
            };
            file.write_all(&buf[..n]).map_err(NetError::File)?;
            self.at += n as u64;
            progress(self.at);
            if since.elapsed() > self.window {
                if self.at - mark < SLOWEST {
                    return Err(NetError::Timeout.into());
                }
                (since, mark) = (Instant::now(), self.at);
            }
        }
        match total {
            Some(t) if t != self.at => Err(Failure::repeat(NetError::Damaged)),
            _ => Ok(Some(self.at)),
        }
    }
}

/// `bytes 5-9/10` or `bytes */10`: the first byte and the whole length.
fn content_range(v: &str) -> Option<(Option<u64>, Option<u64>)> {
    let (range, total) = v.strip_prefix("bytes ")?.trim().split_once('/')?;
    let total = match total {
        "*" => None,
        t => Some(t.parse().ok()?),
    };
    let from = match range {
        "*" => None,
        r => Some(r.split_once('-')?.0.parse().ok()?),
    };
    Some((from, total))
}

#[cfg(test)]
mod tests;
