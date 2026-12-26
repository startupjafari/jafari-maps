//! Server configuration. The command line fills it in.

use crate::ldap::LdapConfig;
use crate::net::IpNet;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct Tls {
    /// PEM certificate chain, leaf first.
    pub cert: PathBuf,
    /// PEM private key.
    pub key: PathBuf,
}

/// Where the server stands, and with that where it may connect to: the
/// directory (LDAP), the update repository, and the data sources through
/// `dataengine::net`, the only place that knows the rules for them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    Online,
    #[default]
    OnPremise,
    /// No network but the own one: the directory must have a private address,
    /// sources and updates only addresses of [`Config::internal_nets`].
    AirGapped,
}

impl Mode {
    pub const ALL: [Self; 3] = [Self::Online, Self::OnPremise, Self::AirGapped];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Online => "online",
            Self::OnPremise => "on-premise",
            Self::AirGapped => "air-gapped",
        }
    }
}

impl From<Mode> for dataengine::Mode {
    fn from(m: Mode) -> Self {
        match m {
            Mode::Online => Self::Online,
            Mode::OnPremise => Self::OnPremise,
            Mode::AirGapped => Self::AirGapped,
        }
    }
}

impl std::str::FromStr for Mode {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        Self::ALL
            .into_iter()
            .find(|m| m.name() == s.trim())
            .ok_or_else(|| "the mode is online, on-premise or air-gapped".into())
    }
}

/// Where the encryption keys come from.
#[derive(Clone)]
pub enum KeySource {
    /// A file, created with mode 0600 on the first start.
    File(PathBuf),
    /// The same text as in the file: `<id>:<base64 of 32 bytes>`, separated by
    /// commas or newlines; the last key encrypts, the others only decrypt.
    Inline(zeroize::Zeroizing<String>),
}

impl std::fmt::Debug for KeySource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::File(p) => f.debug_tuple("File").field(p).finish(),
            Self::Inline(_) => f.write_str("Inline(<secret>)"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Limits {
    /// Requests per minute from one address (IPv6: one /64).
    pub ip_per_min: u32,
    /// Search and routing requests per minute from one address.
    pub ip_heavy_per_min: u32,
    pub user_per_min: u32,
    /// Tiles, pictures and terrain of the map. Counted apart: one turn of the
    /// globe asks for hundreds of them, and that must not stop the search.
    pub ip_tiles_per_min: u32,
    pub user_tiles_per_min: u32,
    pub user_heavy_per_min: u32,
    /// Failed sign-ins from one address before it has to wait.
    pub login_failures: u32,
    pub max_connections: usize,
    /// Of them from one address (IPv6: one /64), trusted proxies aside.
    pub ip_connections: usize,
    /// Bodies of everything except layers.
    pub body_bytes: usize,
    pub layer_bytes: usize,
    pub layer_features: usize,
    pub layer_vertices: usize,
    pub layers_per_org: u32,
    pub places_per_user: u32,
    /// From the end of the headers to the start of the response.
    pub request_timeout: Duration,
    pub header_timeout: Duration,
    /// A connection of HTTP/2 without requests for so long is closed; with
    /// HTTP/1.1 it is `header_timeout`.
    pub idle_timeout: Duration,
    /// How long requests may finish after a shutdown signal.
    pub shutdown_timeout: Duration,
    pub search_threads: usize,
    pub search_queue: usize,
    pub search_timeout: Duration,
    pub route_threads: usize,
    pub route_queue: usize,
    pub route_timeout: Duration,
    /// Memory for decoded terrain tiles, about 264 kB each; shared by all
    /// datasets.
    pub height_cache_bytes: usize,
    /// One part of an uploaded map package.
    pub chunk_bytes: usize,
    /// For requests under `/api/v1/data/`: a part may come over a slow line,
    /// and switching to another version checks all its files first.
    pub data_timeout: Duration,
    /// Unfinished uploads of map packages.
    pub uploads: usize,
    /// A file an administrator makes a source of.
    pub import_bytes: usize,
    pub themes: usize,
    /// Rules for alerts, and the active alerts of one of them.
    pub watches_per_org: u32,
    pub alerts_per_watch: u64,
    pub devices_per_org: u32,
    /// Track points of an organization per minute.
    pub track_points_per_min: u32,
    /// Points of one imported file.
    pub track_import_points: usize,
    /// Longest time tracks may be kept, days.
    pub track_days: u32,
    /// Requests with points that wait to be written.
    pub track_queue: usize,
}

impl Default for Limits {
    fn default() -> Self {
        let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
        Self {
            ip_per_min: 6000,
            ip_heavy_per_min: 300,
            user_per_min: 12_000,
            ip_tiles_per_min: 60_000,
            user_tiles_per_min: 60_000,
            user_heavy_per_min: 600,
            login_failures: 10,
            max_connections: 4096,
            ip_connections: 1024,
            body_bytes: 64 << 10,
            layer_bytes: 8 << 20,
            layer_features: 50_000,
            layer_vertices: 500_000,
            layers_per_org: 200,
            places_per_user: 5000,
            request_timeout: Duration::from_secs(30),
            header_timeout: Duration::from_secs(15),
            idle_timeout: Duration::from_secs(180),
            shutdown_timeout: Duration::from_secs(10),
            search_threads: cores.div_ceil(2),
            search_queue: 64,
            search_timeout: Duration::from_secs(5),
            route_threads: cores.div_ceil(2),
            route_queue: 32,
            route_timeout: Duration::from_secs(15),
            height_cache_bytes: 64 << 20,
            chunk_bytes: 8 << 20,
            data_timeout: Duration::from_secs(600),
            uploads: 16,
            import_bytes: 64 << 20,
            themes: 200,
            watches_per_org: 100,
            alerts_per_watch: 1000,
            devices_per_org: 5000,
            // 2000 devices, one point a second each.
            track_points_per_min: 120_000,
            track_import_points: 200_000,
            track_days: 365,
            track_queue: 256,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub listen: SocketAddr,
    /// Contains `datasets/`; the server only reads it, unless `manage_data`.
    pub data_dir: PathBuf,
    /// The server's own files: database, keys, indexes. Private.
    pub state_dir: PathBuf,
    /// Built Jafari Maps Web; without it the server is API only.
    pub web_dir: Option<PathBuf>,
    /// Whether map, search and routing work without signing in.
    pub public_access: bool,
    /// External address (`https://maps.example.kz`). Required for a correct
    /// origin check and `Secure` cookies behind a TLS-terminating proxy.
    pub public_url: Option<String>,
    /// More origins that may use session cookies (a development server).
    pub trusted_origins: Vec<String>,
    /// Peers whose `X-Forwarded-For` is believed.
    pub trusted_proxies: Vec<IpNet>,
    pub tls: Option<Tls>,
    /// `None`: `<state_dir>/master.key`.
    pub keys: Option<KeySource>,
    /// Without a token `/metrics` answers only direct loopback requests.
    pub metrics_token: Option<String>,
    /// Compare data files with the BLAKE3 sums in the manifest when a version
    /// is opened. Without it only their sizes are compared.
    pub verify_data: bool,
    /// How often `current` and the manifests are checked for changes.
    pub reload_interval: Duration,
    pub mode: Mode,
    /// Lets administrators of the first organization install, switch and
    /// delete datasets over HTTP.
    pub manage_data: bool,
    /// Runs the data engine: external sources and their layers.
    pub sources: bool,
    /// Networks of the organization: the only ones sources marked as internal
    /// may use, and the only ones at all when air-gapped.
    pub internal_nets: Vec<IpNet>,
    /// Certificate authority of the organization, for servers in
    /// `internal_nets` only.
    pub internal_ca: Option<dataengine::net::Ca>,
    /// `http://host:port` of an agreed proxy for requests to the outside.
    pub gateway: Option<String>,
    /// Told to those sources that want to know who asks.
    pub contact: Option<String>,
    /// Repository of packages made by `jmaps-hub`.
    pub updates_url: Option<String>,
    /// Jafari Nano, which understands requests to the map in plain words:
    /// `http://127.0.0.1:8690`. Only on this machine or in `internal_nets`.
    pub nano_url: Option<String>,
    /// The model it is asked for; `auto` leaves the choice to Nano.
    pub nano_model: String,
    /// Whether the model also answers general questions in its own words.
    pub nano_answers: bool,
    /// Hears speech (`whisper-server` of whisper.cpp) and speaks
    /// (`deploy/voice/speak.py`): `http://127.0.0.1:8691` and `:8692`. Like
    /// Nano, only on this machine or in `internal_nets`.
    pub voice_listen_url: Option<String>,
    pub voice_speak_url: Option<String>,
    /// Sign-in through a directory.
    pub ldap: Option<LdapConfig>,
    pub limits: Limits,
}

impl Config {
    pub fn new(data_dir: impl Into<PathBuf>, state_dir: impl Into<PathBuf>) -> Self {
        Self {
            listen: SocketAddr::from(([127, 0, 0, 1], 9200)),
            data_dir: data_dir.into(),
            state_dir: state_dir.into(),
            web_dir: None,
            public_access: true,
            public_url: None,
            trusted_origins: Vec::new(),
            trusted_proxies: Vec::new(),
            tls: None,
            keys: None,
            metrics_token: None,
            verify_data: true,
            reload_interval: Duration::from_secs(5),
            mode: Mode::default(),
            manage_data: false,
            sources: true,
            internal_nets: Vec::new(),
            internal_ca: None,
            gateway: None,
            contact: None,
            updates_url: None,
            nano_url: None,
            nano_model: "auto".into(),
            nano_answers: false,
            voice_listen_url: None,
            voice_speak_url: None,
            ldap: None,
            limits: Limits::default(),
        }
    }

    pub fn key_source(&self) -> KeySource {
        self.keys
            .clone()
            .unwrap_or_else(|| KeySource::File(self.state_dir.join("master.key")))
    }

    /// Settings that contradict each other must not be found out at night by
    /// a failing update.
    pub fn check_network(&self) -> anyhow::Result<()> {
        use anyhow::{Context, ensure};
        let air_gapped = self.mode == Mode::AirGapped;
        for (ip, bits) in self.internal_nets.iter().map(IpNet::parts) {
            // The whole internet is nobody's own network.
            let least = if ip.is_ipv4() { 8 } else { 7 };
            ensure!(
                bits >= least,
                "--internal-net {ip}/{bits} is too wide: /{least} is the most"
            );
        }
        ensure!(
            self.internal_ca.is_none() || !self.internal_nets.is_empty(),
            "--internal-ca is for servers of --internal-net, and that is not given"
        );
        if let Some(g) = &self.gateway {
            ensure!(!air_gapped, "an air-gapped server cannot have a gateway");
            let u: axum::http::Uri = g.parse().ok().context("the gateway is http://host:port")?;
            ensure!(
                u.scheme_str() == Some("http")
                    && u.port_u16().is_some()
                    && matches!(u.path(), "" | "/")
                    && u.authority().is_some_and(|a| !a.as_str().contains('@')),
                "the gateway is http://host:port"
            );
        }
        if let Some(c) = &self.contact {
            ensure!(
                c.len() <= 200 && c.bytes().all(|b| (0x20..0x7f).contains(&b)),
                "the contact is up to 200 printable latin characters"
            );
        }
        let own = [
            (&self.nano_url, "Jafari Nano"),
            (&self.voice_listen_url, "what hears speech"),
            (&self.voice_speak_url, "what speaks"),
        ];
        for (u, whose) in own {
            let Some(u) = u else { continue };
            let of = || format!("the address of {whose} is http(s)://host:port");
            let u: axum::http::Uri = u.parse().ok().with_context(of)?;
            ensure!(
                matches!(u.scheme_str(), Some("http" | "https"))
                    && u.host().is_some_and(|h| !h.is_empty())
                    && matches!(u.path(), "" | "/")
                    && u.query().is_none()
                    && u.authority().is_some_and(|a| !a.as_str().contains('@')),
                "{}",
                of()
            );
        }
        if let Some(u) = &self.updates_url {
            let u: axum::http::Uri = u.parse().ok().context("the address of updates")?;
            let host = u.host().unwrap_or_default();
            ensure!(
                matches!(u.scheme_str(), Some("http" | "https"))
                    && !host.is_empty()
                    && u.query().is_none()
                    && u.authority().is_some_and(|a| !a.as_str().contains('@')),
                "the address of updates is http(s)://host/path"
            );
            if air_gapped {
                // A name is checked at every connection, after it is resolved.
                let ip = host.trim_matches(['[', ']']).parse::<std::net::IpAddr>();
                ensure!(
                    match ip {
                        Ok(ip) => self.internal_nets.iter().any(|n| n.contains(ip)),
                        Err(_) => !self.internal_nets.is_empty(),
                    },
                    "an air-gapped server takes updates only from an address of --internal-net"
                );
            }
        }
        Ok(())
    }

    /// What the data engine and the client of the repository may reach.
    pub fn net_policy(&self) -> dataengine::net::Policy {
        dataengine::net::Policy {
            air_gapped: self.mode == Mode::AirGapped,
            internal: self.internal_nets.iter().map(IpNet::parts).collect(),
            ca: self.internal_ca.clone(),
            gateway: self.gateway.clone(),
            contact: self.contact.clone(),
        }
    }

    pub fn database(&self) -> PathBuf {
        self.state_dir.join("maps.db")
    }

    /// Positions of devices; made when they are first collected.
    pub fn tracks(&self) -> PathBuf {
        self.state_dir.join("tracks.db")
    }

    pub fn engine_dir(&self) -> PathBuf {
        self.state_dir.join("engine")
    }

    /// Names and public keys of those whose map packages are accepted.
    pub fn trust_dir(&self) -> PathBuf {
        self.state_dir.join("trust")
    }

    /// Signs the packages made here.
    pub fn package_key(&self) -> PathBuf {
        self.state_dir.join("package.key")
    }

    /// Session cookies get `Secure` when browsers reach us over HTTPS.
    pub(crate) fn https(&self) -> bool {
        match &self.public_url {
            Some(u) => u.starts_with("https://"),
            None => self.tls.is_some(),
        }
    }
}
