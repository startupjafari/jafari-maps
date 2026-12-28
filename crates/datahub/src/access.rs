//! Tokens for reading the repository. The hub keeps only their hashes, in a
//! small text file that is read for every request: a revoked token stops
//! working at once, and nothing has to be restarted.

use anyhow::{Context, Result, bail, ensure};
use axum::extract::Request;
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use clitext::tr;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

/// In the directory of the hub. A directory of its own: a container is given
/// it whole, because the file is replaced and not written to.
pub const FILE: &str = "access/tokens";
const HEAD: &str = "# Readers of the repository: name, day, hash of the token.\n";
/// Says what it is when it is found in a place where it should not be.
const PREFIX: &str = "jmh_";
const MAX_FILE: u64 = 1 << 20;

/// Wrong tokens that one address may send in [`PERIOD`].
const ATTEMPTS: u32 = 10;
const PERIOD: Duration = Duration::from_secs(60);
/// Addresses remembered; more than this at once is an attack from a network.
const ADDRESSES: usize = 10_000;

#[derive(Clone, Debug)]
pub struct Token {
    pub name: String,
    /// The day it was made, `2026-12-24`.
    pub created: String,
    hash: blake3::Hash,
}

fn name_ok(name: &str) -> bool {
    let ok = |b: u8| b.is_ascii_alphanumeric() || b"._-".contains(&b);
    (1..=64).contains(&name.len()) && name.bytes().all(ok)
}

/// A line that cannot be read is an error: left out, it would look like a
/// revoked token.
pub fn read(file: &Path) -> Result<Vec<Token>> {
    let what = || file.display().to_string();
    let mut text = String::new();
    let n = std::fs::File::open(file)
        .with_context(what)?
        .take(MAX_FILE + 1)
        .read_to_string(&mut text)
        .with_context(what)?;
    let path = file.display();
    ensure!(
        n as u64 <= MAX_FILE,
        tr!(kk: "{path} тым үлкен", ru: "{path} слишком велик", en: "{path} is too large")
    );
    let mut out: Vec<Token> = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        let token = match words[..] {
            [name, created, hash] if name_ok(name) => {
                blake3::Hash::from_hex(hash).ok().map(|hash| Token {
                    name: name.into(),
                    created: created.into(),
                    hash,
                })
            }
            _ => None,
        };
        // Not the line itself: somebody may have put a token there.
        let n = i + 1;
        let token = token.with_context(|| tr!(
            kk: "{path}: {n}-жол қате", ru: "{path}: негодная строка {n}", en: "{path}: bad line {n}"))?;
        let name = &token.name;
        ensure!(
            out.iter().all(|t| t.name != *name),
            tr!(kk: "{path}: {name} екі рет жазылған", ru: "{path}: {name} записан дважды",
                en: "{path}: {name} is there twice")
        );
        out.push(token);
    }
    Ok(out)
}

/// Changes the file under a lock and replaces it whole.
fn change<T>(file: &Path, f: impl FnOnce(&mut Vec<Token>) -> Result<T>) -> Result<T> {
    let dir = match file.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    };
    let what = || dir.display().to_string();
    std::fs::create_dir_all(dir).with_context(what)?;
    let lock = std::fs::File::open(dir).with_context(what)?;
    lock.lock().with_context(what)?;
    let mut list = if file.exists() {
        read(file)?
    } else {
        Vec::new()
    };
    let out = f(&mut list)?;
    let mut new = tempfile::NamedTempFile::new_in(dir).with_context(what)?;
    new.write_all(HEAD.as_bytes())?;
    for t in &list {
        writeln!(new, "{} {} {}", t.name, t.created, t.hash.to_hex())?;
    }
    new.as_file().sync_all()?;
    new.persist(file)
        .with_context(|| file.display().to_string())?;
    Ok(out)
}

/// Makes a token. It is returned once and cannot be found out later.
pub fn create(file: &Path, name: &str) -> Result<Zeroizing<String>> {
    ensure!(
        name_ok(name),
        tr!(
            kk: "атауы — 64 таңбаға дейінгі латын әріптері, цифрлар, нүктелер, сызықшалар",
            ru: "имя — до 64 латинских букв, цифр, точек, дефисов",
            en: "the name is up to 64 latin letters, digits, dots, dashes")
    );
    let mut raw = Zeroizing::new([0u8; 32]);
    getrandom::fill(raw.as_mut_slice()).context("the system random source failed")?;
    let token = Zeroizing::new(format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(*raw)));
    change(file, |list| {
        if list.iter().any(|t| t.name == name) {
            bail!(tr!(
                kk: "{name} токені бар: алдымен оны жарамсыз етіңіз",
                ru: "токен {name} уже есть: сначала отзовите его",
                en: "there is a token {name} already: revoke it first"));
        }
        list.push(Token {
            name: name.into(),
            created: geobuild::manifest::now().chars().take(10).collect(),
            // 256 random bits: a slow hash would add nothing.
            hash: blake3::hash(token.as_bytes()),
        });
        Ok(())
    })?;
    Ok(token)
}

/// Whether there was such a token. The file stays, also without tokens: then
/// nobody may read the repository.
pub fn revoke(file: &Path, name: &str) -> Result<bool> {
    if !file.exists() {
        return Ok(false);
    }
    change(file, |list| {
        let before = list.len();
        list.retain(|t| t.name != name);
        Ok(list.len() != before)
    })
}

/// Who a connection comes from; set by [`crate::listen::run`].
#[derive(Clone, Copy, Debug)]
pub struct Peer(pub IpAddr);

struct Attempts {
    first: Instant,
    wrong: u32,
}

/// Decides on every request for the repository.
pub struct Gate {
    file: PathBuf,
    /// Tokens are asked for. Once they were, a missing file does not open the
    /// repository.
    closed: AtomicBool,
    attempts: Mutex<HashMap<IpAddr, Attempts>>,
}

#[derive(Debug, PartialEq, Eq)]
enum Refusal {
    /// No token, or a wrong one.
    Unauthorized,
    /// Too many wrong ones; ask again after that.
    Limited(Duration),
    /// The file of tokens cannot be read.
    Broken,
}

impl Gate {
    /// `required`: the file has to be there. Otherwise the repository is open
    /// until the file appears.
    pub fn open(file: PathBuf, required: bool) -> Result<Arc<Self>> {
        let closed = required || file.exists();
        if closed {
            read(&file)?;
        }
        Ok(Arc::new(Self {
            file,
            closed: closed.into(),
            attempts: Mutex::default(),
        }))
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Relaxed)
    }

    fn check(&self, ip: IpAddr, h: &HeaderMap, now: Instant) -> Result<(), Refusal> {
        if !self.is_closed() {
            if !self.file.exists() {
                return Ok(());
            }
            self.closed.store(true, Ordering::Relaxed);
        }
        let given = h
            .get(header::AUTHORIZATION)
            .and_then(|v| v.as_bytes().split_at_checked(7))
            .filter(|(scheme, _)| scheme.eq_ignore_ascii_case(b"bearer "))
            .map(|(_, token)| token.trim_ascii());
        // Asking without a token is not guessing one.
        let Some(given) = given else {
            return Err(Refusal::Unauthorized);
        };
        let list = read(&self.file).map_err(|e| {
            tracing::error!(error = format!("{e:#}"), "the tokens cannot be read");
            Refusal::Broken
        })?;
        let hash = blake3::hash(given);
        // Hashes compare in constant time, and all of them are compared.
        let mut known = None;
        for t in &list {
            if t.hash == hash {
                known = Some(&t.name);
            }
        }
        // The token first and the limit after it: behind one proxy all readers
        // have one address, and a stranger there must not shut the others out.
        // A right token is not a guess, and looking at a wrong one costs a hash.
        let Some(name) = known else {
            let ip = network(ip);
            self.limited(ip, now)?;
            self.wrong(ip, now);
            return Err(Refusal::Unauthorized);
        };
        tracing::debug!(token = %name, "a request with a token");
        Ok(())
    }

    fn attempts(&self) -> std::sync::MutexGuard<'_, HashMap<IpAddr, Attempts>> {
        self.attempts.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn limited(&self, ip: IpAddr, now: Instant) -> Result<(), Refusal> {
        let all = self.attempts();
        let Some(a) = all.get(&ip).filter(|a| a.wrong >= ATTEMPTS) else {
            return Ok(());
        };
        match PERIOD.checked_sub(now.saturating_duration_since(a.first)) {
            Some(left) if !left.is_zero() => Err(Refusal::Limited(left)),
            _ => Ok(()),
        }
    }

    fn wrong(&self, ip: IpAddr, now: Instant) {
        let mut all = self.attempts();
        let old = |a: &Attempts| now.saturating_duration_since(a.first) >= PERIOD;
        if all.len() >= ADDRESSES && !all.contains_key(&ip) {
            all.retain(|_, a| !old(a));
            if all.len() >= ADDRESSES {
                all.clear();
            }
        }
        let a = all.entry(ip).or_insert(Attempts {
            first: now,
            wrong: 0,
        });
        if old(a) {
            *a = Attempts {
                first: now,
                wrong: 0,
            };
        }
        a.wrong += 1;
        if a.wrong == ATTEMPTS {
            tracing::warn!(%ip, "too many wrong tokens from one address");
        }
    }
}

/// One subscriber has a whole /64 of IPv6.
fn network(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V6(v6) => Ipv6Addr::from_bits(v6.to_bits() >> 64 << 64).into(),
        v4 => v4,
    }
}

/// The layer in front of the files of the repository.
pub async fn guard(gate: Arc<Gate>, request: Request, next: Next) -> Response {
    let peer = request.extensions().get::<Peer>().copied();
    // Without it all share one limit; the repository stays closed.
    let ip = peer.map_or(Ipv6Addr::UNSPECIFIED.into(), |p| p.0);
    let r = {
        let gate = gate.clone();
        let headers = request.headers().clone();
        tokio::task::spawn_blocking(move || gate.check(ip, &headers, Instant::now())).await
    };
    match r.unwrap_or(Err(Refusal::Broken)) {
        Ok(()) => next.run(request).await,
        Err(Refusal::Unauthorized) => (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, "Bearer realm=\"jmaps-hub\"")],
        )
            .into_response(),
        Err(Refusal::Limited(after)) => (
            StatusCode::TOO_MANY_REQUESTS,
            [(header::RETRY_AFTER, (after.as_secs() + 1).to_string())],
        )
            .into_response(),
        Err(Refusal::Broken) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: IpAddr = IpAddr::V4(std::net::Ipv4Addr::LOCALHOST);

    fn bearer(token: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        let v = format!("Bearer {token}").parse().unwrap();
        h.insert(header::AUTHORIZATION, v);
        h
    }

    #[test]
    fn tokens_are_made_and_revoked_without_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(FILE);
        let gate = Gate::open(file.clone(), false).unwrap();
        let now = Instant::now();
        let ask = |h: &HeaderMap| gate.check(HOME, h, now);
        assert_eq!(ask(&HeaderMap::new()), Ok(()));

        let a = create(&file, "almaty").unwrap();
        let b = create(&file, "astana").unwrap();
        assert!(a.starts_with(PREFIX) && a.len() == 47 && a != b);
        assert!(create(&file, "almaty").is_err());
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(!text.contains(&a[4..]) && !text.contains(&b[4..]));

        assert_eq!(ask(&HeaderMap::new()), Err(Refusal::Unauthorized));
        assert_eq!(ask(&bearer(&a)), Ok(()));
        assert_eq!(ask(&bearer(&b)), Ok(()));
        assert_eq!(ask(&bearer(&a[..46])), Err(Refusal::Unauthorized));

        assert!(revoke(&file, "almaty").unwrap() && !revoke(&file, "almaty").unwrap());
        assert_eq!(ask(&bearer(&a)), Err(Refusal::Unauthorized));
        assert_eq!(ask(&bearer(&b)), Ok(()));
        // The last one is gone, and still nobody comes in.
        assert!(revoke(&file, "astana").unwrap());
        assert_eq!(ask(&bearer(&b)), Err(Refusal::Unauthorized));
        assert_eq!(ask(&HeaderMap::new()), Err(Refusal::Unauthorized));
        std::fs::remove_file(&file).unwrap();
        assert_eq!(ask(&HeaderMap::new()), Err(Refusal::Unauthorized));
        assert_eq!(ask(&bearer(&b)), Err(Refusal::Broken));
    }

    #[test]
    fn guessing_is_limited_by_address() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("tokens");
        let good = create(&file, "a").unwrap();
        let gate = Gate::open(file, true).unwrap();
        let start = Instant::now();
        let other: IpAddr = "192.0.2.7".parse().unwrap();
        for _ in 0..ATTEMPTS {
            // Without a token nothing is guessed.
            assert!(gate.check(HOME, &HeaderMap::new(), start).is_err());
            let r = gate.check(HOME, &bearer("jmh_wrong"), start);
            assert_eq!(r, Err(Refusal::Unauthorized));
        }
        let wrong = |now| gate.check(HOME, &bearer("jmh_wrong"), now);
        assert_eq!(wrong(start), Err(Refusal::Limited(PERIOD)));
        // Others behind the same proxy read on, and that forgives nothing.
        assert_eq!(gate.check(HOME, &bearer(&good), start), Ok(()));
        assert_eq!(wrong(start), Err(Refusal::Limited(PERIOD)));
        assert_eq!(gate.check(other, &bearer(&good), start), Ok(()));
        let later = start + PERIOD;
        // The count starts anew.
        assert_eq!(wrong(later), Err(Refusal::Unauthorized));
        assert_eq!(gate.check(HOME, &bearer(&good), later), Ok(()));
    }

    #[test]
    fn one_network_of_ipv6_is_one_guesser() {
        let n = |s: &str| network(s.parse().unwrap());
        assert_eq!(n("2001:db8::1"), n("2001:db8::ffff:2"));
        assert_ne!(n("2001:db8::1"), n("2001:db8:0:1::1"));
        assert_eq!(n("::ffff:192.0.2.1"), n("192.0.2.1"));
    }

    #[test]
    fn the_memory_for_addresses_is_limited() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("tokens");
        create(&file, "a").unwrap();
        let gate = Gate::open(file, true).unwrap();
        let now = Instant::now();
        for i in 0..ADDRESSES as u32 + 5 {
            gate.wrong(std::net::Ipv4Addr::from_bits(i).into(), now);
        }
        assert!(gate.attempts().len() <= ADDRESSES);
    }

    #[test]
    fn a_damaged_file_opens_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("tokens");
        assert!(Gate::open(file.clone(), true).is_err());
        let hash = "0".repeat(64);
        for bad in [
            "name".to_owned(),
            format!("name 2026-12-24 {}", &hash[1..]),
            format!("na/me 2026-12-24 {hash}"),
            format!("a 2026-12-24 {hash}\na 2026-12-24 {hash}"),
            format!("a 2026-12-24 {hash} more"),
            "#".repeat(MAX_FILE as usize + 1),
        ] {
            std::fs::write(&file, &bad).unwrap();
            assert!(read(&file).is_err(), "{:.80}", bad);
            assert!(Gate::open(file.clone(), false).is_err());
            assert!(create(&file, "b").is_err());
        }
        std::fs::write(&file, [0xff, 0xfe]).unwrap();
        assert!(read(&file).is_err());
        std::fs::write(&file, format!("# x\n\n  a 2026-12-24 {hash}\r\n")).unwrap();
        assert_eq!(read(&file).unwrap().len(), 1);
    }
}
