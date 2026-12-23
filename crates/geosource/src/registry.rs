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
    /// Longer text that the license wants next to the data and in the
    /// description of the map; empty if there is none.
    pub notice: &'static str,
}

pub const OSM: Source = Source {
    id: "osm",
    name: "OpenStreetMap",
    license: "ODbL-1.0",
    attribution: "© OpenStreetMap contributors",
    url: "https://www.openstreetmap.org/copyright",
    share_alike: true,
    notice: "",
};

pub const NATURAL_EARTH: Source = Source {
    id: "naturalearth",
    name: "Natural Earth",
    license: "LicenseRef-NaturalEarth-PublicDomain",
    attribution: "Made with Natural Earth",
    url: "https://www.naturalearthdata.com/about/terms-of-use/",
    share_alike: false,
    notice: "",
};

/// Copernicus DEM GLO-30 Public. Heights of the surface, with buildings and
/// trees, above the EGM2008 geoid.
pub const COPERNICUS_DEM: Source = Source {
    id: "copernicus-dem",
    name: "Copernicus DEM GLO-30",
    license: "LicenseRef-Copernicus-WorldDEM-30",
    attribution: "Copernicus DEM © DLR, Airbus",
    url: "https://docs.sentinel-hub.com/api/latest/static/files/data/dem/resources/license/License-COPDEM-30.pdf",
    share_alike: false,
    // Articles 4 to 7 of the license; the wording is prescribed.
    notice: "produced using Copernicus WorldDEM-30 © DLR e.V. 2010-2014 and © Airbus Defence and \
             Space GmbH 2014-2018 provided under COPERNICUS by the European Union and ESA; all \
             rights reserved. The organisations in charge of the Copernicus programme by law or by \
             delegation do not incur any liability for any use of the Copernicus WorldDEM-30",
};

pub const SOURCES: &[Source] = &[OSM, NATURAL_EARTH, COPERNICUS_DEM];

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
    /// Code (`ADM0_A3`) of the outline in Natural Earth, for single countries.
    pub country: Option<&'static str>,
}

const fn geofabrik(id: &'static str, path: &'static str, names: [&'static str; 3]) -> Region {
    Region {
        id,
        names,
        origin: Origin::Geofabrik(path),
        country: None,
    }
}

impl Region {
    const fn country(self, code: &'static str) -> Self {
        Self {
            country: Some(code),
            ..self
        }
    }
}

/// Regions with names in all interface languages. Paths were checked against
/// the index of the Geofabrik server.
pub const REGIONS: &[Region] = &[
    geofabrik(
        "kazakhstan",
        "asia/kazakhstan",
        ["Қазақстан", "Казахстан", "Kazakhstan"],
    )
    .country("KAZ"),
    geofabrik(
        "kyrgyzstan",
        "asia/kyrgyzstan",
        ["Қырғызстан", "Кыргызстан", "Kyrgyzstan"],
    )
    .country("KGZ"),
    geofabrik(
        "uzbekistan",
        "asia/uzbekistan",
        ["Өзбекстан", "Узбекистан", "Uzbekistan"],
    )
    .country("UZB"),
    geofabrik(
        "tajikistan",
        "asia/tajikistan",
        ["Тәжікстан", "Таджикистан", "Tajikistan"],
    )
    .country("TJK"),
    geofabrik(
        "turkmenistan",
        "asia/turkmenistan",
        ["Түрікменстан", "Туркменистан", "Turkmenistan"],
    )
    .country("TKM"),
    geofabrik("russia", "russia", ["Ресей", "Россия", "Russia"]).country("RUS"),
    geofabrik(
        "belarus",
        "europe/belarus",
        ["Беларусь", "Беларусь", "Belarus"],
    )
    .country("BLR"),
    geofabrik("armenia", "asia/armenia", ["Армения", "Армения", "Armenia"]).country("ARM"),
    geofabrik(
        "azerbaijan",
        "asia/azerbaijan",
        ["Әзербайжан", "Азербайджан", "Azerbaijan"],
    )
    .country("AZE"),
    geofabrik(
        "moldova",
        "europe/moldova",
        ["Молдова", "Молдова", "Moldova"],
    )
    .country("MDA"),
    geofabrik(
        "mongolia",
        "asia/mongolia",
        ["Моңғолия", "Монголия", "Mongolia"],
    )
    .country("MNG"),
    geofabrik("monaco", "europe/monaco", ["Монако", "Монако", "Monaco"]).country("MCO"),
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
        country: None,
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

/// Bucket of the AWS Open Data programme with the cells of one degree.
pub const COPERNICUS_DEM_URL: &str = "https://copernicus-dem-30m.s3.amazonaws.com";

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
