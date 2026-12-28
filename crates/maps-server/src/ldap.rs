//! Signing in through a directory: LDAP v3 (RFC 4511) or Active Directory.
//!
//! The server looks the person up with its own account, then binds with the
//! password that was typed. It never stores the password. Groups give the
//! role; whoever is in no known group has no access. Sessions are checked
//! again from time to time, so that a person blocked in the directory is out.

use crate::config::Mode;
use crate::store::{DirectoryUser, Role, now};
use anyhow::{Context, bail, ensure};
use ldap3::{
    Ldap, LdapConnAsync, LdapConnSettings, LdapResult, Scope, SearchEntry, SearchOptions,
    StdStream, ldap_escape,
};
use rustls::pki_types::CertificateDer;
use rustls::pki_types::pem::PemObject;
use serde::Deserialize;
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::sync::Semaphore;
use zeroize::Zeroizing;

/// The file given with `--ldap-config`; described in `docs/SECURITY.md`.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LdapConfig {
    /// `ldaps://dc.example.kz` or `ldap://…` together with `starttls`.
    pub url: String,
    #[serde(default)]
    pub starttls: bool,
    /// Allows `ldap://` without TLS: passwords travel in the clear.
    #[serde(default)]
    pub insecure: bool,
    /// PEM with the certificate authorities of the directory; the ones of
    /// the system otherwise.
    #[serde(default)]
    pub ca: Option<PathBuf>,
    /// The account that searches; anonymous without it.
    #[serde(default)]
    pub bind_dn: Option<String>,
    #[serde(default)]
    pub bind_password: Option<Zeroizing<String>>,
    #[serde(default)]
    pub bind_password_file: Option<PathBuf>,
    pub base: String,
    /// `{login}` stands for what was typed:
    /// `(&(objectClass=user)(sAMAccountName={login}))`.
    pub filter: String,
    /// Where the login is, when the filter finds people by something else too.
    #[serde(default)]
    pub login_attribute: Option<String>,
    #[serde(default)]
    pub name_attribute: Option<String>,
    /// Never changes and is never given to another person. `objectGUID` or
    /// `entryUUID` otherwise.
    #[serde(default)]
    pub id_attribute: Option<String>,
    /// Groups are taken from `memberOf`, and from this search when it is set;
    /// `{dn}` stands for the person: `(member={dn})`.
    #[serde(default)]
    pub group_filter: Option<String>,
    #[serde(default)]
    pub group_base: Option<String>,
    #[serde(default)]
    pub roles: Vec<GroupRole>,
    /// For people who are in none of the groups; no access without it.
    #[serde(default)]
    pub default_role: Option<Role>,
    /// Id of the organization the people belong to; the first otherwise.
    #[serde(default)]
    pub organization: Option<String>,
    #[serde(default = "ten")]
    pub timeout_secs: u64,
    /// How often people with a session are looked up again.
    #[serde(default = "five_minutes")]
    pub recheck_secs: u64,
    /// How long sessions outlive a directory that does not answer.
    #[serde(default = "one_hour")]
    pub stale_after_secs: u64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroupRole {
    /// Distinguished name.
    pub group: String,
    pub role: Role,
}

fn ten() -> u64 {
    10
}

fn five_minutes() -> u64 {
    300
}

fn one_hour() -> u64 {
    3600
}

impl std::fmt::Debug for LdapConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LdapConfig")
            .field("url", &self.url)
            .finish_non_exhaustive()
    }
}

impl LdapConfig {
    /// Reads TOML, or JSON when the file is named so. Paths in it are relative
    /// to it. `JMAPS_LDAP_PASSWORD` replaces the password in the file.
    pub fn read(path: &Path) -> anyhow::Result<Self> {
        let text = Zeroizing::new(
            std::fs::read_to_string(path).with_context(|| format!("{}", path.display()))?,
        );
        let json = path.extension().is_some_and(|e| e == "json");
        let mut c: Self = if json {
            serde_json::from_str(&text).map_err(|e| (e.line(), e.to_string()))
        } else {
            toml::from_str(&text).map_err(|e| {
                let line = e
                    .span()
                    .map_or(0, |s| text[..s.start].matches('\n').count() + 1);
                (line, e.message().to_owned())
            })
        }
        .map_err(|(line, why)| {
            // Other messages quote the value, and it may be the password.
            let names_a_field =
                why.starts_with("unknown field") || why.starts_with("missing field");
            let why = match names_a_field {
                true => why.as_str(),
                false => "wrong syntax or type",
            };
            anyhow::anyhow!("{}: line {line}: {why}", path.display())
        })?;
        let near = |p: PathBuf| match path.parent() {
            Some(dir) => dir.join(p),
            None => p,
        };
        c.ca = c.ca.map(near);
        if let Some(p) = c.bind_password_file.take().map(near) {
            let text = Zeroizing::new(
                std::fs::read_to_string(&p).with_context(|| format!("{}", p.display()))?,
            );
            c.bind_password = Some(Zeroizing::new(text.trim_end_matches(['\r', '\n']).into()));
        }
        if let Ok(p) = std::env::var("JMAPS_LDAP_PASSWORD")
            && !p.is_empty()
        {
            c.bind_password = Some(p.into());
        }
        Ok(c)
    }
}

/// Why nobody was signed in.
#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    /// Unknown, wrong password, blocked or in no group.
    Refused,
    /// The directory did not do its part. For the log; names nobody.
    Unavailable(String),
}

type Answer<T> = Result<T, Failure>;

fn broken(what: &str, e: impl std::fmt::Display) -> Failure {
    Failure::Unavailable(format!("{what}: {e}"))
}

/// A code only: the texts of a directory name people.
fn code(what: &str, r: &LdapResult) -> Failure {
    Failure::Unavailable(format!("{what}: LDAP result code {}", r.rc))
}

pub struct Directory {
    config: LdapConfig,
    secure: bool,
    host: String,
    port: u16,
    tls: Arc<rustls::ClientConfig>,
    private_only: bool,
    /// Role by normalized name of the group.
    roles: HashMap<String, Role>,
    permits: Semaphore,
}

/// The networks nobody can reach from the outside: RFC 1918, RFC 4193 and
/// the machine itself.
fn is_private(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(a) => a.is_private() || a.is_loopback(),
        IpAddr::V6(a) => a.is_loopback() || a.is_unique_local(),
    }
}

/// Host and port of `scheme://host[:port]`.
fn parse_url(url: &str) -> anyhow::Result<(bool, String, u16)> {
    let (secure, rest) = match url.split_once("://") {
        Some(("ldaps", r)) => (true, r),
        Some(("ldap", r)) => (false, r),
        _ => bail!("the LDAP url starts with ldaps:// or ldap://"),
    };
    let rest = rest.trim_end_matches('/');
    let (host, port) = match rest.rsplit_once(':') {
        Some((h, p)) if !p.ends_with(']') => (h, p.parse().context("the port of the LDAP url")?),
        _ => (rest, if secure { 636 } else { 389 }),
    };
    let plain = host.strip_prefix('[').and_then(|h| h.strip_suffix(']'));
    let ok = match plain {
        Some(v6) => v6.parse::<std::net::Ipv6Addr>().is_ok(),
        None => {
            !host.is_empty()
                && host
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
        }
    };
    ensure!(ok, "the LDAP url is like ldaps://dc.example.kz:636");
    Ok((secure, plain.unwrap_or(host).to_owned(), port))
}

fn tls(ca: Option<&Path>) -> anyhow::Result<rustls::ClientConfig> {
    let mut roots = rustls::RootCertStore::empty();
    match ca {
        Some(p) => {
            for c in CertificateDer::pem_file_iter(p).with_context(|| format!("{}", p.display()))? {
                roots.add(c.with_context(|| format!("{}", p.display()))?)?;
            }
            ensure!(!roots.is_empty(), "no certificate in {}", p.display());
        }
        None => {
            // A few unusable ones among them are normal.
            roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
        }
    }
    #[allow(deprecated, reason = "the same provider as for incoming connections")]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    Ok(rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots)
        .with_no_client_auth())
}

/// One spelling for the names of a group: directories change the case, the
/// spaces and the way of escaping.
fn dn_key(dn: &str) -> String {
    let mut raw: Vec<u8> = Vec::new();
    let b = dn.as_bytes();
    let mut i = 0;
    // The length up to the last character that must stay.
    let mut solid = 0;
    while i < b.len() {
        let hex = |i: usize| {
            let s = b.get(i..i + 2)?;
            u8::from_str_radix(std::str::from_utf8(s).ok()?, 16).ok()
        };
        match b[i] {
            b'\\' if i + 1 < b.len() => {
                let c = hex(i + 1);
                let c = match c {
                    Some(c) => {
                        i += 3;
                        c
                    }
                    None => {
                        i += 2;
                        b[i - 1]
                    }
                };
                // Escaped only where it matters, so that both forms agree.
                if b",=+;\\".contains(&c) {
                    raw.push(b'\\');
                }
                raw.push(c);
                solid = raw.len();
            }
            c @ (b',' | b'=' | b'+' | b';') => {
                raw.truncate(solid);
                raw.push(if c == b';' { b',' } else { c });
                solid = raw.len();
                i += 1;
                while b.get(i) == Some(&b' ') {
                    i += 1;
                }
            }
            b' ' => {
                raw.push(b' ');
                i += 1;
            }
            c => {
                raw.push(c);
                solid = raw.len();
                i += 1;
            }
        }
    }
    raw.truncate(solid);
    String::from_utf8_lossy(&raw).trim_start().to_lowercase()
}

/// Attributes by lower-case name; values as they came.
struct Entry {
    dn: String,
    attrs: HashMap<String, Vec<Vec<u8>>>,
}

impl Entry {
    fn new(e: SearchEntry) -> Self {
        let mut attrs: HashMap<String, Vec<Vec<u8>>> = HashMap::new();
        for (k, v) in e.attrs {
            let list = attrs.entry(k.to_ascii_lowercase()).or_default();
            list.extend(v.into_iter().map(String::into_bytes));
        }
        for (k, v) in e.bin_attrs {
            attrs.entry(k.to_ascii_lowercase()).or_default().extend(v);
        }
        Self { dn: e.dn, attrs }
    }

    fn raw(&self, name: &str) -> Option<&[u8]> {
        let list = self.attrs.get(&name.to_ascii_lowercase())?;
        list.first().map(Vec::as_slice).filter(|v| !v.is_empty())
    }

    fn text(&self, name: &str) -> Option<&str> {
        std::str::from_utf8(self.raw(name)?).ok()
    }

    fn number(&self, name: &str) -> Option<i64> {
        self.text(name)?.trim().parse().ok()
    }

    /// Whether the directory has closed the account. A refused bind says the
    /// same at sign-in; this is for sessions that are open already.
    fn blocked(&self, now: i64) -> bool {
        const DISABLED: i64 = 2;
        // Active Directory: flags, and the end in 100 ns since 1601.
        let flags = self.number("userAccountControl").unwrap_or(0);
        let expired = self
            .number("accountExpires")
            .is_some_and(|t| t != 0 && t != i64::MAX && t / 10_000_000 - 11_644_473_600 <= now);
        // 389 Directory Server, and OpenLDAP when an administrator locks:
        // other times there mean a pause after wrong passwords.
        let locked = self
            .text("nsAccountLock")
            .is_some_and(|v| v.eq_ignore_ascii_case("true"))
            || self.text("pwdAccountLockedTime") == Some("000001010000Z");
        flags & DISABLED != 0 || expired || locked
    }
}

const STATE: [&str; 4] = [
    "userAccountControl",
    "accountExpires",
    "nsAccountLock",
    "pwdAccountLockedTime",
];

impl Directory {
    pub fn new(config: LdapConfig, mode: Mode) -> anyhow::Result<Self> {
        let (secure, host, port) = parse_url(&config.url)?;
        ensure!(
            !(secure && config.starttls),
            "starttls is for ldap://, ldaps:// is encrypted already"
        );
        ensure!(
            secure || config.starttls || config.insecure,
            "ldap:// sends passwords in the clear: use ldaps://, starttls = true or, \
             knowing that, insecure = true"
        );
        ensure!(
            config.filter.contains("{login}"),
            "the LDAP filter has no {{login}}"
        );
        for (f, name) in [
            (Some(&config.filter), "login"),
            (config.group_filter.as_ref(), "dn"),
        ] {
            let Some(f) = f else { continue };
            let probe = f.replace(&format!("{{{name}}}"), "x");
            ensure!(
                ldap3::parse_filter(&probe).is_ok(),
                "wrong LDAP filter syntax: {f}"
            );
        }
        ensure!(
            config.bind_dn.is_some()
                == config.bind_password.as_ref().is_some_and(|p| !p.is_empty()),
            "bind_dn and its password belong together"
        );
        ensure!(
            !config.roles.is_empty() || config.default_role.is_some(),
            "LDAP groups are not mapped to roles: nobody could sign in"
        );
        let given = config
            .roles
            .iter()
            .map(|r| r.role)
            .chain(config.default_role);
        ensure!(
            given.into_iter().all(|r| r != Role::Owner),
            "owners are local accounts: the server must stay usable without the directory"
        );
        ensure!(
            (1..=60).contains(&config.timeout_secs)
                && config.recheck_secs >= 1
                && config.stale_after_secs >= config.recheck_secs,
            "timeout_secs is 1 to 60 and stale_after_secs is not below recheck_secs"
        );
        let literal: Option<IpAddr> = host.parse().ok();
        let private_only = mode == Mode::AirGapped;
        ensure!(
            !private_only || literal.is_none_or(is_private),
            "in the air-gapped mode the directory must have a private address"
        );
        ensure!(
            literal.is_none_or(|ip| ip.is_ipv4()) || !(secure || config.starttls),
            "certificates are checked by name: give the name of the directory, not an IPv6 address"
        );
        let mut roles: HashMap<String, Role> = HashMap::new();
        for r in &config.roles {
            let known = roles.entry(dn_key(&r.group)).or_insert(r.role);
            *known = (*known).max(r.role);
        }
        Ok(Self {
            tls: Arc::new(tls(config.ca.as_deref())?),
            secure,
            host,
            port,
            private_only,
            roles,
            permits: Semaphore::new(16),
            config,
        })
    }

    pub fn recheck_every(&self) -> Duration {
        Duration::from_secs(self.config.recheck_secs)
    }

    pub fn stale_after(&self) -> Duration {
        Duration::from_secs(self.config.stale_after_secs)
    }

    pub fn organization(&self) -> Option<&str> {
        self.config.organization.as_deref()
    }

    /// Runs `f` with a deadline and in a task of its own: the parser of the
    /// library panics on malformed answers.
    async fn guarded<T: Send + 'static>(
        self: &Arc<Self>,
        limit: Duration,
        f: impl Future<Output = Answer<T>> + Send + 'static,
    ) -> Answer<T> {
        struct Stop(tokio::task::AbortHandle);
        impl Drop for Stop {
            fn drop(&mut self) {
                self.0.abort();
            }
        }
        let me = self.clone();
        let task = tokio::spawn(async move {
            let _permit = me.permits.acquire().await;
            f.await
        });
        let _stop = Stop(task.abort_handle());
        match tokio::time::timeout(limit, task).await {
            Ok(Ok(r)) => r,
            Ok(Err(_)) => Err(Failure::Unavailable("malformed answer".into())),
            Err(_) => Err(Failure::Unavailable("no answer in time".into())),
        }
    }

    fn timeout(&self) -> Duration {
        Duration::from_secs(self.config.timeout_secs)
    }

    /// Checks a password. `login` is already normalized.
    pub async fn sign_in(
        self: &Arc<Self>,
        login: &str,
        password: Zeroizing<String>,
    ) -> Answer<DirectoryUser> {
        // RFC 4513, 5.1.2: a bind with an empty password succeeds without
        // checking anything.
        if login.is_empty() || password.is_empty() {
            return Err(Failure::Refused);
        }
        let (me, login) = (self.clone(), login.to_owned());
        self.guarded(self.timeout(), async move {
            let mut conn = me.connect().await?;
            let found = me.find(&mut conn, &login).await?;
            // Somebody unknown costs a bind too, or the time would tell.
            let nobody = format!("cn=nobody,{}", me.config.base);
            let dn = found.as_ref().map_or(nobody.as_str(), |f| f.0.dn.as_str());
            let r = conn
                .simple_bind(dn, &password)
                .await
                .map_err(|e| broken("bind", kind(&e)))?;
            let _ = conn.unbind().await;
            let Some((entry, role)) = found else {
                return Err(Failure::Refused);
            };
            match r.rc {
                0 => {}
                // Wrong password; locked, expired or not allowed now.
                19 | 32 | 34 | 48 | 49 | 53 => return Err(Failure::Refused),
                _ => return Err(code("bind", &r)),
            }
            let role = role.ok_or(Failure::Refused)?;
            if entry.blocked(now()) {
                return Err(Failure::Refused);
            }
            me.person(&entry, &login, role)
        })
        .await
    }

    /// The present roles of people who have sessions: `(login, directory id)`.
    /// `None`: gone, blocked, in no group, or the login is another person's.
    pub async fn roles_now(
        self: &Arc<Self>,
        people: Vec<(String, String)>,
    ) -> Answer<Vec<Option<Role>>> {
        let me = self.clone();
        let limit = self.timeout() * (1 + people.len() as u32 / 20);
        self.guarded(limit, async move {
            let mut conn = me.connect().await?;
            let mut out = Vec::with_capacity(people.len());
            for (login, id) in people {
                let role = match me.find(&mut conn, &login).await? {
                    Some((e, Some(role))) if !e.blocked(now()) => {
                        // Whoever cannot be recognized any more is out; the
                        // others are checked all the same.
                        match me.person(&e, &login, role) {
                            Ok(p) => (p.directory_id == id).then_some(role),
                            Err(Failure::Refused) => None,
                            Err(Failure::Unavailable(why)) => {
                                tracing::error!(why, "a person in the directory is unusable");
                                None
                            }
                        }
                    }
                    _ => None,
                };
                out.push(role);
            }
            let _ = conn.unbind().await;
            Ok(out)
        })
        .await
    }

    async fn tcp(&self) -> Answer<TcpStream> {
        let list: Vec<SocketAddr> = tokio::net::lookup_host((self.host.as_str(), self.port))
            .await
            .map_err(|e| broken("resolving the name", e.kind()))?
            .collect();
        let mut last = Failure::Unavailable("the name has no address".into());
        for a in list {
            if self.private_only && !is_private(a.ip()) {
                last = Failure::Unavailable("the address is not private".into());
                continue;
            }
            match tokio::time::timeout(self.timeout() / 2, TcpStream::connect(a)).await {
                Ok(Ok(s)) => {
                    // The address that was really reached counts.
                    let peer = s.peer_addr().map_err(|e| broken("connecting", e.kind()))?;
                    if self.private_only && !is_private(peer.ip()) {
                        return Err(Failure::Unavailable("the address is not private".into()));
                    }
                    return Ok(s);
                }
                Ok(Err(e)) => last = broken("connecting", e.kind()),
                Err(_) => last = Failure::Unavailable("connecting takes too long".into()),
            }
        }
        Err(last)
    }

    /// Connected, encrypted and signed in as the searching account.
    async fn connect(&self) -> Answer<Ldap> {
        let stream = self
            .tcp()
            .await?
            .into_std()
            .map_err(|e| broken("connecting", e))?;
        let settings = LdapConnSettings::new()
            .set_std_stream(StdStream::Tcp(stream))
            .set_config(self.tls.clone())
            .set_starttls(self.config.starttls);
        let scheme = if self.secure { "ldaps" } else { "ldap" };
        let host = match self.host.contains(':') {
            true => format!("[{}]", self.host),
            false => self.host.clone(),
        };
        // Only the name in the certificate is taken from it.
        let url = format!("{scheme}://{host}:{}", self.port);
        let (conn, mut ldap) = LdapConnAsync::with_settings(settings, &url)
            .await
            .map_err(|e| broken("TLS", kind(&e)))?;
        // Ends when `ldap` is dropped.
        tokio::spawn(async move {
            let _ = conn.drive().await;
        });
        if let (Some(dn), Some(password)) = (&self.config.bind_dn, &self.config.bind_password) {
            let r = ldap
                .simple_bind(dn, password)
                .await
                .map_err(|e| broken("the searching account", kind(&e)))?;
            if r.rc != 0 {
                return Err(code("the searching account", &r));
            }
        }
        Ok(ldap)
    }

    async fn search(
        &self,
        ldap: &mut Ldap,
        base: &str,
        filter: &str,
        attrs: Vec<&str>,
        limit: i32,
    ) -> Answer<Option<Vec<Entry>>> {
        ldap.with_search_options(
            SearchOptions::new()
                .sizelimit(limit)
                .timelimit(self.config.timeout_secs as i32),
        );
        let ldap3::SearchResult(list, r) = ldap
            .search(base, Scope::Subtree, filter, attrs)
            .await
            .map_err(|e| broken("search", kind(&e)))?;
        match r.rc {
            0 => {}
            4 => return Ok(None), // more than the limit
            _ => return Err(code("search", &r)),
        }
        Ok(Some(
            list.into_iter()
                // Referrals to other servers are not followed.
                .filter(|e| !e.is_ref() && !e.is_intermediate())
                .map(|e| Entry::new(SearchEntry::construct(e)))
                .collect(),
        ))
    }

    /// The one person with this login and the role by the groups.
    async fn find(&self, ldap: &mut Ldap, login: &str) -> Answer<Option<(Entry, Option<Role>)>> {
        let c = &self.config;
        let filter = c.filter.replace("{login}", &ldap_escape(login));
        let mut attrs = vec!["memberOf", "objectGUID", "entryUUID", "displayName", "cn"];
        attrs.extend(STATE);
        attrs.extend(
            [&c.login_attribute, &c.name_attribute, &c.id_attribute]
                .into_iter()
                .flatten()
                .map(String::as_str),
        );
        let found = self.search(ldap, &c.base, &filter, attrs, 2).await?;
        let mut list = found.unwrap_or_default();
        if list.len() != 1 {
            if list.len() > 1 {
                tracing::error!("the LDAP filter finds several people for one login");
            }
            return Ok(None);
        }
        let entry = list.remove(0);
        let mut groups: Vec<String> = entry
            .attrs
            .get("memberof")
            .into_iter()
            .flatten()
            .map(|g| dn_key(&String::from_utf8_lossy(g)))
            .collect();
        if let Some(f) = &c.group_filter {
            let filter = f.replace("{dn}", &ldap_escape(entry.dn.as_str()));
            let base = c.group_base.as_deref().unwrap_or(&c.base);
            // "1.1" asks for no attributes (RFC 4511, 4.5.1.8).
            let found = self.search(ldap, base, &filter, vec!["1.1"], 0).await?;
            groups.extend(found.unwrap_or_default().iter().map(|g| dn_key(&g.dn)));
        }
        let role = groups
            .iter()
            .filter_map(|g| self.roles.get(g))
            .copied()
            .max()
            .or(c.default_role);
        Ok(Some((entry, role)))
    }

    fn person(&self, e: &Entry, typed: &str, role: Role) -> Answer<DirectoryUser> {
        let c = &self.config;
        let ids: Vec<&str> = match &c.id_attribute {
            Some(a) => vec![a],
            None => vec!["objectGUID", "entryUUID"],
        };
        let Some(id) = ids.iter().find_map(|a| e.raw(a)) else {
            return Err(Failure::Unavailable(
                "people have no objectGUID or entryUUID: set id_attribute".into(),
            ));
        };
        let login = match &c.login_attribute {
            Some(a) => e.text(a).and_then(crate::api::login).ok_or_else(|| {
                Failure::Unavailable("login_attribute holds no usable login".into())
            })?,
            None => typed.to_owned(),
        };
        let name = [c.name_attribute.as_deref(), Some("displayName"), Some("cn")]
            .into_iter()
            .flatten()
            .filter_map(|a| e.text(a))
            .map(|n| {
                let n: String = n.chars().filter(|c| !c.is_control()).take(120).collect();
                n.trim().to_owned()
            })
            .find(|n| !n.is_empty())
            .unwrap_or_else(|| login.clone());
        Ok(DirectoryUser {
            directory_id: crate::crypto::hex(id),
            login,
            name,
            role,
        })
    }
}

/// What went wrong without the texts of the directory.
fn kind(e: &ldap3::LdapError) -> String {
    use ldap3::LdapError as E;
    match e {
        E::Io { source } => match source.get_ref() {
            // Of rustls: names the fault of the certificate.
            Some(inner) => inner.to_string(),
            None => source.kind().to_string(),
        },
        E::LdapResult { result } => format!("LDAP result code {}", result.rc),
        E::Rustls { source } => source.to_string(),
        E::DNSName { .. } => "the name does not fit a certificate".into(),
        _ => "the connection broke".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A name can point anywhere; what it resolves to counts.
    #[tokio::test]
    async fn air_gapped_never_reaches_public_addresses() {
        let c: LdapConfig = toml::from_str(
            r#"url = "ldap://localhost:9"
            insecure = true
            base = "dc=x"
            filter = "(uid={login})"
            default_role = "viewer""#,
        )
        .unwrap();
        let mut d = Directory::new(c, Mode::AirGapped).unwrap();
        for host in ["203.0.113.5", "2001:db8::1", "169.254.169.254"] {
            d.host = host.into();
            let Err(Failure::Unavailable(why)) = d.tcp().await else {
                panic!("connected to {host}")
            };
            assert_eq!(why, "the address is not private", "{host}");
        }
    }

    #[test]
    fn names_of_groups_have_one_spelling() {
        let want = dn_key("CN=Maps Admins,OU=Groups,DC=corp,DC=kz");
        for same in [
            "cn=maps admins, ou=Groups , dc=CORP,dc=kz",
            "CN = Maps Admins;OU=Groups;DC=corp;DC=kz ",
            "CN=Maps\\20Admins,OU=Groups,DC=corp,DC=kz",
        ] {
            assert_eq!(dn_key(same), want, "{same}");
        }
        assert_eq!(dn_key("CN=A\\,B,DC=x"), dn_key("cn=a\\2Cb,dc=X"));
        assert_ne!(dn_key("CN=A\\,DC=x"), dn_key("CN=A,DC=x"));
        assert_eq!(dn_key("CN=Әкімшілер,DC=kz"), dn_key("cn=әкімшілер,dc=KZ"));
        for odd in ["", "\\", "=", "a\\", ",,", "\\zz"] {
            dn_key(odd);
        }
    }

    #[test]
    fn urls_and_addresses() {
        for (url, want) in [
            ("ldaps://dc.corp.kz", (true, "dc.corp.kz", 636)),
            ("ldap://10.0.0.1:3389/", (false, "10.0.0.1", 3389)),
            ("ldap://[fd00::1]", (false, "fd00::1", 389)),
            ("ldap://[::1]:390", (false, "::1", 390)),
        ] {
            let (s, h, p) = parse_url(url).unwrap();
            assert_eq!((s, h.as_str(), p), want);
        }
        for bad in [
            "dc.corp.kz",
            "http://x",
            "ldap://",
            "ldap://a:b",
            "ldap://u@h/",
            "ldap://h/dc=x",
        ] {
            assert!(parse_url(bad).is_err(), "{bad}");
        }
        for (ip, want) in [
            ("10.1.2.3", true),
            ("172.31.0.1", true),
            ("192.168.0.68", true),
            ("127.0.0.1", true),
            ("::ffff:10.0.0.1", true),
            ("fd12::1", true),
            ("172.32.0.1", false),
            ("8.8.8.8", false),
            ("169.254.169.254", false),
            ("::ffff:8.8.8.8", false),
            ("2001:db8::1", false),
        ] {
            assert_eq!(is_private(ip.parse().unwrap()), want, "{ip}");
        }
    }

    #[test]
    fn accounts_closed_in_the_directory() {
        let e = |k: &str, v: &str| Entry {
            dn: String::new(),
            attrs: [(k.to_ascii_lowercase(), vec![v.as_bytes().to_vec()])].into(),
        };
        let now = 1_800_000_000;
        let filetime = |t: i64| ((t + 11_644_473_600) * 10_000_000).to_string();
        for (k, v, want) in [
            ("userAccountControl", "512", false),
            ("userAccountControl", "514", true),
            ("accountExpires", "0", false),
            ("accountExpires", "9223372036854775807", false),
            ("accountExpires", &filetime(now - 1), true),
            ("accountExpires", &filetime(now + 1), false),
            ("nsAccountLock", "TRUE", true),
            ("pwdAccountLockedTime", "000001010000Z", true),
            ("pwdAccountLockedTime", "20261223080000Z", false),
        ] {
            assert_eq!(e(k, v).blocked(now), want, "{k}={v}");
        }
    }
}
