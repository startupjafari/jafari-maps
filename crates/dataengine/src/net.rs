//! The only place where requests leave the program, see the contract, part 5.

use std::net::IpAddr;

#[derive(Clone, Debug, Default)]
pub struct Policy {
    /// No connection is opened to anything outside `internal`.
    pub air_gapped: bool,
    /// Networks of the organization: address and prefix length.
    pub internal: Vec<(IpAddr, u8)>,
    /// `http://host:port` of the agreed gateway.
    pub gateway: Option<String>,
    /// Goes to `User-Agent` for sources that ask for it.
    pub contact: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum NetError {
    #[error("this address may not be used")]
    AddressForbidden,
    #[error("the installation is air-gapped")]
    AirGapped,
    #[error("the server answered {0}")]
    Http(u16),
    #[error("the answer is larger than allowed")]
    TooLarge,
    #[error("no answer in time")]
    Timeout,
    #[error("cannot connect")]
    Connect,
}
