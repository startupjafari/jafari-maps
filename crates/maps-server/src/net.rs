//! Client addresses, origins and rate limits.

use axum::http::{HeaderMap, header};
use std::collections::HashMap;
use std::net::IpAddr;
use std::str::FromStr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// A network in CIDR notation; a bare address is a network of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IpNet {
    addr: IpAddr,
    prefix: u8,
}

impl FromStr for IpNet {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        let (addr, prefix) = match s.split_once('/') {
            Some((a, p)) => (a, Some(p)),
            None => (s, None),
        };
        let addr: IpAddr = addr.parse().map_err(|_| format!("not an address: {s}"))?;
        let max = if addr.is_ipv4() { 32 } else { 128 };
        let prefix = match prefix {
            Some(p) => p.parse().ok().filter(|p| *p <= max),
            None => Some(max),
        }
        .ok_or_else(|| format!("bad prefix length: {s}"))?;
        Ok(Self { addr, prefix })
    }
}

impl IpNet {
    pub fn parts(&self) -> (IpAddr, u8) {
        (self.addr, self.prefix)
    }

    pub fn contains(&self, ip: IpAddr) -> bool {
        match (self.addr, ip.to_canonical()) {
            (IpAddr::V4(n), IpAddr::V4(ip)) => {
                let mask = u32::MAX
                    .checked_shl(32 - u32::from(self.prefix))
                    .unwrap_or(0);
                n.to_bits() & mask == ip.to_bits() & mask
            }
            (IpAddr::V6(n), IpAddr::V6(ip)) => {
                let mask = u128::MAX
                    .checked_shl(128 - u32::from(self.prefix))
                    .unwrap_or(0);
                n.to_bits() & mask == ip.to_bits() & mask
            }
            _ => false,
        }
    }
}

/// The client address: the nearest hop that is not a trusted proxy. Hops
/// further left are client-supplied and never believed.
pub fn client_ip(peer: IpAddr, headers: &HeaderMap, trusted: &[IpNet]) -> IpAddr {
    let is_trusted = |ip: IpAddr| trusted.iter().any(|n| n.contains(ip));
    let mut ip = peer.to_canonical();
    if !is_trusted(ip) {
        return ip;
    }
    let hops: Vec<&str> = headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .collect();
    for hop in hops.iter().rev() {
        let Ok(hop) = hop.trim().parse::<IpAddr>() else {
            break;
        };
        ip = hop.to_canonical();
        if !is_trusted(ip) {
            break;
        }
    }
    ip
}

/// Rate limits treat an IPv6 /64 as one client: its holder owns it all.
pub fn ip_bucket(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v) => IpAddr::V6((v.to_bits() & !u128::from(u64::MAX)).into()),
        v4 => v4,
    }
}

/// Whether the request comes from a page of our own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OriginCheck {
    Same,
    /// Neither `Origin` nor `Sec-Fetch-Site`: not a browser's unsafe request.
    Absent,
    Foreign,
}

pub struct Origins {
    /// Exact origins; when empty, `Origin` is compared with `Host`.
    public: Option<String>,
    trusted: Vec<String>,
}

impl Origins {
    pub fn new(public_url: Option<&str>, trusted: &[String]) -> anyhow::Result<Self> {
        let norm = |u: &str| {
            normalize_origin(u).ok_or_else(|| anyhow::anyhow!("not an http(s) origin: {u}"))
        };
        Ok(Self {
            public: public_url.map(norm).transpose()?,
            trusted: trusted.iter().map(|u| norm(u)).collect::<Result<_, _>>()?,
        })
    }

    pub fn check(&self, headers: &HeaderMap) -> OriginCheck {
        let text = |name| headers.get(name).and_then(|v| v.to_str().ok());
        // Set by the browser itself, pages cannot forge it. `Origin` may be
        // `null` on a page of ours that hides its referrer.
        let same_origin = text("sec-fetch-site") == Some("same-origin");
        if let Some(raw) = headers
            .get(header::ORIGIN)
            .filter(|o| !(same_origin && o.as_bytes() == b"null"))
        {
            let origin = raw.to_str().ok().and_then(normalize_origin);
            let Some(origin) = origin else {
                return OriginCheck::Foreign; // includes "null"
            };
            let own = match &self.public {
                Some(p) => *p == origin,
                None => text("host").is_some_and(|host| {
                    origin
                        .split_once("://")
                        .is_some_and(|(_, a)| a.eq_ignore_ascii_case(host))
                }),
            };
            return if own || self.trusted.contains(&origin) {
                OriginCheck::Same
            } else {
                OriginCheck::Foreign
            };
        }
        match headers.contains_key("sec-fetch-site") {
            _ if same_origin => OriginCheck::Same,
            true => OriginCheck::Foreign,
            false => OriginCheck::Absent,
        }
    }
}

/// `scheme://host[:port]` in lower case without the default port.
pub fn normalize_origin(s: &str) -> Option<String> {
    let s = s.trim_end_matches('/').to_ascii_lowercase();
    let (scheme, host) = s.split_once("://")?;
    let default = match scheme {
        "http" => ":80",
        "https" => ":443",
        _ => return None,
    };
    let host = host.strip_suffix(default).unwrap_or(host);
    let ok = !host.is_empty()
        && host.len() <= 255
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-:[]".contains(&b));
    ok.then(|| format!("{scheme}://{host}"))
}

struct Bucket {
    tokens: f64,
    updated: Instant,
    per_min: u32,
}

impl Bucket {
    /// Refills up to `now`. The burst is a sixth of a minute's budget.
    fn refill(&mut self, now: Instant) {
        let rate = f64::from(self.per_min) / 60.0;
        let dt = now.saturating_duration_since(self.updated).as_secs_f64();
        self.tokens = (self.tokens + dt * rate).min(burst(self.per_min));
        self.updated = now;
    }
}

fn burst(per_min: u32) -> f64 {
    (f64::from(per_min) / 6.0).max(1.0)
}

const MAX_TRACKED: usize = 100_000;

/// Drops entries when the map is full: idle ones first, then an arbitrary
/// eighth, so the cost of cleaning is spread over many insertions.
fn make_room<K: Clone + Eq + std::hash::Hash, V>(
    map: &mut HashMap<K, V>,
    mut keep: impl FnMut(&mut V) -> bool,
) {
    if map.len() < MAX_TRACKED {
        return;
    }
    map.retain(|_, v| keep(v));
    if map.len() > MAX_TRACKED / 8 * 7 {
        let drop: Vec<K> = map.keys().take(MAX_TRACKED / 8).cloned().collect();
        for k in drop {
            map.remove(&k);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Client {
    Ip(IpAddr),
    IpHeavy(IpAddr),
    IpTiles(IpAddr),
    /// Requests with a bad cookie or key.
    IpBadAuth(IpAddr),
    User(String),
    UserHeavy(String),
    UserTiles(String),
    Key(String),
    /// Work paid for by its size: see [`crate::auth::Toll`].
    IpWork(IpAddr),
    UserWork(String),
    KeyWork(String),
    /// Track points of an organization.
    Points(String),
}

/// Token buckets in memory; every server node counts for itself.
#[derive(Default)]
pub struct RateLimiter {
    buckets: Mutex<HashMap<Client, Bucket>>,
}

impl RateLimiter {
    /// Takes a token or says how many seconds to wait. 0 per minute = no limit.
    pub fn take(&self, client: Client, per_min: u32) -> Result<(), u64> {
        self.take_at(client, per_min, 1.0, Instant::now())
    }

    /// Whether a token is left, without taking it.
    pub fn peek(&self, client: Client, per_min: u32) -> Result<(), u64> {
        self.take_at(client, per_min, 0.0, Instant::now())
    }

    /// Whether nothing is owed after [`RateLimiter::charge`], else how many
    /// seconds to wait.
    pub fn owes_nothing(&self, client: Client, per_min: u32) -> Result<(), u64> {
        self.charge_at(client, per_min, 0.0, Instant::now())
    }

    /// Takes tokens for what has been done already, also those that are not
    /// there: the next request has to wait, but never more than a minute.
    pub fn charge(&self, client: Client, per_min: u32, n: f64) {
        let _ = self.charge_at(client, per_min, n, Instant::now());
    }

    fn charge_at(&self, client: Client, per_min: u32, n: f64, now: Instant) -> Result<(), u64> {
        if per_min == 0 {
            return Ok(());
        }
        let _ = self.take_at(client.clone(), per_min, 0.0, now);
        let mut map = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        let Some(b) = map.get_mut(&client) else {
            return Ok(());
        };
        b.tokens = (b.tokens - n).max(-f64::from(per_min));
        if b.tokens > 0.0 {
            return Ok(());
        }
        let wait = -b.tokens * 60.0 / f64::from(per_min);
        Err((wait.ceil() as u64).max(1))
    }

    fn take_at(&self, client: Client, per_min: u32, n: f64, now: Instant) -> Result<(), u64> {
        if per_min == 0 {
            return Ok(());
        }
        let mut map = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        if !map.contains_key(&client) {
            make_room(&mut map, |b| {
                b.refill(now);
                b.tokens < burst(b.per_min)
            });
        }
        let b = map.entry(client).or_insert(Bucket {
            tokens: burst(per_min),
            updated: now,
            per_min,
        });
        b.per_min = per_min;
        b.refill(now);
        if b.tokens >= 1.0 {
            b.tokens -= n;
            Ok(())
        } else {
            let wait = (1.0 - b.tokens) * 60.0 / f64::from(per_min);
            Err(wait.ceil() as u64)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Guesser {
    Ip(IpAddr),
    /// A browser that has signed in to this account before.
    Device([u8; 16]),
    /// Somebody who knows the password of an account and tries codes.
    Code([u8; 16]),
}

struct Failures {
    count: u32,
    last: Instant,
    until: Instant,
}

/// Slows password guessing down per address, never per account: nobody can
/// lock someone else out by failing on purpose. A browser that has signed in
/// before (device cookie) is counted separately, so a guesser behind the
/// same address does not block it either.
pub struct GuessThrottle {
    free: u32,
    map: Mutex<HashMap<Guesser, Failures>>,
}

const FORGET: Duration = Duration::from_secs(3600);

impl GuessThrottle {
    pub fn new(free: u32) -> Self {
        Self {
            free: free.max(1),
            map: Mutex::default(),
        }
    }

    /// Reserves an attempt *before* the password is checked, so parallel
    /// requests cannot slip through. Undo with [`GuessThrottle::success`].
    pub fn attempt(&self, who: &Guesser) -> Result<(), u64> {
        self.attempt_at(who, Instant::now())
    }

    fn attempt_at(&self, who: &Guesser, now: Instant) -> Result<(), u64> {
        let mut map = self.map.lock().unwrap_or_else(|e| e.into_inner());
        if !map.contains_key(who) {
            make_room(&mut map, |f| now.saturating_duration_since(f.last) < FORGET);
        }
        let f = map.entry(who.clone()).or_insert(Failures {
            count: 0,
            last: now,
            until: now,
        });
        if now < f.until {
            return Err((f.until - now).as_secs() + 1);
        }
        if now.saturating_duration_since(f.last) >= FORGET {
            f.count = 0;
        }
        f.count += 1;
        f.last = now;
        if f.count >= self.free {
            // 2, 4, 8 … seconds, at most a quarter of an hour.
            let secs = 2u64 << (f.count - self.free).min(9);
            f.until = now + Duration::from_secs(secs.min(900));
        }
        Ok(())
    }

    /// Takes back the attempt that succeeded. Earlier failures stay: a
    /// guesser must not reset the count by signing in to an own account.
    pub fn success(&self, who: &Guesser) {
        let mut map = self.map.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(f) = map.get_mut(who) {
            f.count = f.count.saturating_sub(1);
            f.until = f.last;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn work_is_paid_for_afterwards() {
        let l = RateLimiter::default();
        let start = Instant::now();
        let who = || Client::UserWork("a".into());
        let after = |secs| start + Duration::from_secs(secs);
        // 60 per minute: a burst of 10. Small things are never in the way.
        for _ in 0..1000 {
            assert_eq!(l.charge_at(who(), 60, 0.001, start), Ok(()));
        }
        // One may be larger than all there is, and then it is paid off.
        assert_eq!(l.charge_at(who(), 60, 19.0, start), Err(10));
        assert_eq!(l.charge_at(who(), 60, 0.0, after(5)), Err(5));
        assert_eq!(l.charge_at(who(), 60, 0.0, after(11)), Ok(()));
        assert_eq!(l.charge_at(who(), 60, 1e9, after(11)), Err(60));
        assert_eq!(l.charge_at(who(), 0, 1e9, after(11)), Ok(()));
        // The search of the same person is another matter.
        assert_eq!(
            l.take_at(Client::UserHeavy("a".into()), 60, 1.0, start),
            Ok(())
        );
    }

    #[test]
    fn networks() {
        let n: IpNet = "10.0.0.0/8".parse().unwrap();
        assert!(n.contains(ip("10.255.1.1")) && !n.contains(ip("11.0.0.1")));
        assert!(n.contains(ip("::ffff:10.1.1.1")));
        let all: IpNet = "0.0.0.0/0".parse().unwrap();
        assert!(all.contains(ip("1.2.3.4")) && !all.contains(ip("::1")));
        let v6: IpNet = "2001:db8::/32".parse().unwrap();
        assert!(v6.contains(ip("2001:db8:1::1")) && !v6.contains(ip("2001:db9::1")));
        for bad in ["10.0.0.0/33", "x", "::1/129", "1.2.3.4/", "1.2.3.4/-1"] {
            assert!(bad.parse::<IpNet>().is_err(), "{bad}");
        }
    }

    #[test]
    fn forwarded_for_is_believed_only_from_proxies() {
        let trusted = ["10.0.0.0/8".parse().unwrap()];
        let mut h = HeaderMap::new();
        h.append(
            "x-forwarded-for",
            "6.6.6.6, 203.0.113.7, 10.0.0.2".parse().unwrap(),
        );
        assert_eq!(client_ip(ip("9.9.9.9"), &h, &trusted), ip("9.9.9.9"));
        assert_eq!(client_ip(ip("10.0.0.1"), &h, &trusted), ip("203.0.113.7"));
        h.append("x-forwarded-for", "garbage".parse().unwrap());
        assert_eq!(client_ip(ip("10.0.0.1"), &h, &trusted), ip("10.0.0.1"));
    }

    #[test]
    fn origins() {
        let h = |list: &[(&'static str, &str)]| {
            let mut m = HeaderMap::new();
            for (k, v) in list {
                m.insert(*k, v.parse().unwrap());
            }
            m
        };
        let by_host = Origins::new(None, &["http://localhost:9210".into()]).unwrap();
        let check = |l: &[(&'static str, &str)]| by_host.check(&h(l));
        assert_eq!(
            check(&[("host", "a.kz"), ("origin", "https://a.kz")]),
            OriginCheck::Same
        );
        assert_eq!(
            check(&[("host", "a.kz"), ("origin", "http://localhost:9210")]),
            OriginCheck::Same
        );
        for bad in [
            "null",
            "https://evil.kz",
            "https://a.kz.evil.kz",
            "https://a.kz:444",
        ] {
            assert_eq!(
                check(&[("host", "a.kz"), ("origin", bad)]),
                OriginCheck::Foreign,
                "{bad}"
            );
        }
        for (site, want) in [
            ("same-origin", OriginCheck::Same),
            ("cross-site", OriginCheck::Foreign),
        ] {
            let h = [
                ("host", "a.kz"),
                ("origin", "null"),
                ("sec-fetch-site", site),
            ];
            assert_eq!(check(&h), want);
        }
        assert_eq!(check(&[("host", "a.kz")]), OriginCheck::Absent);
        assert_eq!(
            check(&[("sec-fetch-site", "cross-site")]),
            OriginCheck::Foreign
        );
        let exact = Origins::new(Some("https://maps.kz/"), &[]).unwrap();
        // With a public URL a forged Host does not help.
        assert_eq!(
            exact.check(&h(&[("host", "evil.kz"), ("origin", "https://evil.kz")])),
            OriginCheck::Foreign
        );
        assert_eq!(
            exact.check(&h(&[("host", "x"), ("origin", "https://maps.kz")])),
            OriginCheck::Same
        );
        assert!(Origins::new(Some("maps.kz"), &[]).is_err());
    }

    #[test]
    fn buckets_refill_and_stay_bounded() {
        let l = RateLimiter::default();
        let t = Instant::now();
        let c = || Client::User("u".into());
        for _ in 0..10 {
            l.take_at(c(), 60, 1.0, t).unwrap();
        }
        assert_eq!(l.take_at(c(), 60, 1.0, t), Err(1));
        l.take_at(c(), 60, 1.0, t + Duration::from_secs(1)).unwrap();
        assert!(l.take_at(c(), 60, 1.0, t + Duration::from_secs(1)).is_err());
        for i in 0..(MAX_TRACKED as u32 + 5000) {
            let _ = l.take_at(Client::Ip(IpAddr::V4(i.into())), 60, 1.0, t);
        }
        assert!(l.buckets.lock().unwrap().len() <= MAX_TRACKED);
    }

    #[test]
    fn guessing_slows_down_and_success_does_not_reset_it() {
        let t = GuessThrottle::new(3);
        let a = Guesser::Ip(ip("203.0.113.1"));
        let now = Instant::now();
        for _ in 0..3 {
            t.attempt_at(&a, now).unwrap();
        }
        assert_eq!(t.attempt_at(&a, now), Err(3));
        assert!(
            t.attempt_at(&Guesser::Ip(ip("203.0.113.2")), now).is_ok(),
            "others are not affected"
        );
        assert!(t.attempt_at(&Guesser::Device([1; 16]), now).is_ok());
        let later = now + Duration::from_secs(3);
        t.attempt_at(&a, later).unwrap(); // the 4th waits longer
        assert_eq!(t.attempt_at(&a, later), Err(5));
        let later = later + Duration::from_secs(5);
        t.attempt_at(&a, later).unwrap();
        t.success(&a);
        t.attempt_at(&a, later).unwrap();
        assert!(t.attempt_at(&a, later).is_err(), "old failures still count");
        assert!(t.attempt_at(&a, later + FORGET * 2).is_ok());
    }
}
