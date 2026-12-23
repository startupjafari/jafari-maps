//! Signed map packages and the keys for them.

use crate::data::region_dir;
use anyhow::{Context, Result, bail, ensure};
use mappackage::{
    Control, Error, PackOptions, PackageInfo, PublicKey, Run, SigningKey, TrustStore,
};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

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
        /// Only these files: tiles.jgf,search.jgf
        #[arg(long, value_delimiter = ',')]
        files: Option<Vec<String>>,
        #[arg(long, env = "JMAPS_PACKAGE_KEY")]
        key: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// Show what is in a package and who signed it.
    Inspect {
        #[command(flatten)]
        state: State,
        package: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Install a package of a trusted signer. Interrupted, it continues.
    Install {
        #[command(flatten)]
        state: State,
        package: PathBuf,
        /// Make it the current version; a running server follows.
        #[arg(long)]
        activate: bool,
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
    format!("{:.1} MB", bytes as f64 / 1e6)
}

fn show(i: &PackageInfo) {
    println!("{} {}, built {}", i.dataset, i.version, i.created);
    println!("  package {}, dataset {}", mb(i.bytes), mb(i.unpacked));
    for f in &i.files {
        println!("  {:16} {}", f.name, mb(f.bytes));
    }
    for s in &i.sources {
        println!("  {} {}, {}", s.attribution, s.version, s.license);
    }
    if let Some(base) = &i.needs {
        println!("  an update: version {base} must be installed");
    }
    match &i.trusted_by {
        Some(name) => println!("  signed by {name}, {}", i.signer),
        None => println!("  signed by an UNKNOWN key {}", i.signer),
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
            files,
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
            let o = PackOptions {
                files,
                base: base.map(|b| dir.join(b)),
            };
            let key = SigningKey::load(&key)?;
            let i = mappackage::create(&dir.join(version), &out, &key, &o, &progress)?;
            println!("{}: {} {}", out.display(), i.dataset, i.version);
            println!("  package {}, dataset {}", mb(i.bytes), mb(i.unpacked));
        }
        Package::Inspect {
            state,
            package,
            json,
        } => {
            let i = mappackage::inspect(&package, &state.trust()?)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&i)?);
            } else {
                show(&i);
            }
        }
        Package::Install {
            state,
            package,
            activate,
        } => {
            let i = match mappackage::install(&package, data, &state.trust()?, &progress) {
                Err(e @ Error::Untrusted(_)) => bail!(
                    "{e}. If you know its owner, compare the fingerprint with them \
                     and add their key: `jmaps package trust <file.pub>`"
                ),
                r => r?,
            };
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
