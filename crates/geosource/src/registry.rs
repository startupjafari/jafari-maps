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
    /// Its data may be merged into a database under the ODbL. If not, the
    /// source stays a layer of its own and never enters `features.jgf`.
    pub mergeable: bool,
    /// The top four bits of the ids of its objects, see `docs/GEOFUSION.md`.
    /// 0 is Natural Earth and sources whose objects have no ids of ours.
    pub namespace: u8,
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
    mergeable: true,
    namespace: 0,
    notice: "",
};

pub const NATURAL_EARTH: Source = Source {
    id: "naturalearth",
    name: "Natural Earth",
    license: "LicenseRef-NaturalEarth-PublicDomain",
    attribution: "Made with Natural Earth",
    url: "https://www.naturalearthdata.com/about/terms-of-use/",
    share_alike: false,
    mergeable: true,
    namespace: 0,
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
    // A file of its own, not map objects; see docs/LICENSING.md.
    mergeable: false,
    namespace: 0,
    // Articles 4 to 7 of the license; the wording is prescribed.
    notice: "produced using Copernicus WorldDEM-30 © DLR e.V. 2010-2014 and © Airbus Defence and \
             Space GmbH 2014-2018 provided under COPERNICUS by the European Union and ESA; all \
             rights reserved. The organisations in charge of the Copernicus programme by law or by \
             delegation do not incur any liability for any use of the Copernicus WorldDEM-30",
};

/// Overture Maps. The license belongs to a record, not to the whole: the
/// field `sources` of each names it, and [`terms`] decides what may be merged.
pub const OVERTURE: Source = Source {
    id: "overture",
    name: "Overture Maps",
    license: "CDLA-Permissive-2.0 AND CC0-1.0 AND Apache-2.0 AND ODbL-1.0",
    attribution: "Overture Maps Foundation",
    url: "https://docs.overturemaps.org/attribution/",
    share_alike: true,
    mergeable: true,
    namespace: 1,
    notice: "Contains data from Meta, Microsoft and other contributors of the Overture Maps \
             Foundation (CDLA Permissive 2.0), AllThePlaces (CC0 1.0) and Foursquare (Apache 2.0; \
             Copyright 2024 Foursquare Labs, Inc. All rights reserved.), changed: selected, \
             converted and merged with OpenStreetMap",
};

/// OpenAddresses collects files of many publishers; it grants no license for
/// them. An import names the license of the file, and [`terms`] judges it.
pub const OPENADDRESSES: Source = Source {
    id: "openaddresses",
    name: "OpenAddresses",
    license: PER_FILE,
    attribution: "OpenAddresses",
    url: "https://openaddresses.io/",
    share_alike: false,
    mergeable: true,
    namespace: 2,
    notice: "",
};

/// CC BY 4.0 adds conditions that the ODbL does not carry on, so GeoNames
/// stays an independent layer:
/// <https://osmfoundation.org/wiki/Licence/Licence_Compatibility>.
pub const GEONAMES: Source = Source {
    id: "geonames",
    name: "GeoNames",
    license: "CC-BY-4.0",
    attribution: "GeoNames",
    url: "https://www.geonames.org/about.html",
    share_alike: false,
    mergeable: false,
    namespace: 3,
    notice: "",
};

/// Labels of Wikidata, joined to the map by the tag `wikidata`.
pub const WIKIDATA: Source = Source {
    id: "wikidata",
    name: "Wikidata",
    license: "CC0-1.0",
    attribution: "Wikidata",
    url: "https://www.wikidata.org/wiki/Wikidata:Licensing",
    share_alike: false,
    mergeable: true,
    namespace: 4,
    notice: "",
};

/// License of a source whose every file has its own; records of such files
/// carry an identifier that [`terms`] knows.
pub const PER_FILE: &str = "LicenseRef-PerFile";

pub const SOURCES: &[Source] = &[
    OSM,
    NATURAL_EARTH,
    COPERNICUS_DEM,
    OVERTURE,
    OPENADDRESSES,
    GEONAMES,
    WIKIDATA,
    crate::cldr::SOURCE,
];

/// What a license lets us do with a single record or file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Terms {
    pub license: &'static str,
    /// See [`Source::mergeable`].
    pub mergeable: bool,
}

/// Licenses we have read and accept. `None` means no use at all: unclear
/// rights are a reason to refuse.
pub fn terms(license: &str) -> Option<Terms> {
    const KNOWN: &[(&str, bool)] = &[
        ("ODbL-1.0", true),
        ("CDLA-Permissive-2.0", true),
        ("CC0-1.0", true),
        ("PDDL-1.0", true),
        ("Apache-2.0", true),
        ("CC-BY-4.0", false),
    ];
    // Overture writes some of them without the version or with spaces.
    let plain = license.trim().replace(' ', "-").to_ascii_lowercase();
    KNOWN
        .iter()
        .find(|(id, _)| id.to_ascii_lowercase() == plain)
        .map(|&(license, mergeable)| Terms { license, mergeable })
}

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

/// Two-letter code of a country (ISO 3166-1) by its code in Natural Earth.
pub fn iso2(country: &str) -> Option<&'static str> {
    Some(match country {
        "KAZ" => "KZ",
        "KGZ" => "KG",
        "UZB" => "UZ",
        "TJK" => "TJ",
        "TKM" => "TM",
        "RUS" => "RU",
        "BLR" => "BY",
        "ARM" => "AM",
        "AZE" => "AZ",
        "MDA" => "MD",
        "MNG" => "MN",
        "MCO" => "MC",
        _ => return None,
    })
}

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
    (
        "ne_10m_populated_places.zip",
        "https://naciscdn.org/naturalearth/10m/cultural/ne_10m_populated_places.zip",
        2_811_199,
        "cd149186f03d2603e0410da399b980a4357d0ac32d3a2305a49ed3dffcc41d7b",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn licenses_decide_what_is_merged() {
        let merge = |l| terms(l).map(|t| t.mergeable);
        assert_eq!(merge("CDLA-Permissive-2.0"), Some(true));
        assert_eq!(merge("odbl-1.0"), Some(true));
        assert_eq!(merge("CC-BY-4.0"), Some(false));
        for unknown in ["", "CC-BY-SA-4.0", "CC-BY-NC-4.0", "other", PER_FILE] {
            assert_eq!(merge(unknown), None, "{unknown:?}");
        }
    }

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
            assert!(r.country.is_none_or(|c| iso2(c).is_some()));
        }
        for (i, s) in SOURCES.iter().enumerate().filter(|s| s.1.namespace > 0) {
            assert!(s.namespace < 16);
            assert!(SOURCES[..i].iter().all(|o| o.namespace != s.namespace));
        }
        assert_eq!(source("google"), None);
        assert_eq!(
            region("kazakhstan").unwrap().latest_url(),
            "https://download.geofabrik.de/asia/kazakhstan/kazakhstan-latest.osm.pbf"
        );
    }
}
