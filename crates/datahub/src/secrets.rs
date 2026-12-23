//! Keys of the sources are encrypted with a key in a file of its own, so a
//! copy of the database alone does not give them away.

use anyhow::{Context, ensure};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use clitext::tr;
use std::io::Write;
use std::path::PathBuf;
use zeroize::Zeroizing;

const FORMAT: u8 = 1;
const NONCE: usize = 24;
/// Binds the values to their purpose.
const CONTEXT: &[u8] = b"jafari-maps hub source key";

/// The file appears with the first secret.
pub struct KeyFile(pub PathBuf);

impl KeyFile {
    fn read(&self) -> anyhow::Result<Option<Zeroizing<[u8; 32]>>> {
        let text = match std::fs::read_to_string(&self.0) {
            Ok(t) => Zeroizing::new(t),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e).with_context(|| self.0.display().to_string()),
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let path = self.0.display();
            let mode = std::fs::metadata(&self.0)?.permissions().mode();
            ensure!(
                mode & 0o077 == 0,
                tr!(
                    kk: "{path} файлын басқа пайдаланушылар оқи алады: chmod 600 орындаңыз",
                    ru: "{path} могут прочесть другие пользователи: выполните chmod 600",
                    en: "{path} is readable by other users: chmod 600 it")
            );
        }
        let raw = Zeroizing::new(
            STANDARD
                .decode(text.trim())
                .ok()
                .with_context(|| self.not_a_key())?,
        );
        let key = <[u8; 32]>::try_from(raw.as_slice())
            .ok()
            .with_context(|| self.not_a_key())?;
        Ok(Some(Zeroizing::new(key)))
    }

    fn not_a_key(&self) -> String {
        let path = self.0.display();
        tr!(kk: "{path} кілт емес", ru: "{path} — не ключ", en: "{path} is not a key")
    }

    fn create(&self) -> anyhow::Result<Zeroizing<[u8; 32]>> {
        let mut key = Zeroizing::new([0; 32]);
        getrandom::fill(key.as_mut_slice()).context("the system random source failed")?;
        let dir = self.0.parent().context("the key file has no directory")?;
        // Temporary files are created with mode 0600.
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        let text = Zeroizing::new(STANDARD.encode(key.as_slice()));
        tmp.write_all(text.as_bytes())?;
        tmp.as_file().sync_all()?;
        tmp.persist_noclobber(&self.0).map_err(|e| e.error)?;
        Ok(key)
    }
}

impl dataengine::Secrets for KeyFile {
    fn seal(&self, plain: &[u8]) -> anyhow::Result<Vec<u8>> {
        let key = match self.read()? {
            Some(k) => k,
            None => self.create()?,
        };
        let mut nonce = [0; NONCE];
        getrandom::fill(&mut nonce).context("the system random source failed")?;
        let payload = Payload {
            msg: plain,
            aad: CONTEXT,
        };
        let text = XChaCha20Poly1305::new(&(*key).into())
            .encrypt(&XNonce::from(nonce), payload)
            .map_err(|_| anyhow::anyhow!("encryption failed"))?;
        Ok([&[FORMAT][..], &nonce, &text].concat())
    }

    fn open(&self, sealed: &[u8]) -> anyhow::Result<Zeroizing<Vec<u8>>> {
        ensure!(
            sealed.len() > NONCE && sealed[0] == FORMAT,
            "not a sealed value"
        );
        let key = self.read()?.with_context(|| {
            let path = self.0.display();
            tr!(kk: "{path} жоқ", ru: "нет файла {path}", en: "{path} is missing")
        })?;
        let mut nonce = [0; NONCE];
        nonce.copy_from_slice(&sealed[1..=NONCE]);
        let payload = Payload {
            msg: &sealed[1 + NONCE..],
            aad: CONTEXT,
        };
        XChaCha20Poly1305::new(&(*key).into())
            .decrypt(&XNonce::from(nonce), payload)
            .map(Zeroizing::new)
            .map_err(|_| anyhow::anyhow!("decryption failed: wrong key or damaged data"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dataengine::Secrets;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn values_need_their_key_and_the_file_is_private() {
        let dir = tempfile::tempdir().unwrap();
        let k = KeyFile(dir.path().join("hub.key"));
        assert!(k.open(&[1; 60]).is_err(), "no key yet");
        assert!(!k.0.exists());
        let a = k.seal(b"secret").unwrap();
        assert!(!a.windows(6).any(|w| w == b"secret"));
        assert_ne!(a, k.seal(b"secret").unwrap());
        assert_eq!(k.open(&a).unwrap().as_slice(), b"secret");
        for i in 0..a.len() {
            let mut bad = a.clone();
            bad[i] ^= 1;
            assert!(k.open(&bad).is_err());
            assert!(k.open(&a[..i]).is_err());
        }
        let mode = |m| std::fs::set_permissions(&k.0, PermissionsExt::from_mode(m)).unwrap();
        let now = std::fs::metadata(&k.0).unwrap().permissions().mode();
        assert_eq!(now & 0o777, 0o600);
        mode(0o644);
        assert!(k.open(&a).is_err());
        std::fs::remove_file(&k.0).unwrap();
        k.seal(b"x").unwrap();
        assert!(k.open(&a).is_err(), "another key");
    }
}
