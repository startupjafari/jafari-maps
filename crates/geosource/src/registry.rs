//! Known sources with their licenses. A source that is not listed here cannot
//! be downloaded or built from: unclear rights are a reason to refuse.

#[path = "moon.rs"]
pub mod moon;
#[path = "regions.rs"]
mod regions;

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

/// The same model with a sample every 90 m, for the whole world without a gap.
/// The PDF that lies beside its files in the bucket is that of another, closed
/// instance; the license of this one is in the document below, checked
/// 25.12.2026, and has the same rights and duties as that of 30 m.
pub const COPERNICUS_DEM_90: Source = Source {
    id: "copernicus-dem-90",
    name: "Copernicus DEM GLO-90",
    license: "LicenseRef-Copernicus-WorldDEM-90",
    attribution: "Copernicus DEM © DLR, Airbus",
    url: "https://dataspace.copernicus.eu/sites/default/files/media/files/2025-06/copernicus_contributing_mission_data_access_v2_cop_dem_licenses.pdf",
    share_alike: false,
    mergeable: false,
    namespace: 0,
    notice: "produced using Copernicus WorldDEM™-90 © DLR e.V. 2010-2014 and © Airbus Defence and \
             Space GmbH 2014-2018 provided under COPERNICUS by the European Union and ESA; all \
             rights reserved. The organisations in charge of the Copernicus programme by law or by \
             delegation do not incur any liability for any use of the Copernicus WorldDEM™-90",
};

/// Heights of the whole world for small scales, one value per minute of arc.
pub const ETOPO: Source = Source {
    id: "etopo",
    name: "ETOPO 2022",
    license: "CC0-1.0",
    attribution: "NOAA NCEI, ETOPO 2022",
    url: "https://doi.org/10.25921/fd45-gt74",
    share_alike: false,
    // A file of its own, not map objects.
    mergeable: false,
    namespace: 0,
    notice: "NOAA National Centers for Environmental Information. 2022: ETOPO 2022 15 Arc-Second \
             Global Relief Model. Not to be used for navigation",
};
pub const ETOPO_VERSION: &str = "2022.1";
/// The surface of the ice, not the rock below it: 465 969 062 bytes on
/// 25.12.2026. No checksum is published.
pub const ETOPO_URL: &str = "https://www.ngdc.noaa.gov/mgg/global/relief/ETOPO2022/data/60s/60s_surface_elev_gtif/ETOPO_2022_v1_60s_N90W180_surface.tif";

/// Sources of `terrain.jgf`.
pub const HEIGHTS: [&str; 3] = [COPERNICUS_DEM.id, COPERNICUS_DEM_90.id, ETOPO.id];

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
    COPERNICUS_DEM_90,
    ETOPO,
    OVERTURE,
    OPENADDRESSES,
    GEONAMES,
    WIKIDATA,
    crate::cldr::SOURCE,
    moon::LOLA,
    moon::LROC,
    moon::MOON_KIT,
    moon::DIVINER,
    moon::LEND,
    moon::GRAIL,
    moon::LUNAR_PROSPECTOR,
    moon::LRO_MOSAICS,
    moon::SLDEM,
    moon::MOON_GEOLOGY,
    moon::IAU_NAMES,
    moon::ICE_FAVORABILITY,
    moon::ICE_SHADOWS,
    moon::DIVINER_MINERALS,
    moon::NAIF,
    moon::HORIZONS,
    moon::LRV_REPORT,
    moon::APOLLO_17,
    moon::DEEP_SPACE_CHRONICLE,
    moon::NASA_SCIENCE,
    moon::APOLLO_NUMBERS,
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
    /// Part of a country that is too large to build at once, or islands that
    /// no extract has: `jmaps world split` cuts them out of the planet.
    Cut,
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
    /// Codes (ISO 3166-1) of the countries inside, the main ones first. Empty
    /// for continents and the planet, which are not parts of the world map.
    pub iso: &'static [&'static str],
    /// First part of the address on the Geofabrik server.
    pub continent: &'static str,
    /// Size of the extract when the list was made, for estimates.
    pub kilobytes: u32,
}

const fn continent(id: &'static str, names: [&'static str; 3]) -> Region {
    Region {
        id,
        names,
        origin: Origin::Geofabrik(id),
        country: None,
        iso: &[],
        continent: id,
        kilobytes: 0,
    }
}

/// Extracts larger than a country.
const WHOLES: &[Region] = &[
    continent("asia", ["Азия", "Азия", "Asia"]),
    continent("europe", ["Еуропа", "Европа", "Europe"]),
    continent("africa", ["Африка", "Африка", "Africa"]),
    continent(
        "north-america",
        ["Солтүстік Америка", "Северная Америка", "North America"],
    ),
    continent(
        "south-america",
        ["Оңтүстік Америка", "Южная Америка", "South America"],
    ),
    Region {
        origin: Origin::Planet,
        ..continent("planet", ["Бүкіл әлем", "Весь мир", "World"])
    },
];

/// The regions that together make the world, each part of it once.
pub const COUNTRIES: &[Region] = regions::COUNTRIES;

/// Everything that can be downloaded.
pub fn regions() -> impl Iterator<Item = &'static Region> {
    COUNTRIES.iter().chain(regions::DIVIDED).chain(WHOLES)
}

/// Two-letter code of a country (ISO 3166-1) by its code in Natural Earth.
pub fn iso2(country: &str) -> Option<&'static str> {
    let r = regions().find(|r| r.country == Some(country))?;
    r.iso.first().copied()
}

pub fn region(id: &str) -> Option<&'static Region> {
    regions().find(|r| r.id == id)
}

impl Region {
    /// Name of the source file without the date: not always that of the region.
    pub fn file_stem(&self) -> &'static str {
        match self.origin {
            Origin::Geofabrik(path) => path.rsplit('/').next().unwrap_or(path),
            Origin::Cut => self.id,
            Origin::Planet => "planet",
        }
    }

    /// Address of the newest file; the server redirects to a dated one. That
    /// of a part of a country is the planet it is cut from.
    pub fn latest_url(&self) -> String {
        match self.origin {
            Origin::Geofabrik(path) => {
                let name = self.file_stem();
                format!("https://download.geofabrik.de/{path}/{name}-latest.osm.pbf")
            }
            Origin::Cut | Origin::Planet => {
                "https://planet.openstreetmap.org/pbf/planet-latest.osm.pbf".into()
            }
        }
    }
}

/// Bucket of the AWS Open Data programme with the cells of one degree.
pub const COPERNICUS_DEM_URL: &str = "https://copernicus-dem-30m.s3.amazonaws.com";
pub const COPERNICUS_DEM_90_URL: &str = "https://copernicus-dem-90m.s3.amazonaws.com";
/// Files of the source `esa-worldcover-s2-world` of the Data Engine.
pub const WORLDCOVER_S2_URL: &str = "https://esa-worldcover-s2.s3.eu-central-1.amazonaws.com";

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
        let all: Vec<_> = regions().collect();
        for (i, r) in all.iter().enumerate() {
            assert!(all[..i].iter().all(|o| o.id != r.id));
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

    #[test]
    fn the_world_has_every_country_once() {
        assert_eq!(COUNTRIES.len(), 218);
        // The members of the United Nations and the two observers, from
        // https://www.un.org/en/about-us/member-states (24.12.2026).
        let members = "AF AL DZ AD AO AG AR AM AU AT AZ BS BH BD BB BY BE BZ BJ BT BO BA BW BR BN \
            BG BF BI CV KH CM CA CF TD CL CN CO KM CG CR CI HR CU CY CZ KP CD DK DJ DM DO EC EG SV \
            GQ ER EE SZ ET FJ FI FR GA GM GE DE GH GR GD GT GN GW GY HT HN HU IS IN ID IR IQ IE IL \
            IT JM JP JO KZ KE KI KW KG LA LV LB LS LR LY LI LT LU MG MW MY MV ML MT MH MR MU MX FM \
            MD MC MN ME MA MZ MM NA NR NP NL NZ NI NE NG MK NO OM PK PW PA PG PY PE PH PL PT QA KR \
            RO RU RW KN LC VC WS SM ST SA SN RS SC SL SG SK SI SB SO ZA SS ES LK SD SR SE CH SY TJ \
            TZ TH TL TG TO TT TN TR TM TV UG UA AE GB US UY UZ VU VE VN YE ZM ZW VA PS";
        let members: Vec<&str> = members.split_whitespace().collect();
        assert_eq!(members.len(), 195);
        for code in members {
            let main = COUNTRIES.iter().filter(|r| r.iso.contains(&code)).count();
            // Spain and France also have regions far away from them, and some
            // countries are too large to build at once.
            let known = match code {
                "ES" | "DE" | "RU" => 2,
                "FR" | "CA" => 3,
                "US" => 7,
                _ => 1,
            };
            assert_eq!(main, known, "{code}");
        }
        for r in COUNTRIES {
            assert!(!crate::outlines::limits(r.id).is_empty(), "{}", r.id);
            // Routes of more do not fit into 5 GB of memory.
            assert!(r.kilobytes > 0 && r.kilobytes < 2_800_000, "{}", r.id);
        }
        assert_eq!(region("caribbean").unwrap().file_stem(), "central-america");
        for whole in ["germany", "france", "russia", "canada"] {
            assert!(region(whole).is_some() && !COUNTRIES.iter().any(|r| r.id == whole));
        }
        assert_eq!(iso2("ATF"), Some("TF"));
        assert_eq!(iso2("DEU"), Some("DE"));
        assert_eq!(iso2("KAZ"), Some("KZ"));
        assert_eq!(iso2("USA"), Some("US"));
    }
}
