//! Ed25519 keys and the list of keys this installation trusts.

use crate::{At, Error, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use ring::rand::SystemRandom;
use ring::signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey};
use std::fs;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

pub struct SigningKey(Ed25519KeyPair);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PublicKey(pub [u8; 32]);

fn bad(text: impl Into<String>) -> Error {
    Error::Key(text.into())
}

impl SigningKey {
    /// Creates a key in a new file that only its owner can read. An existing
    /// file is never replaced: packages signed with it would lose their key.
    pub fn generate(path: &Path) -> Result<Self> {
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
            .map_err(|_| bad("no random numbers"))?;
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
            .at(path)?;
        f.write_all(format!("{}\n", STANDARD.encode(pkcs8.as_ref())).as_bytes())
            .and_then(|()| f.sync_all())
            .at(path)?;
        Self::parse(pkcs8.as_ref())
    }

    pub fn load(path: &Path) -> Result<Self> {
        let mode = fs::metadata(path).at(path)?.permissions().mode();
        if mode & 0o077 != 0 {
            return Err(bad(format!(
                "{} can be read by other users: chmod 600",
                path.display()
            )));
        }
        let text = fs::read_to_string(path).at(path)?;
        let der = STANDARD
            .decode(text.trim())
            .map_err(|_| bad(format!("{} is not a signing key", path.display())))?;
        Self::parse(&der)
    }

    fn parse(pkcs8: &[u8]) -> Result<Self> {
        Ed25519KeyPair::from_pkcs8(pkcs8)
            .map(Self)
            .map_err(|_| bad("not a signing key"))
    }

    pub fn public(&self) -> PublicKey {
        let mut k = [0; 32];
        k.copy_from_slice(self.0.public_key().as_ref());
        PublicKey(k)
    }

    pub(crate) fn sign(&self, message: &[u8]) -> [u8; 64] {
        let mut s = [0; 64];
        s.copy_from_slice(self.0.sign(message).as_ref());
        s
    }

    /// A plain Ed25519 signature of a text file, such as a list of checksums:
    /// OpenSSL can check it too. Packages sign a message with a zero byte,
    /// so a signature of a text can never pass for one of a package.
    pub fn sign_text(&self, text: &[u8]) -> Result<[u8; 64]> {
        if text.contains(&0) || std::str::from_utf8(text).is_err() {
            return Err(bad("only text can be signed"));
        }
        Ok(self.sign(text))
    }
}

/// Checks a signature made by [`SigningKey::sign_text`]; returns whose it is.
pub fn verify_text(text: &[u8], signature: &[u8], trust: &TrustStore) -> Result<String> {
    trust
        .keys
        .iter()
        .find(|(_, k)| k.verify(text, signature))
        .map(|(name, _)| name.clone())
        .ok_or(Error::BadSignature)
}

impl PublicKey {
    pub(crate) fn verify(&self, message: &[u8], signature: &[u8]) -> bool {
        UnparsedPublicKey::new(&ED25519, &self.0)
            .verify(message, signature)
            .is_ok()
    }

    /// The start of the SHA-256 of the key, to compare by eye or by phone:
    /// `base64 -d | sha256sum` gives the same.
    pub fn fingerprint(&self) -> String {
        let sum = ring::digest::digest(&ring::digest::SHA256, &self.0);
        let hex: Vec<String> = sum.as_ref()[..16]
            .chunks(2)
            .map(|b| format!("{:02x}{:02x}", b[0], b[1]))
            .collect();
        hex.join(":")
    }

    /// The line of a `.pub` file.
    pub fn line(&self, name: &str) -> String {
        format!("{name} {}\n", STANDARD.encode(self.0))
    }

    /// Reads the line of a `.pub` file.
    pub fn parse(text: &str) -> Result<(String, Self)> {
        // The name may have spaces: the key is what follows the last one.
        let Some((name, key)) = text.trim().rsplit_once([' ', '\t']) else {
            return Err(bad("a public key is one line: a name, a space and the key"));
        };
        let name = name.trim_end();
        check_key_name(name)?;
        let key = STANDARD.decode(key).ok().and_then(|k| k.try_into().ok());
        let key = key.ok_or_else(|| bad("the public key is not 32 bytes in Base64"))?;
        Ok((name.to_owned(), Self(key)))
    }
}

const NAME_SIGNS: &str = "._-+@&,'()«»№";

/// Whether a key may be called so. The name is shown to people who decide
/// what to trust, so nothing invisible or reordering is allowed.
pub fn check_key_name(name: &str) -> Result<()> {
    let ok = (1..=64).contains(&name.chars().count())
        && name.trim() == name
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || c == ' ' || NAME_SIGNS.contains(c));
    if ok {
        Ok(())
    } else {
        Err(bad(format!(
            "bad key name {name:?}: up to 64 letters of any alphabet, digits, spaces inside \
             and {NAME_SIGNS}"
        )))
    }
}

/// Names that are not plain are not used for files: the key names it then.
fn file_name(name: &str, key: &PublicKey) -> String {
    if crate::format::plain(name) {
        format!("{name}.pub")
    } else {
        format!("{}.pub", key.fingerprint().replace(':', ""))
    }
}

/// Keys whose packages may be installed: `*.pub` files of one directory.
#[derive(Clone, Debug, Default)]
pub struct TrustStore {
    dir: PathBuf,
    keys: Vec<(String, PublicKey)>,
}

impl TrustStore {
    /// A directory that does not exist is an empty store. An unreadable key
    /// is an error, so that a typo does not look like a missing key.
    pub fn open(dir: &Path) -> Result<Self> {
        let mut keys = Vec::new();
        let list = match fs::read_dir(dir) {
            Ok(l) => l,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self {
                    dir: dir.to_owned(),
                    keys,
                });
            }
            Err(e) => return Err(e).at(dir),
        };
        for e in list {
            let path = e.at(dir)?.path();
            if path.extension().is_none_or(|e| e != "pub") {
                continue;
            }
            let text = fs::read_to_string(&path).at(&path)?;
            keys.push(
                PublicKey::parse(&text).map_err(|e| bad(format!("{}: {e}", path.display())))?,
            );
        }
        keys.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(Self {
            dir: dir.to_owned(),
            keys,
        })
    }

    pub fn keys(&self) -> &[(String, PublicKey)] {
        &self.keys
    }

    pub fn name_of(&self, key: &PublicKey) -> Option<&str> {
        self.keys
            .iter()
            .find(|(_, k)| k == key)
            .map(|(n, _)| n.as_str())
    }

    /// Adding the same key again changes nothing; another key under a name
    /// in use is refused.
    pub fn add(&mut self, name: &str, key: PublicKey) -> Result<()> {
        check_key_name(name)?;
        if let Some((_, old)) = self.keys.iter().find(|(n, _)| n == name) {
            return if *old == key {
                Ok(())
            } else {
                Err(bad(format!("the name {name} belongs to another key")))
            };
        }
        fs::create_dir_all(&self.dir).at(&self.dir)?;
        let path = self.dir.join(file_name(name, &key));
        let mut tmp = tempfile::NamedTempFile::new_in(&self.dir).at(&self.dir)?;
        tmp.write_all(key.line(name).as_bytes())
            .and_then(|()| tmp.as_file().sync_all())
            .at(&path)?;
        tmp.persist_noclobber(&path)
            .map_err(|e| e.error)
            .at(&path)?;
        self.keys.push((name.to_owned(), key));
        self.keys.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(())
    }

    /// Returns whether there was such a key.
    pub fn remove(&mut self, name: &str) -> Result<bool> {
        if !self.keys.iter().any(|(n, _)| n == name) {
            return Ok(false);
        }
        // The name inside the file decides, not the name of the file.
        for e in fs::read_dir(&self.dir).at(&self.dir)? {
            let path = e.at(&self.dir)?.path();
            let same = path.extension().is_some_and(|e| e == "pub")
                && fs::read_to_string(&path)
                    .ok()
                    .and_then(|t| PublicKey::parse(&t).ok())
                    .is_some_and(|(n, _)| n == name);
            if same {
                fs::remove_file(&path).at(&path)?;
            }
        }
        self.keys.retain(|(n, _)| n != name);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_private_and_never_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.key");
        let key = SigningKey::generate(&path).unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert!(SigningKey::generate(&path).is_err());
        assert_eq!(SigningKey::load(&path).unwrap().public(), key.public());
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
        assert!(matches!(SigningKey::load(&path), Err(Error::Key(_))));
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        fs::write(&path, "bm90IGEga2V5\n").unwrap();
        assert!(matches!(SigningKey::load(&path), Err(Error::Key(_))));
    }

    #[test]
    fn trust_store() {
        let dir = tempfile::tempdir().unwrap();
        let key = |n: &str| SigningKey::generate(&dir.path().join(n)).unwrap().public();
        let (a, b) = (key("a"), key("b"));
        let store = dir.path().join("trust");
        let mut t = TrustStore::open(&store).unwrap();
        assert!(t.keys().is_empty());
        t.add("office", a).unwrap();
        t.add("office", a).unwrap();
        assert!(t.add("office", b).is_err());
        assert!(t.add("../x", b).is_err());
        let mut t = TrustStore::open(&store).unwrap();
        assert_eq!(t.name_of(&a), Some("office"));
        assert_eq!(t.name_of(&b), None);
        assert!(t.remove("office").unwrap());
        assert!(!t.remove("office").unwrap());
        assert!(TrustStore::open(&store).unwrap().keys().is_empty());
        fs::write(store.join("bad.pub"), "one two three\n").unwrap();
        assert!(TrustStore::open(&store).is_err());
    }

    #[test]
    fn names() {
        let dir = tempfile::tempdir().unwrap();
        let key = SigningKey::generate(&dir.path().join("k"))
            .unwrap()
            .public();
        for name in ["office", "Отдел карт", "ТОО «Қазгеодезия» № 3", "a.b_c-d"]
        {
            let line = key.line(name);
            assert_eq!(PublicKey::parse(&line).unwrap(), (name.to_owned(), key));
            let store = dir.path().join("trust");
            TrustStore::open(&store).unwrap().add(name, key).unwrap();
            let mut t = TrustStore::open(&store).unwrap();
            assert_eq!(t.name_of(&key), Some(name));
            assert!(t.remove(name).unwrap());
            assert_eq!(fs::read_dir(&store).unwrap().count(), 0);
        }
        // Files written by hand or on Windows.
        let k = key.line("").trim().to_owned();
        for text in [format!("office\t {k}\r\n"), format!(" office  {k}")] {
            assert_eq!(PublicKey::parse(&text).unwrap().0, "office");
        }
        let long = "я".repeat(65);
        for bad in [
            "",
            " ",
            " a",
            "a ",
            "a\nb",
            "a\tb",
            "a\0b",
            "a\u{1b}[31m",
            "a/b",
            "../x",
            "\u{202e}eciffo",
            "a\u{200b}b",
            &long,
        ] {
            let e = check_key_name(bad).unwrap_err().to_string();
            assert!(e.contains("letters"), "{e}");
            let mut t = TrustStore::open(&dir.path().join("trust")).unwrap();
            assert!(t.add(bad, key).is_err(), "{bad:?}");
        }
        assert!(PublicKey::parse(&format!("a\nb {k}")).is_err());
        assert!(PublicKey::parse(&k).is_err());
    }

    #[test]
    fn texts() {
        let dir = tempfile::tempdir().unwrap();
        let key = SigningKey::generate(&dir.path().join("k")).unwrap();
        let mut t = TrustStore::open(&dir.path().join("trust")).unwrap();
        let sig = key.sign_text(b"sums").unwrap();
        assert!(verify_text(b"sums", &sig, &t).is_err());
        t.add("me", key.public()).unwrap();
        assert_eq!(verify_text(b"sums", &sig, &t).unwrap(), "me");
        assert!(verify_text(b"Sums", &sig, &t).is_err());
        assert!(verify_text(b"sums", &sig[..10], &t).is_err());
        assert!(key.sign_text(b"a\0b").is_err());
    }
}
