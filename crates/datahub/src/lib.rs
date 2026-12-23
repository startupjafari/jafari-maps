//! Jafari Data Hub: collects open data where there is internet, packs it and
//! publishes the packages. [`repo`] is the other side: how a server reads
//! what is published. See `docs/DATA_HUB.md`.

pub mod access;
pub mod hub;
pub mod listen;
pub mod publish;
pub mod region;
pub mod repo;
pub mod secrets;
pub mod serve;
