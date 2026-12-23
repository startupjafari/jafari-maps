//! Signed map packages and the keys for them.

use crate::data::region_dir;
use anyhow::{Context, Result, bail, ensure};
use dataengine::Engine;
use mappackage::{
    About, Changes, Control, Error, FileState, InstallOptions, LayerRecord, PackOptions,
    PackageInfo, PackageKind, PublicKey, Run, SigningKey, TrustStore,
};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(clap::Args)]
pub struct State {
    /// The server's own files; trusted keys are in `trust/` there.
    #[arg(long, env = "JMAPS_STATE", default_value = "state")]
    state_dir: PathBuf,
}

impl State {
    fn trust(&self) -> Result<TrustStore> {
        Ok(TrustStore::open(&self.state_dir.join("trust"))?)
    }

    /// The layers of the server. Nothing is requested from anywhere.
    fn engine(&self) -> Result<Engine> {
        let options = dataengine::Options {
            dir: self.state_dir.join("engine"),
            mode: dataengine::Mode::AirGapped,
            net: dataengine::net::Policy {
                air_gapped: true,
                ..Default::default()
            },
            secrets: Arc::new(NoSecrets),
            geocoder: None,
            keep: 10,
        };
        Engine::open(options).map_err(|e| match e {
            dataengine::Error::Busy => anyhow::anyhow!(
                "the server is running and holds its layers: install the package in \
                 its administration, or stop it first"
            ),
            e => e.into(),
        })
    }
}

/// Keys of sources are not needed for packages; the server's key file stays
/// closed.
struct NoSecrets;

impl dataengine::Secrets for NoSecrets {
    fn seal(&self, _: &[u8]) -> Result<Vec<u8>> {
        bail!("keys of sources are not available here")
    }
    fn open(&self, _: &[u8]) -> Result<zeroize::Zeroizing<Vec<u8>>> {
        bail!("keys of sources are not available here")
    }
}

#[derive(clap::Subcommand)]
pub enum Package {
    /// Create a signing key. The public half is written next to it, `.pub`:
    /// give that one to those who install the packages.
    Keygen {
        key: PathBuf,
        /// Name of the owner as it will be shown to them: "Отдел карт".
        #[arg(long)]
        name: String,
    },
    /// Trust the owner of a public key, or list the trusted keys.
    Trust {
        #[command(flatten)]
        state: State,
        /// A `.pub` file. Compare the fingerprint with its owner by another
        /// way than the one the file came.
        file: Option<PathBuf>,
        /// Stop trusting a key by its name.
        #[arg(long, conflicts_with = "file")]
        remove: Option<String>,
    },
    /// Pack a dataset, or its differences from another version.
    Create {
        region: String,
        /// The current version by default.
        #[arg(long)]
        version: Option<String>,
        /// Make an update for servers that have this version.
        #[arg(long, value_name = "VERSION")]
        base: Option<String>,
        /// Make a larger update, for servers older than 0.3 and for those that
        /// answer `cannot_rebuild`.
        #[arg(long, requires = "base")]
        plain: bool,
        /// Only these files: tiles.jgf,search.jgf
        #[arg(long, value_delimiter = ',')]
        files: Option<Vec<String>>,
        /// Name of the area for those who will install it: "Алматы қаласы".
        #[arg(long)]
        area: Option<String>,
        #[arg(long, env = "JMAPS_PACKAGE_KEY")]
        key: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// Show what is in a package, who signed it and what it would change here.
    Inspect {
        #[command(flatten)]
        state: State,
        package: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Install a package of a trusted signer. Interrupted, it continues.
    /// Layers are in use at once; for them the server has to be stopped.
    Install {
        #[command(flatten)]
        state: State,
        package: PathBuf,
        /// Make it the current version; a running server follows.
        #[arg(long)]
        activate: bool,
        /// Install it even if it is older than what is in use.
        #[arg(long)]
        allow_older: bool,
    },
    /// Remove what an interrupted installation of the package left.
    Discard { package: PathBuf },
    /// Sign a text file, such as a list of checksums: the signature is
    /// written next to it, `.sig`. OpenSSL can check it.
    Sign {
        #[arg(long, env = "JMAPS_PACKAGE_KEY")]
        key: PathBuf,
        file: PathBuf,
    },
    /// Check a signature made by `sign` against the trusted keys, or against
    /// one public key.
    VerifySignature {
        #[command(flatten)]
        state: State,
        #[arg(long, value_name = "PUB")]
        key: Option<PathBuf>,
        file: PathBuf,
    },
}

fn beside(file: &Path, extension: &str) -> PathBuf {
    file.with_added_extension(extension)
}

/// Prints a line for every tenth.
struct Lines(Mutex<u64>);

impl Control for Lines {
    fn progress(&self, done: u64, total: u64) {
        let part = done * 10 / total.max(1);
        let mut l = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if part > *l {
            *l = part;
            eprintln!("  {}%", part * 10);
        }
    }
    fn state(&self) -> Run {
        Run::Go
    }
}

fn mb(bytes: u64) -> String {
    if bytes < 1_000_000 {
        format!("{:.1} KB", bytes as f64 / 1e3)
    } else {
        format!("{:.1} MB", bytes as f64 / 1e6)
    }
}

fn time(t: i64) -> String {
    mappackage::time(t).unwrap_or_else(|| t.to_string())
}

fn numbers(c: &Changes) -> String {
    format!("+{} ~{} -{}", c.added, c.changed, c.removed)
}

fn show(i: &PackageInfo) {
    let what = match i.kind {
        PackageKind::Map => "map",
        PackageKind::Layers => "layers",
    };
    println!("{what} {} {}, built {}", i.dataset, i.version, i.created);
    println!("  package {}, unpacked {}", mb(i.bytes), mb(i.unpacked));
    if let Some(r) = &i.region {
        println!("  area {r}");
    }
    if let Some([w, s, e, n]) = i.bbox {
        println!("  box {w:.3} {s:.3} {e:.3} {n:.3}");
    }
    if let Some(t) = &i.obtained {
        println!("  data of {t}");
    }
    if let Some(t) = &i.packed {
        println!("  packed {t}");
    }
    if i.layers.is_empty() {
        for f in &i.files {
            println!("  {:16} {}", f.name, mb(f.bytes));
        }
        for s in &i.sources {
            println!("  {} {}, {}", s.attribution, s.version, s.license);
        }
    }
    for l in &i.layers {
        let from = l.base.map_or(String::new(), |b| {
            let c = l.changes.map_or(String::new(), |c| numbers(&c));
            format!(", an update of version {b}: {c}")
        });
        println!(
            "  {:28} version {}, {} objects, loaded {}{from}",
            l.source,
            l.version,
            l.objects,
            time(l.fetched)
        );
        println!("  {:28} {}, {}", "", l.attribution, l.license);
    }
    if let Some(c) = &i.changes {
        println!("  objects: {}", numbers(c));
    }
    if let Some(base) = &i.needs {
        println!("  an update: version {base} must be installed");
    }
    match &i.trusted_by {
        Some(name) => println!("  signed by {name}, {}", i.signer),
        None => println!("  signed by an UNKNOWN key {}", i.signer),
    }
}

/// What the installation would change here.
fn show_map_preview(package: &Path, data: &Path, trust: &TrustStore) -> Result<()> {
    let p = mappackage::preview(package, data, trust)?;
    match &p.installed {
        Some(m) => println!("here: {} is in use, built {}", m.version, m.created),
        None => println!("here: there is no such map yet"),
    }
    if p.already {
        println!("  this version is installed");
        return Ok(());
    }
    if p.older {
        println!("  OLDER than the one in use: --allow-older is needed");
    }
    if !p.base_ready {
        println!("  its base is missing or differs: it cannot be installed");
    }
    for f in &p.files {
        let what = match f.state {
            FileState::Same => "the same",
            FileState::Changed => "changes",
            FileState::Added => "new",
            FileState::Removed => "is not in this version",
        };
        println!(
            "  {:16} {what}, {} from the package",
            f.name,
            mb(f.new_bytes)
        );
    }
    println!("  to be written {}, free {}", mb(p.need), mb(p.free));
    Ok(())
}

/// How a layer stands to the one in use.
fn show_layer_state(engine: &Engine, l: &LayerRecord) -> Result<()> {
    let now = match engine.source(&l.source) {
        Ok(s) => s.current,
        Err(dataengine::Error::NotFound) => None,
        Err(e) => return Err(e.into()),
    };
    let text = match now {
        None if l.base.is_some() => "not here: an update cannot be installed".into(),
        None => "will be new".into(),
        Some(v) => {
            let mut t = format!("version {} of {} is in use", v.version, time(v.fetched));
            if v.fetched > l.fetched {
                t += ", the package is OLDER: --allow-older is needed";
            }
            if v.version != l.version && l.base.is_some_and(|b| b != v.version) {
                t += ", the update is for another version";
            }
            t
        }
    };
    println!("  {:28} {text}", l.source);
    Ok(())
}

fn install_layers(
    package: &Path,
    data: &Path,
    state: &State,
    allow_older: bool,
    c: &dyn Control,
) -> Result<()> {
    let trust = state.trust()?;
    // Before the long part: a running server is a reason to stop now.
    let engine = state.engine()?;
    let u =
        mappackage::unpack_layers(package, &data.join("staging"), &trust, c).map_err(explain)?;
    let r = engine.preview_layers(&u.files).and_then(|p| {
        let runs = engine.import_layers(&u.files, allow_older)?;
        Ok((p, runs))
    });
    let info = u.info.clone();
    u.remove()?;
    let (previews, runs) = r.map_err(|e| match e {
        dataengine::Error::Older => anyhow::anyhow!("{e}: --allow-older installs it anyway"),
        dataengine::Error::WrongBase => anyhow::anyhow!(
            "{e}: install the package it follows ({}) or a whole one",
            info.base.as_deref().unwrap_or("unknown")
        ),
        e => e.into(),
    })?;
    println!("{} {} installed", info.dataset, info.version);
    for ((head, c), run) in previews.iter().zip(runs) {
        println!(
            "  {:28} version {}: +{} ~{} -{}",
            head.definition.id,
            run.version.unwrap_or(head.version),
            c.added,
            c.changed,
            c.removed
        );
    }
    Ok(())
}

fn explain(e: Error) -> anyhow::Error {
    match e {
        Error::Untrusted(_) => anyhow::anyhow!(
            "{e}. If you know its owner, compare the fingerprint with them \
             and add their key: `jmaps package trust <file.pub>`"
        ),
        Error::Older { .. } => anyhow::anyhow!("{e}. --allow-older installs it anyway"),
        e => e.into(),
    }
}

fn read_key(file: &Path) -> Result<(String, PublicKey)> {
    let text = std::fs::read_to_string(file).with_context(|| file.display().to_string())?;
    Ok(PublicKey::parse(&text)?)
}

pub fn run(data: &Path, p: Package) -> Result<()> {
    let progress = Lines(Mutex::new(0));
    match p {
        Package::Keygen { key, name } => {
            let public = beside(&key, "pub");
            ensure!(!public.exists(), "{} exists already", public.display());
            // Before the secret half is made: a bad name must not leave one.
            mappackage::check_key_name(&name)?;
            let k = SigningKey::generate(&key)?.public();
            std::fs::write(&public, k.line(&name))?;
            println!("{}: secret, keep a copy", key.display());
            println!(
                "{}: give it to those who install packages",
                public.display()
            );
            println!("fingerprint {}", k.fingerprint());
        }
        Package::Trust {
            state,
            file,
            remove,
        } => {
            let mut trust = state.trust()?;
            if let Some(name) = remove {
                ensure!(trust.remove(&name)?, "there is no key {name:?}");
            } else if let Some(file) = file {
                let (name, key) = read_key(&file)?;
                trust.add(&name, key)?;
            }
            for (name, key) in trust.keys() {
                println!("{}  {name}", key.fingerprint());
            }
        }
        Package::Create {
            region,
            version,
            base,
            plain,
            files,
            area,
            key,
            out,
        } => {
            let dir = region_dir(data, &region)?;
            let version = match version {
                Some(v) => v,
                None => std::fs::read_to_string(dir.join("current"))
                    .with_context(|| format!("{region} has no current version"))?
                    .trim()
                    .to_owned(),
            };
            let set = dir.join(version);
            let o = PackOptions {
                files,
                base: base.map(|b| dir.join(b)),
                plain,
            };
            let key = SigningKey::load(&key)?;
            ensure!(!out.exists(), "{} exists already", out.display());
            let about = About {
                region: area,
                obtained: None,
                changes: match &o.base {
                    Some(b) => crate::data::count_changes(b, &set)?,
                    None => None,
                },
            };
            let i = mappackage::create_with(&set, &out, &key, &o, &about, &progress)?;
            println!("{}: {} {}", out.display(), i.dataset, i.version);
            println!("  package {}, dataset {}", mb(i.bytes), mb(i.unpacked));
        }
        Package::Inspect {
            state,
            package,
            json,
        } => {
            let trust = state.trust()?;
            let i = mappackage::inspect(&package, &trust)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&i)?);
                return Ok(());
            }
            show(&i);
            match i.kind {
                PackageKind::Map => show_map_preview(&package, data, &trust)?,
                // Looking must not create a database.
                PackageKind::Layers if state.state_dir.join("engine").is_dir() => {
                    match state.engine() {
                        Ok(engine) => {
                            println!("here:");
                            for l in &i.layers {
                                show_layer_state(&engine, l)?;
                            }
                        }
                        Err(e) => println!("here: {e}"),
                    }
                }
                PackageKind::Layers => println!("here: no layers are installed"),
            }
        }
        Package::Install {
            state,
            package,
            activate,
            allow_older,
        } => {
            let trust = state.trust()?;
            let kind = mappackage::inspect(&package, &trust)?.kind;
            if kind == PackageKind::Layers {
                return install_layers(&package, data, &state, allow_older, &progress);
            }
            let o = InstallOptions { allow_older };
            let i =
                mappackage::install_with(&package, data, &trust, &o, &progress).map_err(explain)?;
            let note = if i.already {
                "was installed already"
            } else {
                "installed"
            };
            println!("{} {} {note}: {}", i.dataset, i.version, i.path.display());
            if activate {
                geobuild::manifest::set_current(&region_dir(data, &i.dataset)?, &i.version)?;
                println!("{} {} is current", i.dataset, i.version);
            } else {
                println!("to switch: jmaps use {} {}", i.dataset, i.version);
            }
        }
        Package::Discard { package } => {
            let i = mappackage::inspect(&package, &TrustStore::default())?;
            mappackage::discard(data, &i.id)?;
        }
        Package::Sign { key, file } => {
            let key = SigningKey::load(&key)?;
            let text = std::fs::read(&file).with_context(|| file.display().to_string())?;
            let out = beside(&file, "sig");
            std::fs::write(&out, key.sign_text(&text)?)?;
            println!("{}: {}", out.display(), key.public().fingerprint());
        }
        Package::VerifySignature { state, key, file } => {
            let trust = match key {
                Some(k) => {
                    let tmp = tempfile::tempdir()?;
                    let mut t = TrustStore::open(tmp.path())?;
                    let (name, key) = read_key(&k)?;
                    t.add(&name, key)?;
                    t
                }
                None => state.trust()?,
            };
            let text = std::fs::read(&file).with_context(|| file.display().to_string())?;
            let sig = std::fs::read(beside(&file, "sig")).context("reading the signature")?;
            println!(
                "signed by {}",
                mappackage::verify_text(&text, &sig, &trust)?
            );
        }
    }
    Ok(())
}
