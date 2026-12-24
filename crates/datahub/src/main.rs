//! `jmaps-hub`: collects open data, packs and publishes it for servers that
//! cannot or should not do it themselves.

use anyhow::{Context, Result, bail, ensure};
use clap::{Parser, Subcommand};
use dataengine::definition::Format;
use dataengine::{Definition, Mode, net};
use datahub::hub::{self, Hub, Pack, PackMap};
use datahub::listen::{self, CertStore, Tls};
use datahub::{publish, region, serve};
use mappackage::{Control, PackageInfo, PackageKind, PublicKey, Run, SigningKey, TrustStore};
use std::io::{IsTerminal, Read};
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use zeroize::Zeroizing;

static STOP: AtomicBool = AtomicBool::new(false);

#[derive(Parser)]
#[command(name = "jmaps-hub", version, about = "Jafari Data Hub")]
struct Cli {
    /// The hub's own directory: database, packages, repository.
    #[arg(long, global = true, env = "JMAPS_HUB_DIR", default_value = "hub")]
    dir: PathBuf,
    /// Directory with `datasets/`: maps to pack.
    #[arg(long, global = true, env = "JMAPS_DATA", default_value = "data")]
    data: PathBuf,
    /// Signing key made by `jmaps package keygen`.
    #[arg(long, global = true, env = "JMAPS_PACKAGE_KEY")]
    key: Option<PathBuf>,
    /// HTTP proxy that all requests go through, `http://host:port`.
    #[arg(long, global = true, env = "JMAPS_GATEWAY")]
    gateway: Option<String>,
    /// Address or page given to the sources that ask for a contact.
    #[arg(long, global = true, env = "JMAPS_CONTACT")]
    contact: Option<String>,
    /// Networks of the organization that internal sources may be in:
    /// `10.0.0.0/8,192.168.1.0/24`.
    #[arg(long, global = true, env = "JMAPS_INTERNAL_NET", value_delimiter = ',')]
    internal_net: Vec<String>,
    /// PEM file with the certificate authority of the organization: trusted,
    /// beside those of the system, for https to addresses of --internal-net.
    #[arg(long, global = true, env = "JMAPS_INTERNAL_CA", value_name = "FILE")]
    internal_ca: Option<PathBuf>,
    /// Open no connections to the internet: only files and internal sources.
    #[arg(long, global = true)]
    offline: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Sources: what there is, and their descriptions.
    #[command(subcommand)]
    Sources(Sources),
    /// Keys of the sources that need one.
    #[command(subcommand)]
    Key(Key),
    /// Load the enabled sources, or the named ones, now.
    Sync {
        #[arg(long, value_delimiter = ',')]
        source: Vec<String>,
        #[arg(long, value_delimiter = ',')]
        theme: Vec<String>,
    },
    /// Load a file into a source without an address.
    Import {
        source: String,
        file: PathBuf,
        /// geojson, csv, json, xml, kml, gpx, geoparquet, shapefile, geopackage
        #[arg(long)]
        format: String,
    },
    /// Pack layers into a signed package.
    Pack(PackArgs),
    /// Pack a map built by `jmaps build`.
    PackMap {
        dataset: String,
        /// The current version by default.
        #[arg(long)]
        version: Option<String>,
        /// Make an update for servers that have this version.
        #[arg(long)]
        base: Option<String>,
        /// Only these files: tiles.jgf,search.jgf
        #[arg(long, value_delimiter = ',')]
        files: Option<Vec<String>>,
        /// Name of the area, for people.
        #[arg(long)]
        region: Option<String>,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Put the packages into the repository and sign its catalogue.
    Publish {
        /// `<dir>/repo` by default.
        repository: Option<PathBuf>,
        /// Versions kept of every map and series.
        #[arg(long, default_value_t = 5)]
        keep: usize,
    },
    /// Give the repository out over HTTPS or HTTP, read only.
    Serve {
        repository: Option<PathBuf>,
        #[arg(long, env = "JMAPS_HUB_LISTEN", default_value = "127.0.0.1:9240")]
        listen: SocketAddr,
        /// PEM certificate chain, the own certificate first. Renewed files
        /// are taken over without a restart.
        #[arg(long, env = "JMAPS_HUB_TLS_CERT", requires = "tls_key")]
        tls_cert: Option<PathBuf>,
        /// PEM private key.
        #[arg(long, env = "JMAPS_HUB_TLS_KEY", requires = "tls_cert")]
        tls_key: Option<PathBuf>,
        /// Without TLS, listen on more than the machine itself: whoever is on
        /// the way sees the data.
        #[arg(long, env = "JMAPS_HUB_INSECURE")]
        insecure: bool,
    },
    /// Sync, pack and publish again and again.
    Run {
        #[command(flatten)]
        pack: Series,
        /// Maps to pack when they get a new version.
        #[arg(long, value_delimiter = ',')]
        maps: Vec<String>,
        /// Minutes between passes; every source keeps its own schedule.
        #[arg(long, default_value_t = 60, value_parser = clap::value_parser!(u64).range(1..))]
        every: u64,
        #[arg(long, default_value_t = 5)]
        keep: usize,
        /// One pass, for an outside schedule.
        #[arg(long)]
        once: bool,
    },
    /// Check a published repository: signatures, hashes, contents.
    Verify {
        repository: Option<PathBuf>,
        /// Public key of its owner; the hub's own signing key by default.
        #[arg(long, value_name = "PUB")]
        trust: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum Sources {
    List {
        #[arg(long)]
        json: bool,
    },
    /// Check descriptions without any request; without files, the built-in ones.
    Check {
        files: Vec<PathBuf>,
    },
    /// Add a source from its description.
    Add {
        file: PathBuf,
    },
    Remove {
        source: String,
    },
    Enable {
        source: String,
    },
    Disable {
        source: String,
    },
}

#[derive(Subcommand)]
enum Key {
    /// Read a key from the standard input, so that it stays out of the
    /// history and the list of processes.
    Set {
        source: String,
    },
    Remove {
        source: String,
    },
}

/// What a series of packages consists of.
#[derive(clap::Args)]
struct Series {
    /// Sources; with --theme too, all of both. By default everything whose
    /// license lets the data be passed on.
    #[arg(long, value_delimiter = ',')]
    layers: Vec<String>,
    #[arg(long, value_delimiter = ',')]
    theme: Vec<String>,
    /// Name of the series: servers look for updates by it.
    #[arg(long, default_value = "layers")]
    id: String,
    /// Only objects in this box: west,south,east,north.
    #[arg(long, value_delimiter = ',', num_args = 4, allow_hyphen_values = true)]
    bbox: Option<Vec<f64>>,
    /// Only objects in the box of an administrative unit: <map>:<name>, such as
    /// "kazakhstan:Алматинская область". The border is taken from that map.
    #[arg(long, conflicts_with = "bbox")]
    region: Option<String>,
}

#[derive(clap::Args)]
struct PackArgs {
    #[command(flatten)]
    series: Series,
    /// By default the time.
    #[arg(long)]
    version: Option<String>,
    /// Pack only the differences from this package: its file or version.
    #[arg(long)]
    base: Option<String>,
    #[arg(long)]
    out: Option<PathBuf>,
}

impl Series {
    fn pack(&self, data: &Path) -> Result<Pack> {
        let mut region = None;
        let bbox = if let Some(r) = &self.region {
            let (map, name) = r
                .split_once(':')
                .context("--region is <map>:<name of the unit>")?;
            let dir = hub::dataset(data, map)?;
            let v = hub::current(&dir).with_context(|| format!("there is no map {map:?}"))?;
            region = Some(name.to_owned());
            Some(region::find(&dir.join(v).join("features.jgf"), name)?)
        } else {
            match self.bbox.as_deref() {
                Some(&[w, s, e, n]) => Some([w, s, e, n]),
                Some(_) => bail!("--bbox is west,south,east,north"),
                None => None,
            }
        };
        Ok(Pack {
            layers: self.layers.clone(),
            themes: self.theme.clone(),
            id: self.id.clone(),
            version: None,
            base: None,
            region,
            bbox,
            out: None,
        })
    }
}

/// Stops when the process is asked to.
struct Steer;

impl Control for Steer {
    fn progress(&self, _: u64, _: u64) {}
    fn state(&self) -> Run {
        if STOP.load(Ordering::Relaxed) {
            Run::Cancel
        } else {
            Run::Go
        }
    }
}

fn policy(cli: &Cli) -> Result<net::Policy> {
    let some = |s: &Option<String>| s.clone().filter(|s| !s.trim().is_empty());
    let mut internal = Vec::new();
    for n in cli.internal_net.iter().map(|n| n.trim()) {
        if n.is_empty() {
            continue;
        }
        let bad = || format!("bad network {n:?}");
        let (a, bits) = n.split_once('/').with_context(bad)?;
        let a: IpAddr = a.parse().with_context(bad)?;
        let bits: u8 = bits.parse().with_context(bad)?;
        ensure!(bits <= if a.is_ipv4() { 32 } else { 128 }, "{}", bad());
        internal.push((a, bits));
    }
    let ca = cli.internal_ca.as_deref().map(net::Ca::read).transpose()?;
    ensure!(
        ca.is_none() || !internal.is_empty(),
        "--internal-ca is for servers of --internal-net, and that is not given"
    );
    Ok(net::Policy {
        air_gapped: cli.offline,
        internal,
        ca,
        gateway: some(&cli.gateway),
        contact: some(&cli.contact),
    })
}

fn open(cli: &Cli) -> Result<Hub> {
    let mode = if cli.offline {
        Mode::AirGapped
    } else {
        Mode::Online
    };
    Hub::open(&cli.dir, mode, policy(cli)?)
}

fn key(cli: &Cli) -> Result<SigningKey> {
    let path = (cli.key.as_ref())
        .filter(|p| !p.as_os_str().is_empty())
        .context("a signing key is needed: --key, made by `jmaps package keygen`")?;
    Ok(SigningKey::load(path)?)
}

fn mb(bytes: u64) -> String {
    if bytes < 1_000_000 {
        format!("{:.1} KB", bytes as f64 / 1e3)
    } else {
        format!("{:.1} MB", bytes as f64 / 1e6)
    }
}

fn show(path: &Path, i: &PackageInfo) {
    println!(
        "{}: {} {}, {}",
        path.display(),
        i.dataset,
        i.version,
        mb(i.bytes)
    );
    if let Some(b) = &i.base {
        println!("  an update for {b}");
    }
    if let Some(c) = i.changes {
        println!(
            "  added {}, changed {}, removed {}",
            c.added, c.changed, c.removed
        );
    }
    for l in &i.layers {
        println!(
            "  {} version {}: {} objects, {}",
            l.source, l.version, l.objects, l.license
        );
    }
}

fn format(name: &str) -> Result<Format> {
    serde_json::from_value(name.into()).with_context(|| format!("unknown format {name:?}"))
}

fn sources(cli: &Cli, command: &Sources) -> Result<()> {
    let enable = |id: &str, on: bool| -> Result<()> {
        let patch = dataengine::Patch {
            enabled: Some(on),
            ..Default::default()
        };
        Ok(open(cli)?.engine.update(id, patch)?)
    };
    match command {
        Sources::List { json } => {
            let all = open(cli)?.engine.sources()?;
            if *json {
                println!("{}", serde_json::to_string_pretty(&all)?);
                return Ok(());
            }
            for s in all {
                let d = &s.definition;
                let state = match (&s.blocked, s.enabled) {
                    (Some(b), _) => b.as_str(),
                    (None, true) => "enabled",
                    (None, false) => "disabled",
                };
                let data = s.current.as_ref().map_or("no data".into(), |v| {
                    format!("version {}, {} objects", v.version, v.objects)
                });
                let pack = if d.license.redistribute {
                    "may be packed"
                } else {
                    "not for packages"
                };
                println!("{:28} {:12} {state:16} {data}, {pack}", d.id, d.theme);
            }
            Ok(())
        }
        Sources::Check { files } => check(files),
        Sources::Add { file } => {
            let text = std::fs::read_to_string(file).with_context(|| file.display().to_string())?;
            let d: Definition = toml::from_str(&text)?;
            Ok(open(cli)?.engine.add(d)?)
        }
        Sources::Remove { source } => Ok(open(cli)?.engine.remove(source)?),
        Sources::Enable { source } => enable(source, true),
        Sources::Disable { source } => enable(source, false),
    }
}

fn serve(dir: PathBuf, listen: SocketAddr, tls: Option<Tls>, insecure: bool) -> Result<()> {
    ensure!(
        tls.is_some() || insecure || listen.ip().to_canonical().is_loopback(),
        "{listen} is open to the network, and without TLS everybody on the way sees the data: \
         give --tls-cert and --tls-key, or, knowing that, --insecure (JMAPS_HUB_INSECURE=true)"
    );
    let certs = tls.map(CertStore::open).transpose()?;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    rt.block_on(async {
        let socket = tokio::net::TcpListener::bind(listen)
            .await
            .with_context(|| format!("cannot listen on {listen}"))?;
        let address = socket.local_addr()?;
        tracing::info!(%address, tls = certs.is_some(), dir = %dir.display(), "serving");
        if certs.is_none() && !address.ip().to_canonical().is_loopback() {
            tracing::warn!("the data travels unencrypted: configure TLS");
        }
        listen::run(
            socket,
            certs,
            serve::router(dir),
            listen::Limits::default(),
            signal(),
        )
        .await
    })
}

async fn signal() {
    use tokio::signal::unix::{SignalKind, signal};
    let Ok(mut term) = signal(SignalKind::terminate()) else {
        return std::future::pending().await;
    };
    tokio::select! {
        _ = term.recv() => {}
        _ = tokio::signal::ctrl_c() => {}
    }
}

/// One pass of `run`: `Err` if packages could not be made or published.
fn pass(cli: &Cli, hub: &Hub, series: &Series, maps: &[String], keep: usize) -> Result<()> {
    let key = key(cli)?;
    let (failed, ran) = if series.layers.is_empty() && series.theme.is_empty() {
        hub.sync(&[], &[], true)?
    } else {
        hub.sync(&series.layers, &series.theme, true)?
    };
    let mut news = !cli.dir.join("repo").join("catalog.json").exists();
    let mut pack = series.pack(&cli.data)?;
    let ready = hub.engine.sources()?.iter().any(|s| s.current.is_some());
    if ready {
        let last = hub.last(PackageKind::Layers, &pack.id)?;
        pack.version = Some(hub::version_now());
        // Without a base the first package; then nothing or both kinds.
        let update = match &last {
            Some(l) if l.bbox == pack.bbox => {
                let mut p = pack.clone();
                p.base = Some(l.version.clone());
                match hub.pack(&p, &key, &Steer) {
                    Ok(r) => Some(Some(r)),
                    Err(e) if e.to_string() == hub::NOTHING_NEW => None,
                    Err(e) => return Err(e),
                }
            }
            _ => Some(None),
        };
        if let Some(update) = update {
            if let Some((path, i)) = &update {
                show(path, i);
            }
            let (path, i) = hub.pack(&pack, &key, &Steer)?;
            show(&path, &i);
            news = true;
        }
    }
    for id in maps {
        let dir = hub::dataset(&cli.data, id)?;
        let v = hub::current(&dir).with_context(|| format!("{id} has no current version"))?;
        let last = hub.last(PackageKind::Map, id)?;
        if last.as_ref().is_some_and(|l| l.version == v) {
            continue;
        }
        let mut o = PackMap {
            dataset: id.clone(),
            version: Some(v),
            ..PackMap::default()
        };
        if let Some(l) = last.filter(|l| dir.join(&l.version).is_dir()) {
            o.base = Some(l.version);
            let (path, i) = hub.pack_map(&cli.data, &o, &key, &Steer)?;
            show(&path, &i);
            o.base = None;
        }
        let (path, i) = hub.pack_map(&cli.data, &o, &key, &Steer)?;
        show(&path, &i);
        news = true;
    }
    if news {
        let c = publish::publish(&hub.packages(), &cli.dir.join("repo"), &key, keep)?;
        tracing::info!(packages = c.packages.len(), issued = c.issued, "published");
    }
    ensure!(failed == 0 || failed < ran, "no source could be loaded");
    Ok(())
}

/// Lets a long operation see that the process is asked to stop.
fn watch(hub: &Hub) {
    let engine = hub.engine.clone();
    std::thread::spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return;
        };
        rt.block_on(signal());
        STOP.store(true, Ordering::Relaxed);
        engine.stop();
    });
}

fn check(files: &[PathBuf]) -> Result<()> {
    let mut bad = 0;
    let mut one = |name: &str, r: Result<Definition>| match r {
        Ok(d) => println!("{name}: {} is valid", d.id),
        Err(e) => {
            bad += 1;
            eprintln!("{name}: {e:#}");
        }
    };
    if files.is_empty() {
        for d in datahub::hub::builtin()? {
            one("built-in", Ok(d));
        }
    }
    for f in files {
        let name = f.display().to_string();
        one(&name, datahub::hub::read_definition(f));
    }
    ensure!(bad == 0, "{bad} descriptions are not valid");
    Ok(())
}

fn main() -> Result<()> {
    // Compose passes variables that are not set as empty ones; clap would
    // take them for values.
    for name in [
        "JMAPS_HUB_DIR",
        "JMAPS_DATA",
        "JMAPS_PACKAGE_KEY",
        "JMAPS_GATEWAY",
        "JMAPS_CONTACT",
        "JMAPS_INTERNAL_NET",
        "JMAPS_INTERNAL_CA",
        "JMAPS_HUB_LISTEN",
        "JMAPS_HUB_TLS_CERT",
        "JMAPS_HUB_TLS_KEY",
        "JMAPS_HUB_INSECURE",
    ] {
        if std::env::var_os(name).is_some_and(|v| v.is_empty()) {
            // SAFETY: nothing else runs yet, so nobody reads the environment.
            unsafe { std::env::remove_var(name) };
        }
    }
    let cli = Cli::parse();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .with_ansi(std::io::stderr().is_terminal())
        .with_writer(std::io::stderr)
        .init();
    let repo = |r: &Option<PathBuf>| r.clone().unwrap_or_else(|| cli.dir.join("repo"));
    match &cli.command {
        Command::Sources(s) => sources(&cli, s)?,
        Command::Key(Key::Set { source }) => {
            let mut text = Zeroizing::new(String::new());
            std::io::stdin().take(4096).read_to_string(&mut text)?;
            let value = text.trim();
            ensure!(
                !value.is_empty(),
                "the key is expected on the standard input"
            );
            open(&cli)?.engine.set_key(source, Some(value))?;
        }
        Command::Key(Key::Remove { source }) => open(&cli)?.engine.set_key(source, None)?,
        Command::Sync { source, theme } => {
            let hub = open(&cli)?;
            watch(&hub);
            let (failed, ran) = hub.sync(source, theme, false)?;
            ensure!(failed == 0, "{failed} of {ran} sources failed");
        }
        Command::Import {
            source,
            file,
            format: name,
        } => {
            let r = open(&cli)?
                .engine
                .import_file(source, format(name)?, file)?;
            println!("{}", serde_json::to_string_pretty(&r)?);
            use dataengine::RunState::{Done, Unchanged};
            ensure!(
                matches!(r.state, Done | Unchanged),
                "the file was not taken"
            );
        }
        Command::Pack(a) => {
            let mut p = a.series.pack(&cli.data)?;
            p.version.clone_from(&a.version);
            p.base.clone_from(&a.base);
            p.out.clone_from(&a.out);
            let hub = open(&cli)?;
            watch(&hub);
            let (path, i) = hub.pack(&p, &key(&cli)?, &Steer)?;
            show(&path, &i);
        }
        Command::PackMap {
            dataset,
            version,
            base,
            files,
            region,
            out,
        } => {
            let o = PackMap {
                dataset: dataset.clone(),
                version: version.clone(),
                base: base.clone(),
                files: files.clone(),
                region: region.clone(),
                out: out.clone(),
            };
            let (path, i) = hub::pack_map(&cli.dir, &cli.data, &o, &key(&cli)?, &Steer)?;
            show(&path, &i);
        }
        Command::Publish { repository, keep } => {
            let to = repo(repository);
            let c = publish::publish(&cli.dir.join("packages"), &to, &key(&cli)?, *keep)?;
            println!(
                "{}: {} packages, issued {}",
                to.display(),
                c.packages.len(),
                c.issued
            );
        }
        Command::Serve {
            repository,
            listen,
            tls_cert,
            tls_key,
            insecure,
        } => {
            let tls = (tls_cert.clone().zip(tls_key.clone())).map(|(cert, key)| Tls { cert, key });
            serve(repo(repository), *listen, tls, *insecure)?;
        }
        Command::Run {
            pack,
            maps,
            every,
            keep,
            once,
        } => {
            key(&cli)?; // now, not after the first download
            let hub = open(&cli)?;
            watch(&hub);
            loop {
                let r = pass(&cli, &hub, pack, maps, *keep);
                if STOP.load(Ordering::Relaxed) {
                    break;
                }
                if *once {
                    return r;
                }
                if let Err(e) = r {
                    tracing::error!(error = format!("{e:#}"), "the pass failed; will try again");
                }
                for _ in 0..*every * 60 {
                    std::thread::sleep(Duration::from_secs(1));
                    if STOP.load(Ordering::Relaxed) {
                        return Ok(());
                    }
                }
            }
        }
        Command::Verify { repository, trust } => {
            let tmp = tempfile::tempdir()?;
            let mut t = TrustStore::open(tmp.path())?;
            match trust {
                Some(p) => {
                    let text =
                        std::fs::read_to_string(p).with_context(|| p.display().to_string())?;
                    let (name, k) = PublicKey::parse(&text)?;
                    t.add(&name, k)?;
                }
                None => t.add("hub", key(&cli)?.public())?,
            }
            let s = publish::verify(&repo(repository), &t)?;
            println!(
                "{} packages are right, issued {}, signed by {}",
                s.catalog.packages.len(),
                s.catalog.issued,
                s.signer
            );
        }
    }
    Ok(())
}
