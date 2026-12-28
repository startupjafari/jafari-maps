//! Parts of the HTTP client that are ours: a resolver that lets only allowed
//! addresses through, and a socket that can be cancelled.

use super::address;
use std::cell::RefCell;
use std::fmt;
use std::io;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use ureq::Error;
use ureq::config::Config;
use ureq::http::Uri;
use ureq::unversioned::resolver::{ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{
    Buffers, ConnectionDetails, Connector, NextTimeout, Transport, time,
};

pub type Lookup = Arc<dyn Fn(&str, u16) -> io::Result<Vec<SocketAddr>> + Send + Sync>;

pub fn system_lookup() -> Lookup {
    Arc::new(|host, port| Ok((host, port).to_socket_addrs()?.collect()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    /// Only the Internet.
    Public,
    /// Only the networks of the organization.
    Internal,
    /// The gateway, whose address the owner of the server gave.
    Gateway,
}

#[derive(Debug)]
pub struct Forbidden;

impl fmt::Display for Forbidden {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("this address may not be used")
    }
}

impl std::error::Error for Forbidden {}

/// The connection goes to exactly the addresses returned from here, so a name
/// cannot change its meaning between the check and the use.
pub struct Checked {
    pub zone: Zone,
    pub nets: Vec<(IpAddr, u8)>,
    pub lookup: Lookup,
}

impl fmt::Debug for Checked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Checked").field("zone", &self.zone).finish()
    }
}

impl Resolver for Checked {
    fn resolve(
        &self,
        uri: &Uri,
        _: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, Error> {
        let host = uri.host().ok_or(Error::HostNotFound)?;
        let port = uri.port_u16().unwrap_or(match uri.scheme_str() {
            Some("https") => 443,
            _ => 80,
        });
        let bare = host.trim_start_matches('[').trim_end_matches(']');
        let found = match bare.parse::<IpAddr>() {
            Ok(ip) => vec![SocketAddr::new(ip, port)],
            Err(_) => self.look_up(bare, port, timeout)?,
        };
        let mut out = self.empty();
        for a in found {
            // The port is ours whatever the lookup says.
            let ok = match self.zone {
                Zone::Public => address::is_public(a.ip()),
                Zone::Internal => address::is_internal(a.ip(), &self.nets),
                Zone::Gateway => true,
            };
            match (ok, self.zone) {
                (true, _) if out.len() < 16 => out.push(SocketAddr::new(a.ip(), port)),
                (true, _) => {}
                // A public name with a private address is an attack or a
                // mistake; an internal one may have addresses in more networks.
                (false, Zone::Public) => return Err(Error::Other(Box::new(Forbidden))),
                (false, _) => {}
            }
        }
        if out.is_empty() {
            return Err(Error::Other(Box::new(Forbidden)));
        }
        Ok(out)
    }
}

impl Checked {
    /// The system call cannot be stopped, so it gets a thread of its own.
    fn look_up(
        &self,
        host: &str,
        port: u16,
        timeout: NextTimeout,
    ) -> Result<Vec<SocketAddr>, Error> {
        let (tx, rx) = mpsc::sync_channel(1);
        let (lookup, name) = (self.lookup.clone(), host.to_owned());
        std::thread::Builder::new()
            .name("dns".into())
            .spawn(move || tx.send(lookup(&name, port)).ok())?;
        let end = Instant::now() + (*timeout.after).min(Duration::from_secs(20));
        loop {
            match rx.recv_timeout(SLICE) {
                Ok(Ok(list)) if !list.is_empty() => return Ok(list),
                Ok(_) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(Error::HostNotFound);
                }
                Err(_) if cancelled() => return Err(stopped()),
                Err(_) if Instant::now() >= end => return Err(Error::Timeout(timeout.reason)),
                Err(_) => {}
            }
        }
    }
}

/// How often a waiting request looks at its flag.
const SLICE: Duration = Duration::from_millis(200);

thread_local! {
    // Connections are pooled and outlive a request, but a request stays in
    // one thread from the beginning to the end.
    static CANCEL: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
}

/// Sets the flag for this thread until dropped.
pub struct Cancelling(());

impl Cancelling {
    pub fn new(flag: Option<Arc<AtomicBool>>) -> Self {
        CANCEL.set(flag);
        Self(())
    }
}

impl Drop for Cancelling {
    fn drop(&mut self) {
        CANCEL.set(None);
    }
}

pub fn cancelled() -> bool {
    CANCEL.with_borrow(|c| c.as_ref().is_some_and(|c| c.load(Ordering::Relaxed)))
}

fn stopped() -> Error {
    Error::Io(io::Error::other("cancelled"))
}

/// Wraps the TCP connection, below TLS.
#[derive(Debug)]
pub struct Watch {
    /// A connection that is silent for so long is broken.
    pub stall: Duration,
}

impl<In: Transport> Connector<In> for Watch {
    type Out = Watched<In>;

    fn connect(
        &self,
        _: &ConnectionDetails,
        chained: Option<In>,
    ) -> Result<Option<Self::Out>, Error> {
        Ok(chained.map(|inner| Watched {
            inner,
            stall: self.stall,
        }))
    }
}

#[derive(Debug)]
pub struct Watched<T> {
    inner: T,
    stall: Duration,
}

impl<T: Transport> Transport for Watched<T> {
    fn buffers(&mut self) -> &mut dyn Buffers {
        self.inner.buffers()
    }

    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), Error> {
        self.inner.transmit_output(amount, timeout)
    }

    fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, Error> {
        let start = Instant::now();
        let limit = (*timeout.after).min(self.stall);
        loop {
            if cancelled() {
                return Err(stopped());
            }
            let left = limit.saturating_sub(start.elapsed());
            if left.is_zero() {
                return Err(Error::Timeout(timeout.reason));
            }
            let slice = NextTimeout {
                after: time::Duration::Exact(left.min(SLICE)),
                ..timeout
            };
            match self.inner.await_input(slice) {
                Err(Error::Timeout(_)) => {}
                other => return other,
            }
        }
    }

    fn is_open(&mut self) -> bool {
        self.inner.is_open()
    }

    fn is_tls(&self) -> bool {
        self.inner.is_tls()
    }
}
