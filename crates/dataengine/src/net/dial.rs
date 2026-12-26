//! A connection for a protocol that is not HTTP: the post. The same addresses
//! are allowed and the same certificates believed as for any request.

use super::address::{Host, is_internal, is_public, parse_host};
use super::*;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use std::io::ErrorKind;
use std::net::{SocketAddr, TcpStream};

/// Where mail is handed in. Port 25 is for servers among themselves.
const HAND_IN: [u16; 3] = [465, 587, 2525];

pub type Secure = StreamOwned<ClientConnection, TcpStream>;

impl Client {
    /// Connects to a mail server. A gateway speaks HTTP only: with one there
    /// is no way to the servers of the Internet. The caller sends nothing
    /// before the greeting of a mail server has come, so the port of another
    /// service inside gets no words of ours.
    pub fn dial(
        &self,
        host: &str,
        port: u16,
        internal: bool,
        timeout: Duration,
    ) -> Result<TcpStream, NetError> {
        let policy = &self.inner.policy;
        if !internal && policy.air_gapped {
            return Err(NetError::AirGapped);
        }
        if !internal && (policy.gateway.is_some() || !HAND_IN.contains(&port)) {
            return Err(NetError::AddressForbidden);
        }
        let found: Vec<SocketAddr> = match parse_host(host).ok_or(NetError::BadAddress)? {
            Host::Ip(ip) => vec![SocketAddr::new(ip, port)],
            Host::Name(n) => (self.inner.lookup)(&n, port)
                .map_err(|_| NetError::NameNotFound)?
                .into_iter()
                .map(|a| SocketAddr::new(a.ip(), port))
                .collect(),
        };
        let may = |a: &&SocketAddr| match internal {
            true => is_internal(a.ip(), &policy.internal),
            false => is_public(a.ip()),
        };
        // A public name with a private address is an attack or a mistake.
        if !internal && !found.iter().all(|a| may(&a)) {
            return Err(NetError::AddressForbidden);
        }
        // The connection goes to the address that was looked at, not to the name.
        let mut end = NetError::AddressForbidden;
        for a in found.iter().filter(may).take(4) {
            match TcpStream::connect_timeout(a, timeout) {
                Ok(s) => {
                    let set = s.set_read_timeout(Some(timeout));
                    set.and_then(|()| s.set_write_timeout(Some(timeout)))
                        .map_err(|_| NetError::Connect)?;
                    return Ok(s);
                }
                Err(e) if e.kind() == ErrorKind::TimedOut => end = NetError::Timeout,
                Err(_) => end = NetError::Connect,
            }
        }
        Err(end)
    }

    /// Encrypts a connection of [`Client::dial`] to the same host.
    pub fn secure(
        &self,
        mut tcp: TcpStream,
        host: &str,
        internal: bool,
    ) -> Result<Secure, NetError> {
        let mut roots = RootCertStore::empty();
        match self.inner.policy.ca.as_ref().filter(|_| internal) {
            Some(ca) => roots.add_parsable_certificates(ca.der()),
            None => roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs),
        };
        #[allow(deprecated, reason = "the same provider as in the server of maps")]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|_| NetError::Tls)?
            .with_root_certificates(roots)
            .with_no_client_auth();
        let name = ServerName::try_from(host.to_owned()).map_err(|_| NetError::BadAddress)?;
        let mut c = ClientConnection::new(Arc::new(config), name).map_err(|_| NetError::Tls)?;
        while c.is_handshaking() {
            c.complete_io(&mut tcp).map_err(|e| {
                let inner = e.get_ref().and_then(|e| e.downcast_ref::<rustls::Error>());
                match (inner, e.kind()) {
                    (Some(e), _) => trust::failure(e),
                    (None, ErrorKind::WouldBlock | ErrorKind::TimedOut) => NetError::Timeout,
                    _ => NetError::Tls,
                }
            })?;
        }
        Ok(StreamOwned::new(c, tcp))
    }
}

impl Ca {
    fn der(&self) -> impl Iterator<Item = CertificateDer<'static>> {
        self.0
            .iter()
            .map(|c| CertificateDer::from(c.der().to_vec()))
    }
}
