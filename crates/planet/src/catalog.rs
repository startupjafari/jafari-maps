//! Products that can be loaded: address, size, license.
//!
//! A product is one thing of one source: a mosaic, a model of heights, a table.
//! Another body is another file next to `catalog/moon.rs`; nothing here asks
//! for the name of a body.

mod moon;

use geosource::registry::{self, Source};
use serde::Serialize;
use std::fmt;
use std::str::FromStr;

/// What a product is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Layer {
    Imagery,
    Relief,
    Geology,
    Minerals,
    Ice,
    Hydrogen,
    Temperature,
    Gravity,
    Light,
    Names,
    Landings,
    Traverses,
    Ephemeris,
}

impl Layer {
    pub const ALL: [Self; 13] = [
        Self::Imagery,
        Self::Relief,
        Self::Geology,
        Self::Minerals,
        Self::Ice,
        Self::Hydrogen,
        Self::Temperature,
        Self::Gravity,
        Self::Light,
        Self::Names,
        Self::Landings,
        Self::Traverses,
        Self::Ephemeris,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Imagery => "imagery",
            Self::Relief => "relief",
            Self::Geology => "geology",
            Self::Minerals => "minerals",
            Self::Ice => "ice",
            Self::Hydrogen => "hydrogen",
            Self::Temperature => "temperature",
            Self::Gravity => "gravity",
            Self::Light => "light",
            Self::Names => "names",
            Self::Landings => "landings",
            Self::Traverses => "traverses",
            Self::Ephemeris => "ephemeris",
        }
    }
}

/// How much is loaded. Each tier adds to the ones before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Tier {
    /// The whole body roughly, within [`SMALL_LIMIT`].
    Small,
    /// Mosaics of about 100 m.
    Standard,
    /// Local pictures and heights, and the largest models.
    Full,
}

/// Most that the tier `small` of a body may load, bytes.
pub const SMALL_LIMIT: u64 = 600_000_000;

impl Tier {
    pub const ALL: [Self; 3] = [Self::Small, Self::Standard, Self::Full];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Standard => "standard",
            Self::Full => "full",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnknownWord(String);

impl fmt::Display for UnknownWord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} is not known here", self.0)
    }
}

impl std::error::Error for UnknownWord {}

macro_rules! words {
    ($t:ty) => {
        impl fmt::Display for $t {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.id())
            }
        }

        impl FromStr for $t {
            type Err = UnknownWord;

            fn from_str(s: &str) -> Result<Self, UnknownWord> {
                let found = Self::ALL.into_iter().find(|t| t.id() == s);
                found.ok_or_else(|| UnknownWord(s.into()))
            }
        }
    };
}
words!(Layer);
words!(Tier);

/// What vouches for the bytes of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sum {
    /// Said by the archive itself.
    Md5(&'static str),
    /// Taken by us when the file was loaded for the first time.
    Sha256(&'static str),
    /// Nobody said one, and we have not loaded the file yet. Its size is
    /// checked, and the sum is kept beside it from then on.
    Unpublished,
    /// The file is made anew all the time: the size here is that of the day of
    /// the catalog, a plan asks for the present one.
    Changing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct File {
    /// Name on this machine.
    pub name: &'static str,
    pub url: &'static str,
    pub bytes: u64,
    pub sum: Sum,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Format {
    /// PDS3 image with a label beside it (`.LBL`) or at its head.
    PdsImage,
    GeoTiff,
    /// GeoTIFFs with tables in a zip.
    ZippedRaster,
    ZippedShapefile,
    /// Text or fixed records; a `.lbl`, `.fmt` or [`Product::note`] tells how.
    Table,
    /// SPICE kernel.
    Kernel,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Projection {
    /// Rows and columns are latitude and longitude. The longitude in the middle
    /// of the picture, east positive: 0 begins at 180 W, 180 begins at 0.
    Cylindrical {
        center: f64,
    },
    /// On the sphere, true at the pole, longitude 0 down (north) or up (south).
    PolarStereographic {
        north: bool,
    },
    /// No picture: coordinates in degrees, or cells in order.
    Degrees,
    /// Differs from file to file and is written in them.
    InFile,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Product {
    /// Also the name of its directory.
    pub id: &'static str,
    /// Of `geocore::body::Body`.
    pub body: &'static str,
    pub layer: Layer,
    pub tier: Tier,
    /// Of [`registry::Source`].
    pub source: &'static str,
    pub version: &'static str,
    pub files: &'static [File],
    pub format: Format,
    pub projection: Projection,
    /// Distance between samples. The instrument may see less, see `note`.
    pub resolution_m: Option<f64>,
    /// First and last day of the measurements; for an ephemeris, of its use.
    pub acquired: [Option<&'static str>; 2],
    pub published: Option<&'static str>,
    pub coverage: &'static str,
    pub citation: &'static str,
    /// How to read the numbers and what they are not.
    pub note: &'static str,
}

impl Product {
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.bytes).sum()
    }

    /// License and attribution. A product without them is not in the catalog.
    pub fn source(&self) -> Option<&'static Source> {
        registry::source(self.source)
    }
}

/// Everything known, of all bodies.
pub fn products() -> impl Iterator<Item = &'static Product> {
    moon::PRODUCTS.iter()
}

pub fn product(id: &str) -> Option<&'static Product> {
    products().find(|p| p.id == id)
}

/// Products of a body up to a tier. No layers mean all of them.
pub fn select(body: &str, up_to: Tier, layers: &[Layer]) -> Vec<&'static Product> {
    let wanted = |p: &&Product| {
        p.body == body && p.tier <= up_to && (layers.is_empty() || layers.contains(&p.layer))
    };
    products().filter(wanted).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_product_can_be_loaded_and_cited() {
        let mut ids = HashSet::new();
        for p in products() {
            assert!(ids.insert(p.id), "{} twice", p.id);
            assert!(geocore::body::Body::by_id(p.body).is_some(), "{}", p.id);
            let s = p.source().unwrap_or_else(|| panic!("{}: no source", p.id));
            assert!(!s.mergeable && !s.attribution.is_empty());
            assert!(!p.citation.is_empty() && !p.version.is_empty(), "{}", p.id);
            assert!(!p.files.is_empty());
            let mut names = HashSet::new();
            for f in p.files {
                assert!(names.insert(f.name), "{}: {} twice", p.id, f.name);
                assert!(f.url.starts_with("https://") && f.bytes > 0, "{}", f.url);
                let hex = |s: &str| s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
                match f.sum {
                    Sum::Md5(s) => assert!(s.len() == 32 && hex(s), "{}", f.name),
                    Sum::Sha256(s) => assert!(s.len() == 64 && hex(s), "{}", f.name),
                    Sum::Unpublished | Sum::Changing => {}
                }
            }
        }
    }

    #[test]
    fn the_small_tier_has_every_layer_and_stays_small() {
        let small = select("moon", Tier::Small, &[]);
        let bytes: u64 = small.iter().map(|p| p.bytes()).sum();
        assert!(bytes <= SMALL_LIMIT, "{bytes}");
        for l in Layer::ALL {
            assert!(small.iter().any(|p| p.layer == l), "{l}");
        }
        // What we have loaded ourselves is pinned.
        let mut files = small.iter().flat_map(|p| p.files);
        assert!(files.all(|f| f.sum != Sum::Unpublished));
    }

    #[test]
    fn tiers_and_layers_choose() {
        let count = |t| select("moon", t, &[]).len();
        assert!(count(Tier::Small) < count(Tier::Standard));
        assert!(count(Tier::Standard) < count(Tier::Full));
        let ice = select("moon", Tier::Full, &[Layer::Ice]);
        assert!(!ice.is_empty() && ice.iter().all(|p| p.layer == Layer::Ice));
        assert!(select("mars", Tier::Full, &[]).is_empty());
        assert_eq!("standard".parse(), Ok(Tier::Standard));
        assert_eq!("light".parse(), Ok(Layer::Light));
        assert!("huge".parse::<Tier>().is_err());
    }
}
