//! Encryption at rest, passwords and random secrets. Only published
//! implementations are used here: XChaCha20-Poly1305 and argon2id from
//! RustCrypto, BLAKE3.

use crate::config::KeySource;
use anyhow::{Context, bail, ensure};
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use std::io::Write;
use std::path::Path;
use std::sync::OnceLock;
use zeroize::Zeroizing;

pub fn random<const N: usize>() -> [u8; N] {
    let mut b = [0; N];
    // Without a system random source no secret can be made at all.
    getrandom::fill(&mut b).expect("the system random source failed");
    b
}

/// 256 random bits, URL-safe.
pub fn new_token() -> String {
    URL_SAFE_NO_PAD.encode(random::<32>())
}

/// Id of a stored object.
pub fn new_id() -> String {
    hex(&random::<16>())
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

/// Tokens carry 256 random bits, so a plain fast hash is enough for them.
pub fn token_hash(token: &str) -> [u8; 32] {
    *blake3::hash(token.as_bytes()).as_bytes()
}

struct Key {
    id: u32,
    secret: Zeroizing<[u8; 32]>,
}

/// All known keys. The last one encrypts, all of them decrypt.
pub struct Keyring(Vec<Key>);

const FORMAT: u8 = 1;
const HEAD: usize = 1 + 4 + 24;

impl Keyring {
    pub fn parse(text: &str) -> anyhow::Result<Self> {
        let mut keys: Vec<Key> = Vec::new();
        for line in text.split([',', '\n']).map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (id, secret) = line.split_once(':').context("expected <id>:<base64 key>")?;
            let id = id.parse().context("the key id is not a number")?;
            let raw = Zeroizing::new(
                STANDARD
                    .decode(secret.trim())
                    .ok()
                    .context("the key is not base64")?,
            );
            let secret: [u8; 32] = raw
                .as_slice()
                .try_into()
                .context("the key must be 32 bytes")?;
            ensure!(keys.iter().all(|k| k.id != id), "key id {id} is repeated");
            keys.push(Key {
                id,
                secret: Zeroizing::new(secret),
            });
        }
        ensure!(!keys.is_empty(), "no encryption keys");
        Ok(Self(keys))
    }

    /// Loads the keys. With `create`, a missing key file is generated.
    pub fn load(source: &KeySource, create: bool) -> anyhow::Result<Self> {
        match source {
            KeySource::Inline(text) => Self::parse(text),
            KeySource::File(path) => {
                match std::fs::read_to_string(path) {
                    Ok(t) => {
                        warn_if_readable(path);
                        return Self::parse(&Zeroizing::new(t))
                            .with_context(|| format!("key file {}", path.display()));
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound && create => {}
                    Err(e) => {
                        return Err(e).with_context(|| format!("key file {}", path.display()));
                    }
                }
                let ring = Self(vec![Key {
                    id: 1,
                    secret: Zeroizing::new(random()),
                }]);
                ring.save(path)?;
                Ok(ring)
            }
        }
    }

    fn to_text(&self) -> Zeroizing<String> {
        let mut out = Zeroizing::new(String::from(
            "# Jafari Maps encryption keys. Losing this file loses places and layers.\n",
        ));
        for k in &self.0 {
            let b64 = Zeroizing::new(STANDARD.encode(k.secret.as_slice()));
            out.push_str(&format!("{}:{}\n", k.id, b64.as_str()));
        }
        out
    }

    /// Replaces the file atomically, readable by the owner only.
    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        let dir = path.parent().context("key file has no directory")?;
        // Temporary files are created with mode 0600.
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        tmp.write_all(self.to_text().as_bytes())?;
        tmp.as_file().sync_all()?;
        tmp.persist(path).map_err(|e| e.error)?;
        Ok(())
    }

    /// Adds a new random key, which becomes the active one.
    pub fn add_key(&mut self) -> u32 {
        let id = self.0.iter().map(|k| k.id).max().unwrap_or(0) + 1;
        self.0.push(Key {
            id,
            secret: Zeroizing::new(random()),
        });
        id
    }

    /// Forgets every key but the active one.
    pub fn retire_old(&mut self) {
        self.0.drain(..self.0.len() - 1);
    }

    pub fn ids(&self) -> Vec<u32> {
        self.0.iter().map(|k| k.id).collect()
    }

    fn active(&self) -> &Key {
        // `parse` refuses an empty ring and `retire_old` keeps the last key.
        &self.0[self.0.len() - 1]
    }

    /// `context` names the row; a value copied to another row or
    /// organization does not decrypt there.
    pub fn seal(&self, context: &str, plain: &[u8]) -> anyhow::Result<Vec<u8>> {
        let key = self.active();
        let nonce: [u8; 24] = random();
        let mut out = Vec::with_capacity(HEAD + plain.len() + 16);
        out.push(FORMAT);
        out.extend_from_slice(&key.id.to_le_bytes());
        out.extend_from_slice(&nonce);
        let ct = XChaCha20Poly1305::new(&(*key.secret).into())
            .encrypt(
                &XNonce::from(nonce),
                Payload {
                    msg: plain,
                    aad: context.as_bytes(),
                },
            )
            .map_err(|_| anyhow::anyhow!("encryption failed"))?;
        out.extend_from_slice(&ct);
        Ok(out)
    }

    pub fn open(&self, context: &str, sealed: &[u8]) -> anyhow::Result<Zeroizing<Vec<u8>>> {
        ensure!(
            sealed.len() >= HEAD && sealed[0] == FORMAT,
            "not a sealed value"
        );
        let id = u32::from_le_bytes([sealed[1], sealed[2], sealed[3], sealed[4]]);
        let Some(key) = self.0.iter().find(|k| k.id == id) else {
            bail!("encryption key {id} is missing");
        };
        let mut nonce = [0; 24];
        nonce.copy_from_slice(&sealed[5..HEAD]);
        XChaCha20Poly1305::new(&(*key.secret).into())
            .decrypt(
                &XNonce::from(nonce),
                Payload {
                    msg: &sealed[HEAD..],
                    aad: context.as_bytes(),
                },
            )
            .map(Zeroizing::new)
            .map_err(|_| anyhow::anyhow!("decryption failed: wrong key or damaged data"))
    }
}

/// A key of its own for many small values, kept sealed by the [`Keyring`]:
/// without it they are gone, and with new master keys only it is sealed again.
pub struct DataKey(XChaCha20Poly1305);

impl DataKey {
    pub fn random() -> Zeroizing<[u8; 32]> {
        Zeroizing::new(random())
    }

    pub fn new(raw: &[u8]) -> anyhow::Result<Self> {
        let raw = Zeroizing::new(<[u8; 32]>::try_from(raw).context("damaged data key")?);
        Ok(Self(XChaCha20Poly1305::new(&(*raw).into())))
    }

    /// `row` ties the value to its place, like the context of a [`Keyring`].
    pub fn seal(&self, row: &[u8], plain: &[u8]) -> anyhow::Result<Vec<u8>> {
        let nonce: [u8; 24] = random();
        let payload = Payload {
            msg: plain,
            aad: row,
        };
        let ct = self.0.encrypt(&XNonce::from(nonce), payload);
        let ct = ct.map_err(|_| anyhow::anyhow!("encryption failed"))?;
        Ok([&nonce[..], &ct].concat())
    }

    pub fn open(&self, row: &[u8], sealed: &[u8]) -> anyhow::Result<Vec<u8>> {
        let (nonce, msg) = sealed.split_first_chunk::<24>().context("too short")?;
        let payload = Payload { msg, aad: row };
        let plain = self.0.decrypt(&XNonce::from(*nonce), payload);
        plain.map_err(|_| anyhow::anyhow!("decryption failed: wrong key or damaged data"))
    }
}

#[cfg(unix)]
fn warn_if_readable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if std::fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o077 != 0) {
        tracing::warn!(path = %path.display(), "the key file is readable by other users; chmod 600 it");
    }
}

#[cfg(not(unix))]
fn warn_if_readable(_: &Path) {}

pub const MIN_PASSWORD: usize = 12;
pub const MAX_PASSWORD: usize = 256;

/// Length matters more than composition rules (NIST SP 800-63B).
pub fn check_password(login: &str, password: &str) -> Result<(), &'static str> {
    let n = password.chars().count();
    if n < MIN_PASSWORD {
        Err("the password needs at least 12 characters")
    } else if n > MAX_PASSWORD {
        Err("the password is longer than 256 characters")
    } else if password.trim().eq_ignore_ascii_case(login) {
        Err("the password must differ from the login")
    } else {
        Ok(())
    }
}

/// OWASP minimum for argon2id: 19 MiB, 2 passes, 1 lane.
fn argon() -> Argon2<'static> {
    let params = Params::new(19_456, 2, 1, None).expect("constant parameters are valid");
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
}

/// Blocking and slow on purpose: call off the async runtime.
pub fn hash_password(password: &str) -> anyhow::Result<String> {
    argon()
        .hash_password(password.as_bytes())
        .map(|h| h.to_string())
        .map_err(|e| anyhow::anyhow!("cannot hash the password: {e}"))
}

/// Without a stored hash (no such user) a dummy one is checked, so the time
/// does not tell whether the login exists.
pub fn verify_password(hash: Option<&str>, password: &str) -> bool {
    let matched = argon()
        .verify_password(password.as_bytes(), hash.unwrap_or_else(|| dummy_hash()))
        .is_ok();
    matched && hash.is_some()
}

/// Called once at start, so the first unknown login is not slower.
pub fn dummy_hash() -> &'static str {
    static DUMMY: OnceLock<String> = OnceLock::new();
    DUMMY.get_or_init(|| hash_password(&new_token()).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sealed_values_are_bound_to_their_row_and_key() {
        let mut ring = Keyring::parse(&format!("1:{}", STANDARD.encode([7; 32]))).unwrap();
        let old = ring.seal("places/a/1", b"home").unwrap();
        assert!(!old.windows(4).any(|w| w == b"home"));
        assert_ne!(
            old,
            ring.seal("places/a/1", b"home").unwrap(),
            "random nonce"
        );
        assert_eq!(ring.open("places/a/1", &old).unwrap().as_slice(), b"home");
        assert!(ring.open("places/b/1", &old).is_err(), "another row");
        for i in 0..old.len() {
            let mut bad = old.clone();
            bad[i] ^= 1;
            assert!(ring.open("places/a/1", &bad).is_err());
            assert!(ring.open("places/a/1", &old[..i]).is_err());
        }
        assert_eq!(ring.add_key(), 2);
        assert!(ring.open("places/a/1", &old).is_ok(), "old key still opens");
        let new = ring.seal("places/a/1", b"home").unwrap();
        ring.retire_old();
        assert!(ring.open("places/a/1", &new).is_ok());
        assert!(ring.open("places/a/1", &old).is_err());
    }

    #[test]
    fn key_file_is_private_and_strict() {
        let dir = tempfile::tempdir().unwrap();
        let src = KeySource::File(dir.path().join("k"));
        assert!(Keyring::load(&src, false).is_err());
        let a = Keyring::load(&src, true).unwrap();
        let b = Keyring::load(&src, false).unwrap();
        assert!(b.open("x", &a.seal("x", b"1").unwrap()).is_ok());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let m = std::fs::metadata(dir.path().join("k")).unwrap();
            assert_eq!(m.permissions().mode() & 0o777, 0o600);
        }
        for bad in ["", "1", "1:AAAA", "x:AAAA", "# only a comment"] {
            assert!(Keyring::parse(bad).is_err(), "{bad}");
        }
        assert!(!format!("{:?}", KeySource::Inline("s3".to_owned().into())).contains("s3"));
    }

    #[test]
    fn passwords() {
        let h = hash_password("correct horse battery").unwrap();
        assert!(h.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"));
        assert!(verify_password(Some(&h), "correct horse battery"));
        assert!(!verify_password(Some(&h), "correct horse"));
        assert!(!verify_password(None, "anything at all"));
        assert!(!verify_password(Some("junk"), "x"));
        assert!(check_password("administrator", "Administrator").is_err());
        assert!(check_password("a", "short").is_err());
        assert!(check_password("a", &"я".repeat(12)).is_ok());
    }
}
