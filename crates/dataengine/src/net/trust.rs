//! Whose certificates are believed.

use super::NetError;
use anyhow::{Context, ensure};
use rustls::RootCertStore;
use rustls::pki_types::CertificateDer;
use rustls::pki_types::pem::PemObject;
use std::fmt;
use std::path::Path;
use std::sync::Arc;
use ureq::tls::{Certificate, RootCerts};

/// Certificate authorities of the organization, trusted beside those of the
/// system: some internal servers have certificates of public ones.
#[derive(Clone)]
pub struct Ca(pub(super) Arc<Vec<Certificate<'static>>>);

impl fmt::Debug for Ca {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Ca({} certificates)", self.0.len())
    }
}

impl Ca {
    /// Reads a PEM file. A file that cannot be used is an error here and not
    /// at the first request.
    pub fn read(path: &Path) -> anyhow::Result<Self> {
        let what = || format!("certificate authority {}", path.display());
        let mut check = RootCertStore::empty();
        let mut all = Vec::new();
        for c in CertificateDer::pem_file_iter(path).with_context(what)? {
            let c = c.with_context(what)?;
            all.push(Certificate::from_der(&c).to_owned());
            check.add(c).with_context(what)?;
        }
        ensure!(!all.is_empty(), "no certificate in {}", path.display());
        let system = rustls_native_certs::load_native_certs().certs;
        all.extend(system.iter().map(|c| Certificate::from_der(c).to_owned()));
        Ok(Self(Arc::new(all)))
    }

    pub(super) fn roots(&self) -> RootCerts {
        RootCerts::Specific(self.0.clone())
    }
}

/// Which of the usual mistakes with certificates it is.
pub(super) fn failure(e: &rustls::Error) -> NetError {
    use rustls::CertificateError as C;
    let rustls::Error::InvalidCertificate(c) = e else {
        return NetError::Tls;
    };
    match c {
        C::Expired | C::ExpiredContext { .. } | C::NotValidYet | C::NotValidYetContext { .. } => {
            NetError::CertificateExpired
        }
        C::NotValidForName | C::NotValidForNameContext { .. } => NetError::CertificateName,
        _ => NetError::CertificateUntrusted,
    }
}
