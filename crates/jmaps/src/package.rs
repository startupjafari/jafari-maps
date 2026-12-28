//! Signed map packages and the keys for them.

use crate::data::{no_current, region_dir};
use anyhow::{Context, Result, bail, ensure};
use clitext::{say, tr, with_hint};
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
    pub fn at(dir: &Path) -> Self {
        Self {
            state_dir: dir.to_owned(),
        }
    }

    fn trust(&self) -> Result<TrustStore> {
        Ok(TrustStore::open(&self.state_dir.join("trust"))?)
    }

    /// The layers of the server. Nothing is requested from anywhere.
    pub(crate) fn engine(&self) -> Result<Engine> {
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
            dataengine::Error::Busy => anyhow::anyhow!(tr!(
                kk: "сервер жұмыс істеп тұр және қабаттарын ұстап тұр: пакетті оның басқару бөлімінде орнатыңыз немесе алдымен серверді тоқтатыңыз",
                ru: "сервер работает и держит свои слои: установите пакет в его управлении или сначала остановите сервер",
                en: "the server is running and holds its layers: install the package in its administration, or stop it first")),
            e => e.into(),
        })
    }
}

/// Keys of sources are not needed for packages; the server's key file stays
/// closed.
struct NoSecrets;

impl dataengine::Secrets for NoSecrets {
    fn seal(&self, _: &[u8]) -> Result<Vec<u8>> {
        bail!(no_keys())
    }
    fn open(&self, _: &[u8]) -> Result<zeroize::Zeroizing<Vec<u8>>> {
        bail!(no_keys())
    }
}

fn no_keys() -> String {
    tr!(
        kk: "дереккөздердің кілттері мұнда қолжетімсіз", ru: "ключи источников здесь недоступны",
        en: "keys of sources are not available here")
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
        let n = bytes as f64 / 1e3;
        tr!(kk: "{n:.1} КБ", ru: "{n:.1} КБ", en: "{n:.1} KB")
    } else {
        let n = bytes as f64 / 1e6;
        tr!(kk: "{n:.1} МБ", ru: "{n:.1} МБ", en: "{n:.1} MB")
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
        PackageKind::Map => tr!(kk: "карта", ru: "карта", en: "map"),
        PackageKind::Layers => tr!(kk: "қабаттар", ru: "слои", en: "layers"),
    };
    let (id, version, created) = (&i.dataset, &i.version, &i.created);
    say!(
        kk: "{what} {id} {version}, жиналған уақыты {created}", ru: "{what} {id} {version}, собрано {created}",
        en: "{what} {id} {version}, built {created}");
    let (packed, unpacked) = (mb(i.bytes), mb(i.unpacked));
    say!(
        kk: "  пакет {packed}, ашылғаны {unpacked}", ru: "  пакет {packed}, распакованный {unpacked}",
        en: "  package {packed}, unpacked {unpacked}");
    if let Some(r) = &i.region {
        say!(kk: "  аумағы {r}", ru: "  территория {r}", en: "  area {r}");
    }
    if let Some([w, s, e, n]) = i.bbox {
        say!(
            kk: "  рамкасы {w:.3} {s:.3} {e:.3} {n:.3}", ru: "  рамка {w:.3} {s:.3} {e:.3} {n:.3}",
            en: "  box {w:.3} {s:.3} {e:.3} {n:.3}");
    }
    if let Some(t) = &i.obtained {
        say!(kk: "  деректер уақыты {t}", ru: "  данные за {t}", en: "  data of {t}");
    }
    if let Some(t) = &i.packed {
        say!(kk: "  қапталған уақыты {t}", ru: "  упаковано {t}", en: "  packed {t}");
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
            tr!(
                kk: ", {b} нұсқасына жаңарту: {c}", ru: ", дополнение к версии {b}: {c}",
                en: ", an update of version {b}: {c}")
        });
        let (id, version, n, at) = (&l.source, l.version, l.objects, time(l.fetched));
        say!(
            kk: "  {id:28} {version} нұсқасы, {n} нысан, жүктелген уақыты {at}{from}",
            ru: "  {id:28} версия {version}, объектов {n}, загружено {at}{from}",
            en: "  {id:28} version {version}, {n} objects, loaded {at}{from}");
        println!("  {:28} {}, {}", "", l.attribution, l.license);
    }
    if let Some(c) = &i.changes {
        let c = numbers(c);
        say!(kk: "  нысандар: {c}", ru: "  объекты: {c}", en: "  objects: {c}");
    }
    if let Some(base) = &i.needs {
        say!(
            kk: "  жаңарту: {base} нұсқасы орнатылған болуы керек",
            ru: "  дополнение: должна быть установлена версия {base}",
            en: "  an update: version {base} must be installed");
    }
    let signer = &i.signer;
    match &i.trusted_by {
        Some(name) => say!(
            kk: "  қол қойған {name}, {signer}", ru: "  подписал {name}, {signer}",
            en: "  signed by {name}, {signer}"),
        None => say!(
            kk: "  БЕЛГІСІЗ кілтпен қол қойылған {signer}", ru: "  подписано НЕИЗВЕСТНЫМ ключом {signer}",
            en: "  signed by an UNKNOWN key {signer}"),
    }
}

/// What the installation would change here.
fn show_map_preview(package: &Path, data: &Path, trust: &TrustStore) -> Result<()> {
    let p = mappackage::preview(package, data, trust)?;
    match &p.installed {
        Some(m) => {
            let (version, created) = (&m.version, &m.created);
            say!(
                kk: "мұнда: {version} қолданыста, жиналған уақыты {created}",
                ru: "здесь: действует {version}, собрана {created}",
                en: "here: {version} is in use, built {created}");
        }
        None => say!(
            kk: "мұнда: мұндай карта әлі жоқ", ru: "здесь: такой карты ещё нет",
            en: "here: there is no such map yet"),
    }
    if p.already {
        say!(kk: "  бұл нұсқа орнатылған", ru: "  эта версия установлена", en: "  this version is installed");
        return Ok(());
    }
    if p.older {
        say!(
            kk: "  қолданыстағыдан ЕСКІ: --allow-older керек", ru: "  СТАРЕЕ действующей: нужен --allow-older",
            en: "  OLDER than the one in use: --allow-older is needed");
    }
    if !p.base_ready {
        say!(
            kk: "  негізі жоқ немесе өзгеше: орнату мүмкін емес",
            ru: "  основы нет или она другая: установить нельзя",
            en: "  its base is missing or differs: it cannot be installed");
    }
    for f in &p.files {
        let what = match f.state {
            FileState::Same => tr!(kk: "сол күйі", ru: "тот же", en: "the same"),
            FileState::Changed => tr!(kk: "өзгереді", ru: "изменится", en: "changes"),
            FileState::Added => tr!(kk: "жаңа", ru: "новый", en: "new"),
            FileState::Removed => tr!(
                kk: "бұл нұсқада жоқ", ru: "в этой версии его нет", en: "is not in this version"),
        };
        let (name, size) = (&f.name, mb(f.new_bytes));
        say!(
            kk: "  {name:16} {what}, пакеттен {size}", ru: "  {name:16} {what}, из пакета {size}",
            en: "  {name:16} {what}, {size} from the package");
    }
    let (need, free) = (mb(p.need), mb(p.free));
    say!(
        kk: "  жазылатыны {need}, бос орын {free}", ru: "  будет записано {need}, свободно {free}",
        en: "  to be written {need}, free {free}");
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
        None if l.base.is_some() => tr!(
            kk: "мұнда жоқ: жаңартуды орнату мүмкін емес", ru: "здесь нет: дополнение не установить",
            en: "not here: an update cannot be installed"),
        None => tr!(kk: "жаңа болады", ru: "будет новым", en: "will be new"),
        Some(v) => {
            let (version, at) = (v.version, time(v.fetched));
            let mut t = tr!(
                kk: "{version} нұсқасы қолданыста, уақыты {at}", ru: "действует версия {version} за {at}",
                en: "version {version} of {at} is in use");
            if v.fetched > l.fetched {
                t += &tr!(
                    kk: ", пакет ЕСКІ: --allow-older керек", ru: ", пакет СТАРЕЕ: нужен --allow-older",
                    en: ", the package is OLDER: --allow-older is needed");
            }
            if v.version != l.version && l.base.is_some_and(|b| b != v.version) {
                t += &tr!(
                    kk: ", жаңарту басқа нұсқаға арналған", ru: ", дополнение к другой версии",
                    en: ", the update is for another version");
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
        dataengine::Error::Older => with_hint(e, &how_older()),
        dataengine::Error::WrongBase => {
            let base = info.base.as_deref().unwrap_or("?");
            let what = tr!(
                kk: "Алдындағы пакетті ({base}) немесе толық пакетті орнатыңыз",
                ru: "Установите пакет, за которым он следует ({base}), или полный",
                en: "Install the package it follows ({base}) or a whole one");
            with_hint(e, &what)
        }
        e => e.into(),
    })?;
    let (id, version) = (&info.dataset, &info.version);
    say!(kk: "{id} {version} орнатылды", ru: "{id} {version} установлен", en: "{id} {version} installed");
    for ((head, c), run) in previews.iter().zip(runs) {
        let (id, version) = (&head.definition.id, run.version.unwrap_or(head.version));
        let c = format!("+{} ~{} -{}", c.added, c.changed, c.removed);
        say!(
            kk: "  {id:28} {version} нұсқасы: {c}", ru: "  {id:28} версия {version}: {c}",
            en: "  {id:28} version {version}: {c}");
    }
    Ok(())
}

fn explain(e: Error) -> anyhow::Error {
    match e {
        Error::Untrusted(_) => with_hint(
            e,
            &tr!(
            kk: "Иесін білсеңіз, кілт таңбасын онымен салыстырып, кілтін қосыңыз: `jmaps package trust <файл.pub>`",
            ru: "Если знаете владельца, сверьте с ним отпечаток и добавьте его ключ: `jmaps package trust <файл.pub>`",
            en: "If you know its owner, compare the fingerprint with them and add their key: `jmaps package trust <file.pub>`"),
        ),
        Error::Older { .. } => with_hint(e, &how_older()),
        e => e.into(),
    }
}

fn how_older() -> String {
    tr!(
        kk: "--allow-older бәрібір орнатады", ru: "--allow-older всё равно установит",
        en: "--allow-older installs it anyway")
}

pub fn exists(path: &Path) -> String {
    let path = path.display();
    tr!(kk: "{path} бар", ru: "{path} уже есть", en: "{path} exists already")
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
            ensure!(!public.exists(), exists(&public));
            // Before the secret half is made: a bad name must not leave one.
            mappackage::check_key_name(&name)?;
            let k = SigningKey::generate(&key)?.public();
            std::fs::write(&public, k.line(&name))?;
            let (key, public, print) = (key.display(), public.display(), k.fingerprint());
            say!(
                kk: "{key}: құпия, көшірмесін сақтаңыз", ru: "{key}: секрет, сохраните копию",
                en: "{key}: secret, keep a copy");
            say!(
                kk: "{public}: пакеттерді орнататындарға беріңіз",
                ru: "{public}: передайте тем, кто устанавливает пакеты",
                en: "{public}: give it to those who install packages");
            say!(kk: "кілт таңбасы {print}", ru: "отпечаток {print}", en: "fingerprint {print}");
        }
        Package::Trust {
            state,
            file,
            remove,
        } => {
            let mut trust = state.trust()?;
            if let Some(name) = remove {
                ensure!(
                    trust.remove(&name)?,
                    tr!(kk: "{name:?} кілті жоқ", ru: "нет ключа {name:?}", en: "there is no key {name:?}")
                );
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
                    .with_context(|| no_current(&region))?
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
            ensure!(!out.exists(), exists(&out));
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
            let (package, set) = (mb(i.bytes), mb(i.unpacked));
            say!(
                kk: "  пакет {package}, карта жинағы {set}", ru: "  пакет {package}, набор {set}",
                en: "  package {package}, dataset {set}");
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
                            say!(kk: "мұнда:", ru: "здесь:", en: "here:");
                            for l in &i.layers {
                                show_layer_state(&engine, l)?;
                            }
                        }
                        Err(e) => {
                            let e = clitext::explain(&e);
                            say!(kk: "мұнда: {e}", ru: "здесь: {e}", en: "here: {e}");
                        }
                    }
                }
                PackageKind::Layers => say!(
                    kk: "мұнда: орнатылған қабаттар жоқ", ru: "здесь: слоёв не установлено",
                    en: "here: no layers are installed"),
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
                tr!(kk: "бұрын орнатылған", ru: "уже была установлена", en: "was installed already")
            } else {
                tr!(kk: "орнатылды", ru: "установлена", en: "installed")
            };
            let (id, version) = (&i.dataset, &i.version);
            println!("{id} {version} {note}: {}", i.path.display());
            if activate {
                geobuild::manifest::set_current(&region_dir(data, &i.dataset)?, &i.version)?;
                say!(
                    kk: "{id} {version} қолданыста", ru: "{id} {version} действует",
                    en: "{id} {version} is current");
            } else {
                say!(
                    kk: "қосу үшін: jmaps use {id} {version}", ru: "включить: jmaps use {id} {version}",
                    en: "to switch: jmaps use {id} {version}");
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
            let sig = std::fs::read(beside(&file, "sig")).with_context(|| {
                tr!(
                kk: "қолтаңба оқылмады", ru: "подпись не прочитана", en: "reading the signature")
            })?;
            let name = mappackage::verify_text(&text, &sig, &trust)?;
            say!(kk: "қол қойған: {name}", ru: "подписал {name}", en: "signed by {name}");
        }
    }
    Ok(())
}
