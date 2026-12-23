//! Running the server and maintaining its database.

use anyhow::{Context, Result, bail};
use maps_server::{LdapConfig, Mode, Tls, backup};
use std::ffi::OsString;
use std::io::IsTerminal;
use std::net::SocketAddr;
use std::path::PathBuf;

#[derive(clap::Args)]
pub struct StateDir {
    /// The server's own files: database and keys. Keep it private.
    #[arg(long, env = "JMAPS_STATE", default_value = "state")]
    state_dir: PathBuf,
}

#[derive(clap::Args)]
pub struct Serve {
    #[command(flatten)]
    state: StateDir,
    #[arg(long, env = "JMAPS_LISTEN", default_value = "127.0.0.1:9200")]
    listen: SocketAddr,
    /// Built web application; without it only the API is served.
    #[arg(long, env = "JMAPS_WEB")]
    web: Option<PathBuf>,
    /// Require signing in for the map, search and routing too.
    #[arg(long, env = "JMAPS_PRIVATE")]
    private: bool,
    /// Address in the browser, needed behind a proxy: https://maps.example.kz
    #[arg(long, env = "JMAPS_PUBLIC_URL")]
    public_url: Option<String>,
    /// More origins allowed to use sessions, such as a development server.
    #[arg(long, env = "JMAPS_TRUSTED_ORIGINS", value_delimiter = ',')]
    trusted_origin: Vec<String>,
    /// Proxies whose X-Forwarded-For is believed: 10.0.0.0/8
    #[arg(long, env = "JMAPS_TRUSTED_PROXIES", value_delimiter = ',')]
    trusted_proxy: Vec<String>,
    #[arg(long, env = "JMAPS_TLS_CERT", requires = "tls_key")]
    tls_cert: Option<PathBuf>,
    #[arg(long, env = "JMAPS_TLS_KEY", requires = "tls_cert")]
    tls_key: Option<PathBuf>,
    /// Bearer token for /metrics. Only an environment variable: arguments
    /// are visible to other users of the machine.
    #[arg(skip)]
    metrics_token: Option<String>,
    /// Start faster: compare sizes of data files, not their checksums.
    #[arg(long, env = "JMAPS_SKIP_VERIFY")]
    skip_verify: bool,
    /// Let administrators of the first organization install, switch, export
    /// and delete map data in the browser. The data directory must be
    /// writable.
    #[arg(long, env = "JMAPS_MANAGE_DATA")]
    manage_data: bool,
    /// Networks of the organization: 10.0.0.0/8,192.168.0.0/16. Only sources
    /// marked as internal and updates may use them; when air-gapped, nothing
    /// else is reached at all.
    #[arg(
        long,
        env = "JMAPS_INTERNAL_NET",
        value_delimiter = ',',
        value_name = "CIDR"
    )]
    internal_net: Vec<String>,
    /// PEM file with the certificate authority of the organization: trusted,
    /// beside those of the system, for https to addresses of --internal-net.
    #[arg(long, env = "JMAPS_INTERNAL_CA", value_name = "FILE")]
    internal_ca: Option<OsString>, // a path would not be allowed to be empty
    /// Agreed HTTP proxy for requests to the outside: http://proxy:3128
    #[arg(long, env = "JMAPS_GATEWAY", value_name = "URL")]
    gateway: Option<String>,
    /// Address or site told to data sources that want to know who asks.
    #[arg(long, env = "JMAPS_CONTACT")]
    contact: Option<String>,
    /// Repository of packages made by jmaps-hub.
    #[arg(long, env = "JMAPS_UPDATES_URL", value_name = "URL")]
    updates_url: Option<String>,
    /// Run without external data sources and their layers.
    #[arg(
        long,
        env = "JMAPS_NO_SOURCES",
        value_parser = clap::builder::FalseyValueParser::new()
    )]
    no_sources: bool,
    /// Sign-in through LDAP or Active Directory: a TOML or JSON file, see
    /// docs/SECURITY.md.
    #[arg(long, env = "JMAPS_LDAP_CONFIG", value_name = "FILE")]
    ldap_config: Option<PathBuf>,
    #[arg(long, env = "JMAPS_LOG_JSON")]
    log_json: bool,
}

#[derive(clap::Subcommand)]
pub enum State {
    /// Copy the database into a new directory; the server may keep running.
    Backup {
        #[command(flatten)]
        state: StateDir,
        out: PathBuf,
    },
    /// Replace the database with a backup. Stop the server first.
    Restore {
        #[command(flatten)]
        state: StateDir,
        from: PathBuf,
    },
    /// Encrypt stored data with a new key. Stop the server first.
    RotateKeys {
        #[command(flatten)]
        state: StateDir,
        /// Remove the old keys: older backups become unreadable.
        #[arg(long)]
        drop_old: bool,
    },
    /// Create an organization with its owner. The password is read from
    /// standard input.
    CreateOrg {
        #[command(flatten)]
        state: StateDir,
        organization: String,
        login: String,
        #[arg(long)]
        name: Option<String>,
    },
    /// Check that the audit log was not altered.
    VerifyAudit {
        #[command(flatten)]
        state: StateDir,
    },
}

/// Compose files pass a variable that is not set as an empty one.
fn given(values: Vec<String>) -> Vec<String> {
    values
        .into_iter()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
        .collect()
}

pub fn serve(data: PathBuf, mode: Mode, s: Serve) -> Result<()> {
    let filter = tracing_subscriber::EnvFilter::try_from_env("JMAPS_LOG")
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let log = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(std::io::stderr().is_terminal())
        .with_writer(std::io::stderr);
    if s.log_json {
        log.json().init();
    } else {
        log.init();
    }
    let mut c = maps_server::Config::new(data, s.state.state_dir);
    c.mode = mode; // `--mode` belongs to the whole program, see main.rs.
    c.listen = s.listen;
    c.web_dir = s.web.filter(|p| !p.as_os_str().is_empty());
    c.public_access = !s.private;
    c.public_url = s.public_url.filter(|u| !u.is_empty());
    c.trusted_origins = given(s.trusted_origin);
    c.trusted_proxies = given(s.trusted_proxy)
        .iter()
        .map(|p| p.parse().map_err(anyhow::Error::msg))
        .collect::<Result<_>>()?;
    c.tls = s
        .tls_cert
        .zip(s.tls_key)
        .map(|(cert, key)| Tls { cert, key });
    c.metrics_token = s
        .metrics_token
        .or_else(|| std::env::var("JMAPS_METRICS_TOKEN").ok())
        .filter(|t| !t.is_empty());
    c.verify_data = !s.skip_verify;
    c.manage_data = s.manage_data;
    c.sources = !s.no_sources;
    c.internal_nets = given(s.internal_net)
        .iter()
        .map(|p| p.parse().map_err(anyhow::Error::msg))
        .collect::<Result<_>>()?;
    c.internal_ca = s
        .internal_ca
        .filter(|p| !p.is_empty())
        .map(|p| dataengine::net::Ca::read(p.as_ref()))
        .transpose()?;
    let one = |v: Option<String>| given(v.into_iter().collect()).pop();
    c.gateway = one(s.gateway);
    c.contact = one(s.contact);
    c.updates_url = one(s.updates_url);
    c.ldap = s
        .ldap_config
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| LdapConfig::read(&p))
        .transpose()?;
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(maps_server::run(c))
}

pub fn state(data: PathBuf, s: State) -> Result<()> {
    let config = |d: StateDir| maps_server::Config::new(data, d.state_dir);
    match s {
        State::Backup { state, out } => {
            backup::backup(&config(state), &out)?;
            println!("{}", out.display());
            println!("The encryption key is not in the backup: keep master.key separately.");
        }
        State::Restore { state, from } => {
            if let Some(old) = backup::restore(&config(state), &from)? {
                println!("the previous database is kept in {}", old.display());
            }
        }
        State::RotateKeys { state, drop_old } => {
            let n = backup::rotate_keys(&config(state), drop_old)?;
            println!("{n} records encrypted with the new key");
        }
        State::CreateOrg {
            state,
            organization,
            login,
            name,
        } => {
            if std::io::stdin().is_terminal() {
                bail!("give the password on standard input: it must not stay in the shell history");
            }
            let password = std::io::read_to_string(std::io::stdin()).context("password")?;
            let password = password.trim_end_matches(['\r', '\n']);
            let name = name.as_deref().unwrap_or(&login);
            let id = backup::create_org(&config(state), &organization, &login, name, password)?;
            println!("{id}");
        }
        State::VerifyAudit { state } => {
            println!("{} entries, intact", backup::verify_audit(&config(state))?);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[derive(clap::Parser)]
    struct Line {
        #[command(flatten)]
        serve: super::Serve,
    }

    #[test]
    fn an_empty_authority_is_none() {
        // As an empty line in the file of settings.
        let l: Line = clap::Parser::parse_from(["jmaps", "--internal-ca", ""]);
        assert!(l.serve.internal_ca.is_some_and(|p| p.is_empty()));
    }

    #[test]
    fn empty_values_are_not_given() {
        let v = |s: &[&str]| super::given(s.iter().map(|s| s.to_string()).collect());
        assert!(v(&[""]).is_empty());
        assert_eq!(v(&["10.0.0.0/8", " ::1", ""]), ["10.0.0.0/8", "::1"]);
    }
}
