//! Jafari Data Engine: external data sources, from the request to a versioned
//! local copy. The contract is `docs/P1_OPEN_DATA.md`.
//!
//! Everything blocks; an async caller uses its blocking pool. One [`Engine`]
//! per directory, shared between threads.

mod camera;
pub mod cells;
pub mod definition;
mod engine;
pub mod formats;
pub mod grid;
mod layers;
pub mod live;
pub mod model;
pub mod mosaic;
mod near;
pub mod net;
mod pictures;
mod quality;
pub mod statistics;
mod status;
mod store;
mod sync;
#[cfg(test)]
mod testing;
#[cfg(test)]
mod tests;
pub mod time;

pub use definition::Definition;
pub use engine::builtin_source;
pub use model::*;
pub use pictures::{Contents, Pictures, inspect as inspect_pictures};
pub use store::{reseal, snapshot};
pub use sync::Wish;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Online,
    OnPremise,
    AirGapped,
}

/// Keys of sources, encrypted by whoever implements this.
pub trait Secrets: Send + Sync {
    fn seal(&self, plain: &[u8]) -> anyhow::Result<Vec<u8>>;
    fn open(&self, sealed: &[u8]) -> anyhow::Result<zeroize::Zeroizing<Vec<u8>>>;
}

/// Finds coordinates of an address; `None` unless the match is certain.
pub trait Geocoder: Send + Sync {
    fn locate(&self, address: &str) -> Option<[f64; 2]>;
}

pub struct Options {
    /// `<state>/engine`, created if missing.
    pub dir: PathBuf,
    pub mode: Mode,
    pub net: net::Policy,
    pub secrets: Arc<dyn Secrets>,
    pub geocoder: Option<Arc<dyn Geocoder>>,
    /// Versions kept of every source.
    pub keep: u32,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("no such source or object")]
    NotFound,
    #[error("the source cannot run: {0}")]
    Blocked(&'static str),
    #[error("{0}")]
    Invalid(String),
    #[error("the license does not allow it")]
    LicenseForbids,
    #[error("made from another version")]
    WrongBase,
    #[error("older than what is installed")]
    Older,
    #[error("busy")]
    Busy,
    #[error("cancelled")]
    Cancelled,
    #[error(transparent)]
    Net(#[from] net::NetError),
    #[error(transparent)]
    Other(#[from] anyhow::Error),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Changes the administrator makes; `None` leaves a setting alone.
#[derive(Clone, Debug, Default)]
pub struct Patch {
    pub enabled: Option<bool>,
    pub every: Option<u64>,
    /// Not for built-in sources.
    pub definition: Option<Definition>,
    /// Another area than the one of the description; `Some(None)` returns to it.
    pub area: Option<Option<[f64; 4]>>,
    /// Only for a model: how much of it is downloaded.
    pub wish: Option<Wish>,
}

/// An object that was found but not read.
#[derive(Clone, Debug)]
pub struct Place {
    row: i64,
    pub id: Box<str>,
    /// West, south, east, north; of a point both corners are the same.
    pub bounds: [f64; 4],
    pub category: Option<Box<str>>,
}

#[derive(Clone, Debug, Default)]
pub struct Query {
    /// West, south, east, north.
    pub bbox: Option<[f64; 4]>,
    /// Empty: all.
    pub categories: Vec<String>,
    /// Words that have to be in one of the names.
    pub text: Option<String>,
    pub limit: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Changes {
    pub added: u64,
    pub changed: u64,
    pub removed: u64,
}

/// First line of a layer file, see the contract, part 6.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct LayerHead {
    pub schema: u32,
    pub definition: Definition,
    pub version: u64,
    pub base: Option<u64>,
    pub observed: Option<i64>,
    pub fetched: i64,
}

/// One directory has one engine at a time; the second gets [`Error::Busy`].
pub struct Engine {
    core: Arc<engine::Core>,
    threads: Mutex<Vec<JoinHandle<()>>>,
}

impl Engine {
    pub fn open(options: Options) -> Result<Self> {
        let mut policy = options.net.clone();
        policy.air_gapped |= options.mode == Mode::AirGapped;
        let fetch = Arc::new(net::Client::new(policy));
        Self::with(options, fetch, Box::new(engine::system_clock))
    }

    fn with(
        options: Options,
        fetch: Arc<dyn sync::Fetch>,
        clock: Box<dyn Fn() -> i64 + Send + Sync>,
    ) -> Result<Self> {
        Ok(Self {
            core: Arc::new(engine::Core::open(options, fetch, clock)?),
            threads: Mutex::default(),
        })
    }

    /// Starts the threads of the scheduler. Without it only explicit runs happen.
    pub fn start(self: &Arc<Self>) {
        let mut threads = store::lock(&self.threads);
        if !threads.is_empty() {
            return;
        }
        self.core.resume();
        for i in 0..sync::WORKERS {
            let core = self.core.clone();
            let t = std::thread::Builder::new()
                .name(format!("sources-{i}"))
                .spawn(move || core.work());
            match t {
                Ok(t) => threads.push(t),
                Err(e) => tracing::error!("cannot start a thread for sources: {e}"),
            }
        }
    }

    /// Cancels what runs and waits for it. Afterwards nothing runs until
    /// [`Engine::start`]; reading works.
    pub fn stop(&self) {
        self.core.halt();
        for t in store::lock(&self.threads).drain(..) {
            if t.join().is_err() {
                tracing::error!("a thread for sources has panicked");
            }
        }
    }

    pub fn sources(&self) -> Result<Vec<SourceState>> {
        let ids = self.core.ids()?;
        let states = ids.iter().map(|id| self.core.state(id));
        // Removed between the two questions: not an error.
        states
            .filter(|s| !matches!(s, Err(Error::NotFound)))
            .collect()
    }

    pub fn source(&self, id: &str) -> Result<SourceState> {
        self.core.state(id)
    }

    /// A source of the administrator; disabled until [`Engine::update`].
    pub fn add(&self, d: Definition) -> Result<()> {
        self.core.add(d)
    }

    /// Another server in the addresses takes the key away.
    pub fn update(&self, id: &str, p: Patch) -> Result<()> {
        self.core.update(id, p)
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        self.core.remove(id)
    }

    pub fn set_key(&self, id: &str, key: Option<&str>) -> Result<()> {
        self.core.set_key(id, key)
    }

    /// Downloads and reads, stores nothing.
    pub fn test(&self, d: &Definition) -> Result<TestReport> {
        self.core.test(d)
    }

    /// Puts a run into the queue. [`Error::Busy`]: there is one already.
    /// `Blocked("too_soon")`: `at_least` has not passed.
    pub fn request_sync(&self, id: &str) -> Result<()> {
        self.core.request_sync(id, None)
    }

    /// The same for the pictures of a day, `2026-08-01`: only of a source with
    /// `{day}` in its address. A day before the current one becomes a version
    /// that is there but not current.
    pub fn request_day(&self, id: &str, day: &str) -> Result<()> {
        self.core.request_sync(id, Some(day))
    }

    /// Runs now, in this thread, also a disabled source. A run that did not
    /// succeed is not an `Err`: look at its state.
    pub fn sync(&self, id: &str, cause: &str) -> Result<Run> {
        self.core.sync(id, cause, None)
    }

    /// [`Engine::request_day`] in this thread.
    pub fn sync_day(&self, id: &str, cause: &str, day: &str) -> Result<Run> {
        self.core.sync(id, cause, Some(day))
    }

    pub fn cancel(&self, id: &str) -> Result<()> {
        self.core.entry(id)?;
        self.core.cancel(id)
    }

    pub fn runs(&self, id: &str, limit: usize) -> Result<Vec<Run>> {
        self.core.runs(id, limit)
    }

    /// The newest first. A rejected one is here too, never current.
    pub fn versions(&self, id: &str) -> Result<Vec<Version>> {
        self.core.versions(id)
    }

    /// Switches to any version there is, also to a rejected one. The next run
    /// compares the source with it, so stop the source to stay there.
    pub fn rollback(&self, id: &str, version: u64) -> Result<()> {
        self.core.rollback(id, version)
    }

    /// Objects of the current version, and how many match without the limit.
    pub fn query(&self, id: &str, q: &Query) -> Result<(Vec<Object>, u64)> {
        self.core.query(id, q)
    }

    /// All objects of the current version one by one, with only the numbers of
    /// `props`; `limit` is not for this.
    pub fn sightings(
        &self,
        id: &str,
        q: &Query,
        props: &[&str],
        mut f: impl FnMut(Sighting),
    ) -> Result<()> {
        self.core.sightings(id, q, props, &mut f)
    }

    /// Where the objects of [`Engine::query`] are, all of them, without
    /// reading them.
    pub fn places(&self, id: &str, q: &Query) -> Result<Vec<Place>> {
        self.core.places(id, q)
    }

    /// The objects of some [`Place`]s; one that was forgotten meanwhile is
    /// `None`.
    pub fn objects_at(&self, id: &str, places: &[&Place]) -> Result<Vec<Option<Object>>> {
        self.core.objects_at(id, places)
    }

    pub fn object(&self, id: &str, object: &str) -> Result<Object> {
        self.core.object(id, object)
    }

    /// Picture of a raster source and its media type.
    pub fn image(
        &self,
        id: &str,
        version: u64,
        z: u8,
        x: u32,
        y: u32,
    ) -> Result<Option<(Vec<u8>, &'static str)>> {
        let p = self.core.picture(id, version, (z, x, y))?;
        Ok(p.map(|p| (p.bytes, p.media)))
    }

    /// The same with the day of the picture. A source of places has pictures
    /// of other days beside: the last one up to the day of the version.
    pub fn picture(&self, id: &str, version: u64, tile: (u8, u32, u32)) -> Result<Option<Picture>> {
        self.core.picture(id, version, tile)
    }

    /// A deeper tile of a place without them on the disk: asked for at once
    /// and kept. It waits for the network, so not for a thread many need.
    pub fn near(&self, id: &str, version: u64, tile: (u8, u32, u32)) -> Result<Option<Picture>> {
        self.core.near(id, version, tile)
    }

    /// Days of the pictures of a source, the newest first; with a longitude
    /// and latitude, those with a picture of the place.
    pub fn days(&self, id: &str, lon_lat: Option<[f64; 2]>) -> Result<Vec<Day>> {
        self.core.days(id, lon_lat)
    }

    /// Numbers of a field of a model at a time, `size` samples on the long
    /// side of the box: [`grid::FIELD_MEDIA`]. `None`: nothing is there.
    pub fn field(
        &self,
        id: &str,
        version: u64,
        field: &str,
        at: i64,
        bbox: [f64; 4],
        size: u16,
    ) -> Result<Option<Vec<u8>>> {
        self.core.field(id, version, (field, at), bbox, size)
    }

    /// Picture of a layer of a model at one of [`SourceState::times`].
    /// `None`: nothing of the source is there.
    pub fn field_image(
        &self,
        id: &str,
        version: u64,
        layer: &str,
        at: i64,
        tile: (u8, u32, u32),
    ) -> Result<Option<(Vec<u8>, &'static str)>> {
        self.core.field_image(id, version, (layer, at), tile)
    }

    /// All times of the installed run of a model at a place.
    pub fn forecast(&self, id: &str, lon_lat: [f64; 2]) -> Result<Forecast> {
        self.core.forecast(id, lon_lat)
    }

    /// The same for many places at once, `None` for one outside the model.
    /// `need`: which fields, and of which time.
    pub fn forecasts(
        &self,
        id: &str,
        places: &[[f64; 2]],
        need: impl Fn(&str, i64) -> bool,
    ) -> Result<Vec<Option<Forecast>>> {
        self.core.forecasts(id, places, need)
    }

    /// Colours of the north and the south pole in a picture for just ahead: the
    /// Mercator world has no tiles there. In the order of its layers.
    pub fn poles(&self, id: &str) -> Result<Vec<Option<[String; 2]>>> {
        let d = self.source(id)?.definition;
        let Some(g) = d.grid.as_ref().filter(|g| g.now.is_some()) else {
            return Ok(Vec::new());
        };
        let mut rows = Vec::new();
        for lat in [90.0, -90.0] {
            for lon in (-180..180).step_by(30) {
                rows.push(self.forecast(id, [f64::from(lon), lat])?);
            }
        }
        let of = |l: &definition::GridLayer| {
            let n = g.fields.iter().position(|f| f.id == l.field)?;
            let value = |f: &Forecast| Some(f.times.first()?.values.get(n)?.as_ref()?.value);
            let color = |rows: &[Forecast]| {
                grid::color(l, &rows.iter().filter_map(value).collect::<Vec<_>>())
            };
            let (north, south) = rows.split_at(rows.len() / 2);
            Some([color(north)?, color(south)?])
        };
        Ok(g.layers.iter().map(of).collect())
    }

    /// A frame of a camera: only sources with the theme `cameras`.
    pub fn snapshot(&self, id: &str, object: &str) -> Result<(Vec<u8>, &'static str)> {
        self.core.snapshot(id, object)
    }

    /// Satellites at work with their orbits: only a source with `live`.
    pub fn satellites(&self, id: &str) -> Result<Arc<live::Satellites>> {
        self.core.satellites(id)
    }

    /// What is known of one of them.
    pub fn satellite(&self, id: &str, number: u32) -> Result<live::SatelliteCard> {
        self.core.satellite(id, number)
    }

    /// When satellites pass over a longitude and latitude: the one of this
    /// number, or the stations and satellites of an owner.
    pub fn passes(
        &self,
        id: &str,
        place: [f64; 2],
        satellite: Option<u32>,
        owner: Option<&str>,
    ) -> Result<Arc<live::Passes>> {
        self.core.passes(id, place, satellite, owner)
    }

    /// Aircraft within so many metres of a longitude and latitude; without them,
    /// the most common models of the whole world.
    pub fn aircraft(&self, id: &str, around: Option<([f64; 2], f64)>) -> Result<live::Sight> {
        self.core.aircraft(id, around)
    }

    /// Ships within so many metres of a longitude and latitude, or of the
    /// whole world, as these sources have heard them. [`Error::Blocked`]: none
    /// of them may be asked.
    pub fn ships(&self, ids: &[&str], around: Option<([f64; 2], f64)>) -> Result<live::Sea> {
        self.core.ships(ids, around)
    }

    /// The magnetic field of the Earth now and for three days: only a source
    /// with `live`.
    pub fn storms(&self, id: &str) -> Result<live::Storms> {
        self.core.storms(id)
    }

    /// A file of the administrator as a new version of a source without `request`.
    pub fn import_file(&self, id: &str, format: definition::Format, file: &Path) -> Result<Run> {
        self.core.import_file(id, format, file)
    }

    /// The current version of a source of cells to count with; `None`: there is
    /// none yet. The first time for a version reads all of it.
    pub fn cells(&self, id: &str) -> Result<Option<cells::Counted>> {
        self.core.cells(id)
    }

    /// A GeoPackage as a new version of a source of cells, `.gz` or not. It
    /// may have gigabytes: it is read from the disk, unpacked beside the
    /// engine. `false` of `go` stops it, and nothing is installed then.
    pub fn import_cells(
        &self,
        id: &str,
        file: &Path,
        go: &mut (dyn FnMut() -> bool + Send),
    ) -> Result<Run> {
        self.core.import_cells(id, file, go)
    }

    /// A database of tiles as versions of a source of pictures, one for each
    /// day. `go` hears how many tiles are done of how many; `false` stops it,
    /// and nothing is installed then.
    pub fn import_pictures(
        &self,
        id: &str,
        file: &Path,
        go: &mut dyn FnMut(u64, u64) -> bool,
    ) -> Result<Run> {
        self.core.import_pictures(id, file, go)
    }

    /// Writes a layer file: whole, or the differences from `base`.
    pub fn export_layer(
        &self,
        id: &str,
        base: Option<u64>,
        bbox: Option<[f64; 4]>,
        out: &Path,
    ) -> Result<(LayerHead, Changes)> {
        self.core.export_layer(id, base, bbox, out)
    }

    /// What installing these files would change. The age is not looked at:
    /// compare `fetched` with the current version.
    pub fn preview_layers(&self, files: &[PathBuf]) -> Result<Vec<(LayerHead, Changes)>> {
        self.core.preview_layers(files)
    }

    /// Installs all files or none. The runs are in the order of the files.
    pub fn import_layers(&self, files: &[PathBuf], allow_older: bool) -> Result<Vec<Run>> {
        self.core.import_layers(files, allow_older)
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop();
    }
}
