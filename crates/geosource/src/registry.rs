//! Known sources with their licenses. A source that is not listed here cannot
//! be downloaded or built from: unclear rights are a reason to refuse.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Source {
    pub id: &'static str,
    pub name: &'static str,
    /// SPDX identifier.
    pub license: &'static str,
    /// Text that must be shown with the map.
    pub attribution: &'static str,
    /// Page with the terms.
    pub url: &'static str,
    /// Published databases made from this source keep its license.
    pub share_alike: bool,
}

pub const OSM: Source = Source {
    id: "osm",
    name: "OpenStreetMap",
    license: "ODbL-1.0",
    attribution: "© OpenStreetMap contributors",
    url: "https://www.openstreetmap.org/copyright",
    share_alike: true,
};

pub const NATURAL_EARTH: Source = Source {
    id: "naturalearth",
    name: "Natural Earth",
    license: "LicenseRef-NaturalEarth-PublicDomain",
    attribution: "Made with Natural Earth",
    url: "https://www.naturalearthdata.com/about/terms-of-use/",
    share_alike: false,
};

pub const SOURCES: &[Source] = &[OSM, NATURAL_EARTH];

pub fn source(id: &str) -> Option<&'static Source> {
    SOURCES.iter().find(|s| s.id == id)
}

/// Where the files of a region come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Path on the Geofabrik server, for example `asia/kazakhstan`.
    Geofabrik(&'static str),
    /// The whole planet from openstreetmap.org.
    Planet,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub id: &'static str,
    /// Names in Kazakh, Russian and English.
    pub names: [&'static str; 3],
    pub origin: Origin,
}

const fn geofabrik(id: &'static str, path: &'static str, names: [&'static str; 3]) -> Region {
    Region {
        id,
        names,
        origin: Origin::Geofabrik(path),
    }
}

/// Regions with names in all interface languages. Paths were checked against
/// the index of the Geofabrik server.
pub const REGIONS: &[Region] = &[
    geofabrik(
        "kazakhstan",
        "asia/kazakhstan",
        ["Қазақстан", "Казахстан", "Kazakhstan"],
    ),
    geofabrik(
        "kyrgyzstan",
        "asia/kyrgyzstan",
        ["Қырғызстан", "Кыргызстан", "Kyrgyzstan"],
    ),
    geofabrik(
        "uzbekistan",
        "asia/uzbekistan",
        ["Өзбекстан", "Узбекистан", "Uzbekistan"],
    ),
    geofabrik(
        "tajikistan",
        "asia/tajikistan",
        ["Тәжікстан", "Таджикистан", "Tajikistan"],
    ),
    geofabrik(
        "turkmenistan",
        "asia/turkmenistan",
        ["Түрікменстан", "Туркменистан", "Turkmenistan"],
    ),
    geofabrik("russia", "russia", ["Ресей", "Россия", "Russia"]),
    geofabrik(
        "belarus",
        "europe/belarus",
        ["Беларусь", "Беларусь", "Belarus"],
    ),
    geofabrik("armenia", "asia/armenia", ["Армения", "Армения", "Armenia"]),
    geofabrik(
        "azerbaijan",
        "asia/azerbaijan",
        ["Әзербайжан", "Азербайджан", "Azerbaijan"],
    ),
    geofabrik(
        "moldova",
        "europe/moldova",
        ["Молдова", "Молдова", "Moldova"],
    ),
    geofabrik(
        "mongolia",
        "asia/mongolia",
        ["Моңғолия", "Монголия", "Mongolia"],
    ),
    geofabrik("monaco", "europe/monaco", ["Монако", "Монако", "Monaco"]),
    geofabrik("asia", "asia", ["Азия", "Азия", "Asia"]),
    geofabrik("europe", "europe", ["Еуропа", "Европа", "Europe"]),
    geofabrik("africa", "africa", ["Африка", "Африка", "Africa"]),
    geofabrik(
        "north-america",
        "north-america",
        ["Солтүстік Америка", "Северная Америка", "North America"],
    ),
    geofabrik(
        "south-america",
        "south-america",
        ["Оңтүстік Америка", "Южная Америка", "South America"],
    ),
    Region {
        id: "planet",
        names: ["Бүкіл әлем", "Весь мир", "World"],
        origin: Origin::Planet,
    },
];

pub fn region(id: &str) -> Option<&'static Region> {
    REGIONS.iter().find(|r| r.id == id)
}

impl Region {
    /// Address of the newest file; the server redirects to a dated one.
    pub fn latest_url(&self) -> String {
        match self.origin {
            Origin::Geofabrik(path) => {
                let name = path.rsplit('/').next().unwrap_or(path);
                format!("https://download.geofabrik.de/{path}/{name}-latest.osm.pbf")
            }
            Origin::Planet => "https://planet.openstreetmap.org/pbf/planet-latest.osm.pbf".into(),
        }
    }
}

/// A file of a source that is pinned to one version: `(name, address, size,
/// SHA-256)`.
pub type Pinned = (&'static str, &'static str, u64, &'static str);

pub const NATURAL_EARTH_VERSION: &str = "5.1.1";
pub const NATURAL_EARTH_FILES: &[Pinned] = &[
    (
        "ne_10m_ocean.zip",
        "https://naciscdn.org/naturalearth/10m/physical/ne_10m_ocean.zip",
        3_189_765,
        "db626fcd5d50b096b156c78a2cc95011b39f32a61b4e47d147e3f7a77b8b2719",
    ),
    (
        "ne_10m_lakes.zip",
        "https://naciscdn.org/naturalearth/10m/physical/ne_10m_lakes.zip",
        2_349_685,
        "0803a06f9c3cb4671d89b68c48b142aad9366ba40f665245e12a913fbc61722a",
    ),
    (
        "ne_10m_admin_0_boundary_lines_land.zip",
        "https://naciscdn.org/naturalearth/10m/cultural/ne_10m_admin_0_boundary_lines_land.zip",
        1_036_202,
        "16ead035f539c8b6c23650c5845d86ad3556553e7456bdf9b4730210f26aacbe",
    ),
    (
        "ne_10m_admin_0_countries.zip",
        "https://naciscdn.org/naturalearth/10m/cultural/ne_10m_admin_0_countries.zip",
        4_930_492,
        "ce1ac7036499a0edd641fbc093cd209a98f96a49d2eca8480aaacad35138a7f6",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_source_has_terms_and_ids_are_unique() {
        for (i, s) in SOURCES.iter().enumerate() {
            assert!(!s.license.is_empty() && !s.attribution.is_empty());
            assert!(s.url.starts_with("https://"));
            assert!(SOURCES[..i].iter().all(|o| o.id != s.id));
        }
        for (i, r) in REGIONS.iter().enumerate() {
            assert!(REGIONS[..i].iter().all(|o| o.id != r.id));
            assert!(r.names.iter().all(|n| !n.is_empty()));
        }
        assert_eq!(source("google"), None);
        assert_eq!(
            region("kazakhstan").unwrap().latest_url(),
            "https://download.geofabrik.de/asia/kazakhstan/kazakhstan-latest.osm.pbf"
        );
    }
}
