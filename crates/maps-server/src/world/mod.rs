//! `world`: one map of the overview and all countries that are installed. It
//! has no files of its own. The contract is `docs/WORLD.md`.

mod border;
pub mod route;
pub mod search;
pub mod tiles;
pub mod zone;

use crate::data::{Attribution, Capability, Dataset, DatasetInfo};
use crate::terrain::TerrainInfo;
use geobuild::compose::{Labels, Partition};
use geobuild::territory::{BASE, WORLD};
use geocore::Coord;
use std::path::PathBuf;
use std::sync::Arc;

/// Changes when tiles are put together in another way.
const EDITION: u32 = 4;

pub struct World {
    pub base: Arc<Dataset>,
    /// Datasets with a territory; the partition names them by position.
    pub members: Vec<Arc<Dataset>>,
    pub partition: Partition,
    /// Where every member has labels of countries.
    labels: Vec<Labels>,
    /// Also the `{version}` in the addresses of its tiles.
    pub version: String,
    /// Of what every tile may depend on: the overview.
    ground: blake3::Hash,
    /// Where roads leave every member, found when a route needs them.
    borders: Vec<border::Border>,
    /// The directory where that is kept.
    kept: PathBuf,
    known: tiles::Known,
}

/// From this zoom of the heights on a sample is about 100 m wide.
const FINE: u8 = 10;

impl World {
    pub fn new(base: Arc<Dataset>, members: Vec<Arc<Dataset>>, border_dir: PathBuf) -> Self {
        let sets: Vec<_> = members
            .iter()
            .filter_map(|d| Some((d.manifest.id.as_str(), &**d.territory.as_ref()?)))
            .collect();
        debug_assert_eq!(sets.len(), members.len());
        let partition = Partition::new(&sets);
        // Damage is told to the one who asks for the tile.
        let labels = |d| Labels::read(|t| tiles::part(d, t)).unwrap_or_default();
        let mut h = blake3::Hasher::new();
        h.update(&EDITION.to_le_bytes());
        h.update(base.signature().as_bytes());
        let ground = h.finalize();
        for d in &members {
            h.update(d.manifest.id.as_bytes()).update(&[0]);
            h.update(d.signature().as_bytes());
        }
        Self {
            version: format!("w{}", &h.finalize().to_hex()[..16]),
            known: Default::default(),
            labels: members.iter().map(labels).collect(),
            borders: members.iter().map(|_| Default::default()).collect(),
            kept: border_dir,
            base,
            members,
            partition,
            ground,
        }
    }

    /// Changes when the land one of the members answers for may be another:
    /// with the borders of whoever is near.
    pub fn land_key(&self, member: usize) -> String {
        let of = |d: &Dataset| d.manifest.bbox;
        let [w, s, e, n] = of(&self.members[member]);
        let mut h = blake3::Hasher::new();
        for d in &self.members {
            let [w2, s2, e2, n2] = of(d);
            if w <= e2 && w2 <= e && s <= n2 && s2 <= n {
                h.update(d.manifest.id.as_bytes()).update(&[0]);
                h.update(d.land_sum().as_bytes()).update(&[0]);
            }
        }
        h.finalize().to_hex()[..32].to_owned()
    }

    /// Is it how versions of the world are written? Countries are installed
    /// one after another, and a page may have been opened several versions
    /// ago: it gets the tiles of today rather than none.
    pub fn is_version(s: &str) -> bool {
        s.strip_prefix('w').is_some_and(|h| {
            h.len() == 16 && h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
    }

    /// Are these the same datasets?
    pub fn is_of(&self, base: &Arc<Dataset>, members: &[Arc<Dataset>]) -> bool {
        Arc::ptr_eq(&self.base, base)
            && self.members.len() == members.len()
            && self
                .members
                .iter()
                .zip(members)
                .all(|(a, b)| Arc::ptr_eq(a, b))
    }

    /// Datasets with data at a place, the one that answers for it first.
    pub fn at(&self, c: Coord) -> Vec<Arc<Dataset>> {
        let sets = self.partition.sets_at(c);
        sets.into_iter().map(|n| self.members[n].clone()).collect()
    }

    pub fn owner(&self, c: Coord) -> Option<&Arc<Dataset>> {
        self.partition.owner(c).map(|n| &self.members[n])
    }

    /// The overview, if its heights are good enough to be told as numbers.
    /// Those of ETOPO are for drawing only: a sample is the mean of a square
    /// of two kilometres.
    pub fn fine_base(&self) -> Option<&Arc<Dataset>> {
        let fine = |b: &&Arc<Dataset>| {
            let t = b.terrain.as_ref();
            t.is_some_and(|t| t.info.max_zoom >= FINE)
        };
        Some(&self.base).filter(fine)
    }

    /// Heights at any of these places, the best source first.
    pub fn grounds(&self, points: &[[f64; 2]]) -> Vec<Arc<Dataset>> {
        let mut out: Vec<usize> = Vec::new();
        for p in points {
            for n in self.partition.sets_at(Coord::from_degrees(p[0], p[1])) {
                if !out.contains(&n) {
                    out.push(n);
                }
            }
        }
        let all = out.into_iter().map(|n| &self.members[n]);
        let all = all.filter(|d| d.terrain.is_some());
        all.chain(self.fine_base()).cloned().collect()
    }

    fn all(&self) -> impl Iterator<Item = &Arc<Dataset>> {
        std::iter::once(&self.base).chain(&self.members)
    }

    pub fn terrain(&self) -> Option<TerrainInfo> {
        let mut all = self.all().filter_map(|d| d.terrain.as_ref());
        let mut out = all.next()?.info;
        for t in all {
            out.max_zoom = out.max_zoom.max(t.info.max_zoom);
            for i in 0..2 {
                out.bbox[i] = out.bbox[i].min(t.info.bbox[i]);
                out.bbox[i + 2] = out.bbox[i + 2].max(t.info.bbox[i + 2]);
            }
        }
        Some(out)
    }

    pub fn max_zoom(&self) -> u8 {
        self.all().map(|d| d.manifest.max_zoom).max().unwrap_or(0)
    }

    /// Described like any other dataset, so that any client can show it.
    pub fn info(&self) -> DatasetInfo<'_> {
        let mut attribution: Vec<Attribution> = Vec::new();
        let mut capabilities = vec![Capability::Tiles];
        let mut profiles = Vec::new();
        for i in self.all().map(|d| d.info()) {
            for a in i.attribution {
                if !attribution.contains(&a) {
                    attribution.push(a);
                }
            }
            for c in i.capabilities {
                if !capabilities.contains(&c) {
                    capabilities.push(c);
                }
            }
            for p in i.profiles {
                if !profiles.contains(&p) {
                    profiles.push(p);
                }
            }
        }
        capabilities.sort();
        profiles.sort_by_key(|p| *p as u8);
        DatasetInfo {
            id: WORLD,
            version: &self.version,
            names: &self.base.manifest.names,
            bbox: self.base.manifest.bbox,
            min_zoom: 0,
            max_zoom: self.max_zoom(),
            attribution,
            capabilities,
            terrain: self.terrain(),
            profiles,
            composite: true,
            frame: None,
            body: None,
            frames: &[],
        }
    }
}

/// Is this a dataset that is shown only as a part of the world?
pub fn hidden(id: &str) -> bool {
    id == BASE
}
