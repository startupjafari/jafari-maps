//! Collecting and packing.

use crate::publish;
use crate::secrets::KeyFile;
use anyhow::{Context, Result, bail, ensure};
use clitext::tr;
use dataengine::{Definition, Engine, Mode, Patch, RunState, SourceState, net};
use mappackage::{
    About, Changes, Control, LayerRecord, LayersMeta, PackOptions, PackageInfo, PackageKind,
    SigningKey,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Versions of every source: the bases that updates can be made from.
const KEEP: u32 = 10;

/// Nothing changed since the package that an update is asked for.
#[derive(Debug)]
pub struct NothingNew;

impl std::fmt::Display for NothingNew {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&tr!(
            kk: "алдыңғы пакеттен бері ештеңе өзгерген жоқ", ru: "с прошлого пакета ничего не изменилось",
            en: "nothing is newer than the base"))
    }
}

impl std::error::Error for NothingNew {}

pub struct Hub {
    pub dir: PathBuf,
    pub engine: Arc<Engine>,
}

impl Hub {
    pub fn open(dir: &Path, mode: Mode, net: net::Policy) -> Result<Self> {
        std::fs::create_dir_all(dir.join("packages"))
            .with_context(|| dir.join("packages").display().to_string())?;
        let engine = Engine::open(dataengine::Options {
            dir: dir.join("engine"),
            mode,
            net,
            secrets: Arc::new(KeyFile(dir.join("hub.key"))),
            geocoder: None,
            keep: KEEP,
        })
        .map_err(|e| match e {
            dataengine::Error::Busy => {
                let dir = dir.display();
                anyhow::anyhow!(tr!(
                    kk: "{dir} қалтасымен басқа jmaps-hub жұмыс істеп тұр",
                    ru: "с каталогом {dir} работает другой jmaps-hub",
                    en: "another jmaps-hub works with {dir}"))
            }
            e => e.into(),
        })?;
        Ok(Self {
            dir: dir.into(),
            engine: Arc::new(engine),
        })
    }

    pub fn packages(&self) -> PathBuf {
        self.dir.join("packages")
    }

    /// Sources by their ids or themes; every one of the arguments has to
    /// mean something.
    pub fn choose(&self, ids: &[String], themes: &[String]) -> Result<Vec<SourceState>> {
        let all = self.engine.sources()?;
        for id in ids {
            ensure!(
                all.iter().any(|s| s.definition.id == *id),
                tr!(
                    kk: "{id:?} дереккөзі жоқ: `jmaps-hub sources list` қараңыз",
                    ru: "нет источника {id:?}: список — `jmaps-hub sources list`",
                    en: "there is no source {id:?}: see `jmaps-hub sources list`")
            );
        }
        for t in themes {
            ensure!(
                all.iter().any(|s| s.definition.theme == *t),
                tr!(kk: "{t:?} тақырыбы бар дереккөз жоқ", ru: "нет источников с темой {t:?}",
                    en: "no source has the theme {t:?}")
            );
        }
        let chosen = |s: &SourceState| {
            ids.contains(&s.definition.id) || themes.contains(&s.definition.theme)
        };
        Ok(all.into_iter().filter(chosen).collect())
    }

    /// Brings the sources up to date now. Named sources are switched on;
    /// without names the enabled ones run, and with `due` only those whose
    /// time has come. Returns how many failed and how many ran.
    pub fn sync(&self, ids: &[String], themes: &[String], due: bool) -> Result<(usize, usize)> {
        let named = !ids.is_empty() || !themes.is_empty();
        let list = if named {
            self.choose(ids, themes)?
        } else {
            let all = self.engine.sources()?;
            all.into_iter().filter(|s| s.enabled).collect()
        };
        let (mut failed, mut ran) = (0, 0);
        for s in list {
            let id = &s.definition.id;
            if s.definition.request.is_none() {
                continue; // comes from files
            }
            if due && !is_due(&s) {
                continue;
            }
            if !s.enabled {
                let on = Patch {
                    enabled: Some(true),
                    ..Patch::default()
                };
                if let Err(e) = self.engine.update(id, on) {
                    let why = s.blocked.as_deref().unwrap_or("");
                    tracing::error!(source = id, why, error = %e, "cannot be enabled");
                    (failed, ran) = (failed + 1, ran + 1);
                    continue;
                }
            }
            let cause = if due { "schedule" } else { "manual" };
            match self.engine.sync(id, cause) {
                Ok(r) if matches!(r.state, RunState::Done | RunState::Unchanged) => {
                    ran += 1;
                    let dropped: u64 = r.dropped.values().sum();
                    tracing::info!(
                        source = id, state = ?r.state, version = r.version, read = r.read,
                        added = r.added, changed = r.changed, removed = r.removed, dropped,
                        bytes = r.bytes, "synchronised"
                    );
                }
                Ok(r) => {
                    (failed, ran) = (failed + 1, ran + 1);
                    let error = r.error.as_deref().unwrap_or("");
                    tracing::error!(source = id, state = ?r.state, error, "not synchronised");
                }
                Err(dataengine::Error::Blocked("too_soon")) => {
                    tracing::info!(source = id, "asked a short time ago: left as it is");
                }
                Err(e) => {
                    (failed, ran) = (failed + 1, ran + 1);
                    tracing::error!(source = id, error = %e, "not synchronised");
                }
            }
        }
        Ok((failed, ran))
    }

    /// The newest package of layers of a series among those made here.
    pub fn last(&self, kind: PackageKind, id: &str) -> Result<Option<PackageInfo>> {
        let mut all = publish::packages(&self.packages())?;
        all.retain(|(_, i, _)| i.kind == kind && i.dataset == id);
        Ok(all
            .into_iter()
            .map(|(_, i, _)| i)
            .max_by(|a, b| (&a.packed, &a.version).cmp(&(&b.packed, &b.version))))
    }

    /// A package by its file or, among those made here, by its version.
    fn base(&self, id: &str, base: &str) -> Result<PackageInfo> {
        let path = Path::new(base);
        let i = if path.is_file() {
            mappackage::inspect(path, &mappackage::TrustStore::default())?
        } else {
            let all = publish::packages(&self.packages())?;
            let Some((_, i, _)) = all.into_iter().find(|(_, i, _)| {
                i.kind == PackageKind::Layers && i.dataset == id && i.version == base
            }) else {
                bail!(tr!(
                    kk: "мұнда {id} {base} пакеті де, {base:?} файлы да жоқ",
                    ru: "здесь нет ни пакета {id} {base}, ни файла {base:?}",
                    en: "there is no package {id} {base} here and no file {base:?}"));
            };
            i
        };
        let own = &i.dataset;
        ensure!(
            i.kind == PackageKind::Layers && own == id,
            tr!(kk: "негізгі пакет {id} емес, {own} сериясынан", ru: "основа — пакет серии {own}, а не {id}",
                en: "the base is a package of {own}, not of {id}")
        );
        Ok(i)
    }

    /// Packs layers whole, or their differences from an earlier package.
    pub fn pack(
        &self,
        o: &Pack,
        key: &SigningKey,
        c: &dyn Control,
    ) -> Result<(PathBuf, PackageInfo)> {
        let list = if o.layers.is_empty() && o.themes.is_empty() {
            let all = self.engine.sources()?;
            all.into_iter().filter(can_pack).collect()
        } else {
            let list = self.choose(&o.layers, &o.themes)?;
            for s in &list {
                let d = &s.definition;
                let (id, license, url) = (&d.id, &d.license.id, &d.license.url);
                ensure!(
                    d.license.redistribute,
                    tr!(
                        kk: "{id} қапталмайды: лицензиясы ({license}, {url}) деректерді таратуға рұқсат бермейді. Әр сервер оны өзі жүктеуі керек",
                        ru: "{id} упаковывать нельзя: лицензия ({license}, {url}) не разрешает передавать данные дальше. Каждый сервер должен загружать их сам",
                        en: "{id} may not be packed: its license ({license}, {url}) does not let us pass the data on. Each server has to load it itself")
                );
                ensure!(
                    s.current.is_some(),
                    tr!(
                        kk: "{id} дерегі әлі жоқ: `jmaps-hub sync --source {id}`",
                        ru: "у {id} ещё нет данных: `jmaps-hub sync --source {id}`",
                        en: "{id} has no data yet: `jmaps-hub sync --source {id}`")
                );
            }
            list
        };
        ensure!(
            !list.is_empty(),
            tr!(kk: "қаптайтын дерек жоқ: `jmaps-hub sync`", ru: "упаковывать нечего: `jmaps-hub sync`",
                en: "there is no data to pack: `jmaps-hub sync`")
        );
        let version = match &o.version {
            Some(v) => v.clone(),
            None => version_now(),
        };
        let base = o.base.as_ref().map(|b| self.base(&o.id, b)).transpose()?;
        if let Some(b) = &base {
            ensure!(
                b.version != version,
                tr!(kk: "негізгі пакеттің нұсқасы дәл осындай", ru: "у основы та же версия",
                    en: "the base has the same version")
            );
            let area = b.bbox;
            ensure!(
                area == o.bbox,
                tr!(kk: "негізгі пакет басқа аумақты қамтиды: {area:?}", ru: "основа охватывает другую территорию: {area:?}",
                    en: "the base covers another area: {area:?}")
            );
        }

        let tmp = tempfile::tempdir_in(&self.dir)?;
        let mut files = Vec::new();
        let mut records = Vec::new();
        for s in &list {
            let id = &s.definition.id;
            let file = tmp.path().join(format!("{id}.jsonl"));
            let had = (base.iter())
                .flat_map(|b| &b.layers)
                .find(|l| l.source == *id);
            let mut done = None;
            if let Some(had) = had {
                match self
                    .engine
                    .export_layer(id, Some(had.version), o.bbox, &file)
                {
                    Ok(r) => done = Some(r),
                    Err(e @ (dataengine::Error::WrongBase | dataengine::Error::NotFound)) => {
                        tracing::warn!(source = id, base = had.version, error = %e,
                            "the version of the base is gone: the layer is packed whole");
                        let _ = std::fs::remove_file(&file);
                    }
                    Err(e) => return Err(e).with_context(|| id.clone()),
                }
            }
            let (head, changes) = match done {
                Some(r) => r,
                None => (self.engine)
                    .export_layer(id, None, o.bbox, &file)
                    .with_context(|| id.clone())?,
            };
            let d = head.definition;
            records.push(LayerRecord {
                source: id.clone(),
                version: head.version,
                base: head.base,
                observed: head.observed,
                fetched: head.fetched,
                objects: match (head.base, had) {
                    // The changes are those of blocks.
                    _ if d.cells.is_some() => self.cells(id, o.bbox)?,
                    (Some(_), Some(h)) => {
                        (h.objects + changes.added).saturating_sub(changes.removed)
                    }
                    _ => changes.added,
                },
                changes: Some(Changes {
                    added: changes.added,
                    changed: changes.changed,
                    removed: changes.removed,
                }),
                license: d.license.id,
                attribution: d.license.attribution,
                url: d.license.url,
                names: d.names,
            });
            files.push((id.clone(), file));
        }
        if let Some(b) = &base {
            let news = |l: &LayerRecord| {
                b.layers
                    .iter()
                    .find(|h| h.source == l.source)
                    .is_none_or(|h| (h.version, h.fetched) != (l.version, l.fetched))
            };
            ensure!(records.iter().any(news), NothingNew);
        }
        let from = base.as_ref().map(|b| b.version.as_str());
        let out = place(&self.dir, &o.out, &o.id, &version, from)?;
        let meta = LayersMeta {
            id: o.id.clone(),
            version,
            base: base.as_ref().map(|b| b.version.clone()),
            names: Default::default(),
            region: o.region.clone(),
            bbox: o.bbox,
        };
        let i = mappackage::create_layers(&files, &records, &meta, &out, key, c)?;
        Ok((out, i))
    }

    /// How many packed cells a layer has, or its blocks around a box.
    fn cells(&self, id: &str, bbox: Option<[f64; 4]>) -> Result<u64> {
        let Some(all) = self.engine.cells(id)? else {
            return Ok(0);
        };
        let blocks = all.overview.level(dataengine::cells::BLOCK).iter();
        let taken = blocks.filter(|s| bbox.is_none_or(|b| s.cell.touches(b)));
        Ok(taken.map(|s| u64::from(s.cells)).sum())
    }

    pub fn pack_map(
        &self,
        data: &Path,
        o: &PackMap,
        key: &SigningKey,
        c: &dyn Control,
    ) -> Result<(PathBuf, PackageInfo)> {
        pack_map(&self.dir, data, o, key, c)
    }
}

/// `<dir>/packages/<id>-<version>[-from-<base>].jmp`.
fn place(
    dir: &Path,
    out: &Option<PathBuf>,
    id: &str,
    version: &str,
    base: Option<&str>,
) -> Result<PathBuf> {
    if let Some(out) = out {
        return Ok(out.clone());
    }
    let from = base.map_or(String::new(), |b| format!("-from-{b}"));
    let dir = dir.join("packages");
    std::fs::create_dir_all(&dir).with_context(|| dir.display().to_string())?;
    Ok(dir.join(format!("{}-{}{from}.jmp", word(id)?, word(version)?)))
}

/// Packs a version of a map from `data`, whole or as an update. The database
/// of the hub is not needed, so it may be in use.
pub fn pack_map(
    dir: &Path,
    data: &Path,
    o: &PackMap,
    key: &SigningKey,
    c: &dyn Control,
) -> Result<(PathBuf, PackageInfo)> {
    let region = dataset(data, &o.dataset)?;
    let version = match &o.version {
        Some(v) => word(v)?.to_owned(),
        None => current(&region).with_context(|| no_current(&o.dataset))?,
    };
    let set = region.join(&version);
    let base = match &o.base {
        Some(b) => Some(region.join(word(b)?)),
        None => None,
    };
    let out = place(dir, &o.out, &o.dataset, &version, o.base.as_deref())?;
    let path = out.display();
    ensure!(
        !out.exists(),
        tr!(kk: "{path} бар", ru: "{path} уже есть", en: "{path} exists already")
    );
    let changes = match &base {
        Some(b) => count(b, &set)?,
        None => None,
    };
    let options = PackOptions {
        files: o.files.clone(),
        base,
        plain: false,
    };
    let about = About {
        region: o.region.clone(),
        obtained: None,
        changes,
    };
    let i = mappackage::create_with(&set, &out, key, &options, &about, c)?;
    Ok((out, i))
}

fn is_due(s: &SourceState) -> bool {
    let last = s.current.as_ref().map(|v| v.fetched);
    let now = unix_now();
    last.is_none_or(|t| now - t >= s.every as i64)
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// The built-in descriptions, as the engine reads them.
pub fn builtin() -> Result<Vec<Definition>> {
    let tmp = tempfile::tempdir()?;
    let hub = Hub::open(tmp.path(), Mode::AirGapped, net::Policy::default())?;
    let all = hub.engine.sources()?;
    Ok(all.into_iter().map(|s| s.definition).collect())
}

/// A description from a file, checked.
pub fn read_definition(path: &Path) -> Result<Definition> {
    let text = std::fs::read_to_string(path)?;
    let d: Definition = toml::from_str(&text)?;
    d.check(false).map_err(anyhow::Error::msg)?;
    Ok(d)
}

/// Whether a source has data that may be passed on.
fn can_pack(s: &SourceState) -> bool {
    s.definition.license.redistribute && s.current.is_some()
}

/// `261223-174500`: in the order of time, and a valid name.
pub fn version_now() -> String {
    let t = geobuild::manifest::now();
    let d: String = t.chars().filter(char::is_ascii_digit).collect();
    format!("{}-{}", &d[2..8], &d[8..])
}

#[derive(Clone, Debug)]
pub struct Pack {
    /// Empty, with `themes`: every source whose license allows it.
    pub layers: Vec<String>,
    pub themes: Vec<String>,
    /// Name of the series.
    pub id: String,
    pub version: Option<String>,
    /// File or version of an earlier package of the series.
    pub base: Option<String>,
    pub region: Option<String>,
    pub bbox: Option<[f64; 4]>,
    pub out: Option<PathBuf>,
}

#[derive(Clone, Debug, Default)]
pub struct PackMap {
    pub dataset: String,
    pub version: Option<String>,
    pub base: Option<String>,
    pub files: Option<Vec<String>>,
    pub region: Option<String>,
    pub out: Option<PathBuf>,
}

/// Names become directories: nothing but plain words is accepted.
fn word(name: &str) -> Result<&str> {
    let ok = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    ensure!(
        !name.is_empty() && !name.starts_with('.') && name.chars().all(ok),
        tr!(kk: "{name:?} атауы жарамайды", ru: "недопустимое имя {name:?}", en: "bad name {name:?}")
    );
    Ok(name)
}

pub fn dataset(data: &Path, id: &str) -> Result<PathBuf> {
    Ok(data.join("datasets").join(word(id)?))
}

pub fn no_current(map: &str) -> String {
    tr!(kk: "{map} үшін қолданыстағы нұсқа жоқ", ru: "у {map} нет действующей версии",
        en: "{map} has no current version")
}

/// The version of a map in use.
pub fn current(region: &Path) -> Option<String> {
    let v = std::fs::read_to_string(region.join("current")).ok()?;
    word(v.trim()).ok().map(str::to_owned)
}

/// Objects changed between two versions of a map, if both have them.
pub fn count(old: &Path, new: &Path) -> Result<Option<Changes>> {
    let (a, b) = (old.join("features.jgf"), new.join("features.jgf"));
    if !a.is_file() || !b.is_file() {
        return Ok(None);
    }
    let t = geofusion::diff::diff(&a, &b, 0)?.total;
    Ok(Some(Changes {
        added: t.added,
        changed: t.changed,
        removed: t.removed,
    }))
}
