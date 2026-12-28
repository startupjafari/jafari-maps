//! Which addresses a request may go to.

use super::NetError;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

fn v4_in(ip: Ipv4Addr, net: [u8; 4], prefix: u32) -> bool {
    (ip.to_bits() ^ u32::from_be_bytes(net)) >> (32 - prefix) == 0
}

/// Networks of the IANA special-purpose registry that are not the Internet.
fn public_v4(ip: Ipv4Addr) -> bool {
    const SPECIAL: [([u8; 4], u32); 15] = [
        ([0, 0, 0, 0], 8),
        ([10, 0, 0, 0], 8),
        ([100, 64, 0, 0], 10), // carrier NAT, metadata of Alibaba Cloud
        ([127, 0, 0, 0], 8),
        ([169, 254, 0, 0], 16), // link-local, metadata of clouds
        ([172, 16, 0, 0], 12),
        ([192, 0, 0, 0], 24),
        ([192, 0, 2, 0], 24),
        ([192, 88, 99, 0], 24), // 6to4 relays
        ([192, 168, 0, 0], 16),
        ([198, 18, 0, 0], 15), // benchmarks
        ([198, 51, 100, 0], 24),
        ([203, 0, 113, 0], 24),
        ([224, 0, 0, 0], 4), // multicast
        ([240, 0, 0, 0], 4), // reserved and broadcast
    ];
    !SPECIAL.iter().any(|(net, p)| v4_in(ip, *net, *p))
}

/// An IPv4 address that a relay takes out of the IPv6 one.
fn embedded(ip: Ipv6Addr) -> Option<Ipv4Addr> {
    let s = ip.segments();
    let pair = |a: u16, b: u16| Ipv4Addr::from_bits(u32::from(a) << 16 | u32::from(b));
    match s {
        [0, 0, 0, 0, 0, 0xffff, a, b] => Some(pair(a, b)),
        [0x64, 0xff9b, 0, 0, 0, 0, a, b] => Some(pair(a, b)), // NAT64
        [0x2002, a, b, ..] => Some(pair(a, b)),               // 6to4
        _ => None,
    }
}

pub fn is_public(ip: IpAddr) -> bool {
    let ip = match ip {
        IpAddr::V4(ip) => return public_v4(ip),
        IpAddr::V6(ip) => ip,
    };
    if let Some(v4) = embedded(ip) {
        return public_v4(v4);
    }
    let s = ip.segments();
    // Only global unicast; this leaves out ::/8, ULA, link-local, multicast.
    s[0] & 0xe000 == 0x2000
        && !(s[0] == 0x2001 && s[1] < 0x200) // Teredo, ORCHID, benchmarks
        && !(s[0] == 0x2001 && s[1] == 0xdb8)
        && !(s[0] == 0x3fff && s[1] < 0x1000)
}

/// Whether the address is in one of the networks of the organization. Never
/// for link-local (metadata of clouds), multicast and "this host".
pub fn is_internal(ip: IpAddr, nets: &[(IpAddr, u8)]) -> bool {
    let ip = ip.to_canonical();
    let never = match ip {
        IpAddr::V4(v) => {
            v4_in(v, [0; 4], 8) || v.is_link_local() || v.is_multicast() || v.is_broadcast()
        }
        IpAddr::V6(v) => {
            v.is_unspecified()
                || v.is_multicast()
                || v.is_unicast_link_local()
                || embedded(v).is_some()
                || v == Ipv6Addr::new(0xfd00, 0xec2, 0, 0, 0, 0, 0, 0x254)
        }
    };
    !never
        && nets.iter().any(|(net, prefix)| match (*net, ip) {
            (IpAddr::V4(n), IpAddr::V4(ip)) => {
                let shift = 32u32.saturating_sub((*prefix).into());
                (n.to_bits() ^ ip.to_bits()).checked_shr(shift).unwrap_or(0) == 0
            }
            (IpAddr::V6(n), IpAddr::V6(ip)) => {
                let shift = 128u32.saturating_sub((*prefix).into());
                (n.to_bits() ^ ip.to_bits()).checked_shr(shift).unwrap_or(0) == 0
            }
            _ => false,
        })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Host {
    Ip(IpAddr),
    /// Lower case, without the final dot.
    Name(String),
}

/// A parsed address. The client gets only what [`Url::text`] puts together
/// from the parts, so both cannot understand it differently.
#[derive(Clone, PartialEq, Eq)]
pub struct Url {
    pub https: bool,
    pub host: Host,
    pub port: u16,
    /// Path and query, starts with `/`.
    path: String,
}

impl Url {
    pub fn parse(s: &str) -> Result<Self, NetError> {
        let bad = NetError::BadAddress;
        if s.len() > 8192 || s.bytes().any(|b| b < b' ' || b == 0x7f) {
            return Err(bad);
        }
        let (scheme, rest) = s.split_once("://").ok_or(NetError::BadAddress)?;
        let https = match scheme.to_ascii_lowercase().as_str() {
            "https" => true,
            "http" => false,
            _ => return Err(bad),
        };
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (authority, path) = rest.split_at(end);
        // Everything unusual here is refused: `user@`, `%`, `\`, zones.
        let (host, port) = match authority.strip_prefix('[') {
            Some(v6) => {
                let (host, port) = v6.split_once(']').ok_or(NetError::BadAddress)?;
                let ip: Ipv6Addr = host.parse().map_err(|_| NetError::BadAddress)?;
                (Host::Ip(ip.into()), port)
            }
            None => {
                let at = authority.find(':').unwrap_or(authority.len());
                let (host, port) = authority.split_at(at);
                (parse_host(host).ok_or(NetError::BadAddress)?, port)
            }
        };
        let port = match port.strip_prefix(':') {
            None if port.is_empty() => {
                if https {
                    443
                } else {
                    80
                }
            }
            Some(p) if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) => {
                p.parse().ok().filter(|p| *p != 0).ok_or(bad)?
            }
            _ => return Err(bad),
        };
        Ok(Self {
            https,
            host,
            port,
            path: escape(path),
        })
    }

    /// The address of a `Location` header.
    pub fn join(&self, location: &str) -> Result<Self, NetError> {
        let location = location.trim();
        let scheme = if self.https { "https" } else { "http" };
        let head = location.split(['/', '?', '#']).next().unwrap_or("");
        if head.contains(':') {
            return Self::parse(location);
        }
        if location.starts_with("//") {
            return Self::parse(&format!("{scheme}:{location}"));
        }
        let own = self.path.split('?').next().unwrap_or("/");
        let path = if location.starts_with('/') {
            location.to_owned()
        } else if location.is_empty() || location.starts_with(['?', '#']) {
            format!("{own}{location}")
        } else {
            let dir = own.rfind('/').map_or("/", |i| &own[..=i]);
            format!("{dir}{location}")
        };
        if path.len() > 8192 || path.bytes().any(|b| b < b' ' || b == 0x7f) {
            return Err(NetError::BadAddress);
        }
        Ok(Self {
            path: escape(&path),
            ..self.clone()
        })
    }

    pub fn same_server(&self, other: &Self) -> bool {
        (self.https, &self.host, self.port) == (other.https, &other.host, other.port)
    }

    pub fn text(&self) -> String {
        let scheme = if self.https { "https" } else { "http" };
        let (host, port) = (self.host_text(), self.port);
        if port == if self.https { 443 } else { 80 } {
            format!("{scheme}://{host}{}", self.path)
        } else {
            format!("{scheme}://{host}:{port}{}", self.path)
        }
    }

    pub fn host_text(&self) -> String {
        match &self.host {
            Host::Ip(IpAddr::V6(ip)) => format!("[{ip}]"),
            Host::Ip(ip) => ip.to_string(),
            Host::Name(n) => n.clone(),
        }
    }
}

pub fn parse_host(s: &str) -> Option<Host> {
    let s = s.strip_suffix('.').unwrap_or(s).to_ascii_lowercase();
    if let Ok(ip) = s.parse::<Ipv4Addr>() {
        return Some(Host::Ip(ip.into()));
    }
    let label = |l: &str| {
        (1..=63).contains(&l.len())
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    };
    let last = s.rsplit('.').next()?;
    // `127.1`, `2130706433`, `0177.0.0.1`, `0x7f000001`: resolvers take these
    // for IPv4, and no real name ends in a number.
    let number = last.bytes().all(|b| b.is_ascii_digit())
        || last
            .strip_prefix("0x")
            .is_some_and(|h| h.bytes().all(|b| b.is_ascii_hexdigit()));
    (s.len() <= 253 && s.split('.').all(label) && !number).then_some(Host::Name(s))
}

/// Path and query without the fragment; characters the client would refuse
/// become `%XX`.
fn escape(s: &str) -> String {
    let s = s.split('#').next().unwrap_or("");
    let mut out = String::with_capacity(s.len() + 1);
    if !s.starts_with('/') {
        out.push('/');
    }
    for b in s.bytes() {
        if b <= b' ' || b >= 0x7f || b"\"<>\\^`{|}".contains(&b) {
            out.push_str(&format!("%{b:02X}"));
        } else {
            out.push(b.into());
        }
    }
    out
}

/// Services where an HTTP request does harm or has no sense.
const SERVICE_PORTS: [u16; 32] = [
    21, 22, 23, 25, 53, 69, 88, 110, 111, 135, 137, 138, 139, 143, 161, 389, 445, 465, 514, 587,
    636, 873, 993, 995, 1433, 1521, 2049, 3306, 3389, 5432, 6379, 11211,
];

/// What can be said without resolving the name.
pub fn check(url: &Url, internal: bool, nets: &[(IpAddr, u8)]) -> Result<(), NetError> {
    let ok = if internal {
        !SERVICE_PORTS.contains(&url.port)
            && match &url.host {
                Host::Ip(ip) => is_internal(*ip, nets),
                Host::Name(_) => !nets.is_empty(),
            }
    } else {
        url.https
            && url.port == 443
            && match &url.host {
                Host::Ip(ip) => is_public(*ip),
                // Names that never belong to the Internet. The check after
                // resolving covers them too, but a gateway resolves itself.
                Host::Name(n) => {
                    let top = n.rsplit('.').next().unwrap_or("");
                    n.contains('.')
                        && !["localhost", "local", "internal", "lan", "corp", "intranet"]
                            .contains(&top)
                        && !n.ends_with(".home.arpa")
                }
            }
    };
    ok.then_some(()).ok_or(NetError::AddressForbidden)
}
