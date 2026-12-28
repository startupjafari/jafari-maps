//! Running the server and maintaining its database.

use anyhow::{Context, Result, bail};
use clitext::{say, tr};
use maps_server::{LdapConfig, Mode, Tls, backup};
use std::ffi::OsString;
use std::io::IsTerminal;
use std::net::SocketAddr;
use std::path::PathBuf;
use zeroize::Zeroizing;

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
    /// Jafari Nano, which understands requests to the map in plain words:
    /// http://127.0.0.1:8690. On this machine or in --internal-net.
    #[arg(long, env = "JMAPS_NANO_URL", value_name = "URL")]
    nano_url: Option<String>,
    /// The model Jafari Nano is asked for.
    #[arg(long, env = "JMAPS_NANO_MODEL", value_name = "ID")]
    nano_model: Option<String>,
    /// Let the model also answer general questions in its own words. A small
    /// one is often wrong; what it says is marked.
    #[arg(
        long,
        env = "JMAPS_NANO_ANSWERS",
        value_parser = clap::builder::FalseyValueParser::new()
    )]
    nano_answers: bool,
    /// Hears speech for Jafari Nano, deploy/voice/listen.py or whisper-server:
    /// http://127.0.0.1:8691. On this machine or in --internal-net.
    #[arg(long, env = "JMAPS_VOICE_LISTEN_URL", value_name = "URL")]
    voice_listen_url: Option<String>,
    /// Speaks for Jafari Nano, deploy/voice/speak.py: http://127.0.0.1:8692.
    #[arg(long, env = "JMAPS_VOICE_SPEAK_URL", value_name = "URL")]
    voice_speak_url: Option<String>,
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
    /// Keep the token for the repository of updates, made by `jmaps-hub token
    /// create`. It is read from standard input and stored encrypted.
    UpdatesToken {
        #[command(flatten)]
        state: StateDir,
        /// The address the token is for, as the server has it.
        #[arg(long, env = "JMAPS_UPDATES_URL", value_name = "URL")]
        updates_url: String,
        /// Forget the token instead.
        #[arg(long)]
        remove: bool,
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
    c.nano_url = one(s.nano_url);
    c.voice_listen_url = one(s.voice_listen_url);
    c.voice_speak_url = one(s.voice_speak_url);
    if let Some(m) = one(s.nano_model) {
        c.nano_model = m;
    }
    c.nano_answers = s.nano_answers;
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
            say!(
                kk: "Шифрлау кілті көшірмеде жоқ: master.key файлын бөлек сақтаңыз.",
                ru: "Ключа шифрования в копии нет: храните master.key отдельно.",
                en: "The encryption key is not in the backup: keep master.key separately.");
        }
        State::Restore { state, from } => {
            if let Some(old) = backup::restore(&config(state), &from)? {
                let old = old.display();
                say!(
                    kk: "бұрынғы дерекқор {old} ішінде сақталды", ru: "прежняя база осталась в {old}",
                    en: "the previous database is kept in {old}");
            }
        }
        State::RotateKeys { state, drop_old } => {
            let n = backup::rotate_keys(&config(state), drop_old)?;
            say!(
                kk: "жаңа кілтпен шифрланған жазбалар: {n}", ru: "записей зашифровано новым ключом: {n}",
                en: "{n} records encrypted with the new key");
        }
        State::CreateOrg {
            state,
            organization,
            login,
            name,
        } => {
            if std::io::stdin().is_terminal() {
                bail!(tr!(
                    kk: "құпиясөзді стандартты енгізу арқылы беріңіз: ол командалар тарихында қалмауы керек",
                    ru: "передайте пароль через стандартный ввод: он не должен остаться в истории команд",
                    en: "give the password on standard input: it must not stay in the shell history"));
            }
            let password = std::io::read_to_string(std::io::stdin())
                .with_context(|| tr!(kk: "құпиясөз", ru: "пароль", en: "password"))?;
            let password = password.trim_end_matches(['\r', '\n']);
            let name = name.as_deref().unwrap_or(&login);
            let id = backup::create_org(&config(state), &organization, &login, name, password)?;
            println!("{id}");
        }
        State::UpdatesToken {
            state,
            updates_url,
            remove,
        } => {
            let token = if remove {
                None
            } else {
                if std::io::stdin().is_terminal() {
                    bail!(tr!(
                        kk: "токенді стандартты енгізу арқылы беріңіз: ол командалар тарихында қалмауы керек",
                        ru: "передайте токен через стандартный ввод: он не должен остаться в истории команд",
                        en: "give the token on standard input: it must not stay in the shell history"));
                }
                Some(Zeroizing::new(std::io::read_to_string(std::io::stdin())?))
            };
            let token = token.as_ref().map(|t| t.trim());
            backup::updates_token(&config(state), updates_url.trim(), token)?;
        }
        State::VerifyAudit { state } => {
            let n = backup::verify_audit(&config(state))?;
            say!(kk: "{n} жазба, бүтін", ru: "записей {n}, журнал цел", en: "{n} entries, intact");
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
