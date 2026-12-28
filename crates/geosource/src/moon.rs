//! Sources of the maps of the Moon. Their terms were read on 28.12.2026 on the
//! page in `url`; `docs/MOON_SOURCES.md` quotes them and names the sources that
//! were left out.

use super::Source;

const fn source(
    id: &'static str,
    name: &'static str,
    license: &'static str,
    attribution: &'static str,
    url: &'static str,
    notice: &'static str,
) -> Source {
    Source {
        id,
        name,
        license,
        attribution,
        url,
        share_alike: false,
        // Layers of another body: never a part of the map of the Earth.
        mergeable: false,
        namespace: 0,
        notice,
    }
}

/// Works of NASA are not subject to copyright in the United States.
const NASA: &str = "LicenseRef-NASA-PublicDomain";
const NASA_TERMS: &str = "https://www.nasa.gov/nasa-brand-center/images-and-media/";
/// What NASA asks of everyone who shows its works.
const NO_ENDORSEMENT: &str = "Source: NASA. Its use does not mean that NASA endorses this product";

pub const LOLA: Source = source(
    "lola",
    "LRO LOLA, gridded data",
    NASA,
    "NASA/GSFC/MIT LOLA",
    NASA_TERMS,
    NO_ENDORSEMENT,
);

/// Only files of the archive (PDS). Pictures of the site itself are under
/// copyright and must not be taken.
pub const LROC: Source = source(
    "lroc",
    "LRO LROC, archive data",
    "LicenseRef-LROC-PDS-PublicDomain",
    "NASA/GSFC/Intuitive Machines",
    "https://lroc.im-ldi.com/about/terms",
    NO_ENDORSEMENT,
);

pub const MOON_KIT: Source = source(
    "nasa-moon-kit",
    "NASA CGI Moon Kit",
    NASA,
    "NASA's Scientific Visualization Studio, LROC WAC",
    NASA_TERMS,
    NO_ENDORSEMENT,
);

pub const DIVINER: Source = source(
    "diviner",
    "LRO Diviner, derived data",
    NASA,
    "NASA/UCLA Diviner",
    NASA_TERMS,
    NO_ENDORSEMENT,
);

pub const LEND: Source = source(
    "lend",
    "LRO LEND, averaged counts",
    NASA,
    "NASA/Roscosmos LEND",
    NASA_TERMS,
    NO_ENDORSEMENT,
);

pub const GRAIL: Source = source(
    "grail",
    "GRAIL gravity fields",
    NASA,
    "NASA/JPL/GSFC GRAIL",
    NASA_TERMS,
    NO_ENDORSEMENT,
);

pub const LUNAR_PROSPECTOR: Source = source(
    "lunar-prospector",
    "Lunar Prospector GRS and NS",
    NASA,
    "NASA/LANL Lunar Prospector",
    NASA_TERMS,
    NO_ENDORSEMENT,
);

pub const LRO_MOSAICS: Source = source(
    "usgs-lro-mosaics",
    "USGS Astrogeology, mosaics of LRO",
    "LicenseRef-USGS-PublicDomain",
    "NASA/GSFC, USGS Astrogeology",
    "https://astrogeology.usgs.gov/search/map/moon_lro_lola_dem_118m",
    "",
);

/// The page of the merged heights says "public domain"; half of them comes
/// from the Terrain Camera, and JAXA asks to be named and changes to be told.
pub const SLDEM: Source = source(
    "sldem2015",
    "SLDEM2015, LOLA and Kaguya TC",
    "LicenseRef-USGS-PublicDomain",
    "NASA LOLA, ISAS/JAXA Kaguya, USGS Astrogeology",
    "https://astrogeology.usgs.gov/search/map/moon_lro_lola_selene_kaguya_tc_dem_merge_60n60s_59m",
    "Contains data of ISAS/JAXA, changed: resampled and tiled",
);

pub const MOON_GEOLOGY: Source = source(
    "usgs-moon-geology",
    "Unified Geologic Map of the Moon, 1:5M",
    "CC0-1.0",
    "USGS Astrogeology, Fortezzo, Spudis, Harrel 2020",
    "https://astrogeology.usgs.gov/search/map/unified_geologic_map_of_the_moon_1_5m_2020",
    "",
);

pub const IAU_NAMES: Source = source(
    "iau-nomenclature",
    "Gazetteer of Planetary Nomenclature",
    "LicenseRef-IAU-Gazetteer-PublicDomain",
    "IAU WGPSN, USGS Astrogeology",
    "https://planetarynames.wr.usgs.gov/Page/FAQ",
    "",
);

/// The page allows everything ("Access Constraints: none") and asks to cite.
pub const ICE_FAVORABILITY: Source = source(
    "ice-favorability",
    "Ice Favorability Index of the poles",
    "LicenseRef-USGS-NoConstraints",
    "Cannon and Britt 2020, USGS Astrogeology",
    "https://astrogeology.usgs.gov/search/map/moon_ice_favorability_index_south_pole_591mp",
    "",
);

pub const ICE_SHADOWS: Source = source(
    "lemelin-2021",
    "Shadowed regions with signs of water ice, south pole",
    "CC-BY-4.0",
    "Lemelin et al. 2021, CC BY 4.0",
    "https://doi.org/10.5281/zenodo.4646092",
    "Changed: converted to the format of this map",
);

pub const DIVINER_MINERALS: Source = source(
    "lucey-2021",
    "Lunar mineralogy of Diviner and Kaguya MI",
    "CC-BY-4.0",
    "Lucey et al. 2021, CC BY 4.0",
    "https://doi.org/10.5281/zenodo.4558194",
    "Changed: resampled and tiled",
);

/// Kernels may be passed on unchanged.
pub const NAIF: Source = source(
    "naif",
    "NAIF SPICE kernels",
    "LicenseRef-NAIF-Rules",
    "NASA/JPL NAIF",
    "https://naif.jpl.nasa.gov/naif/rules.html",
    "",
);

pub const HORIZONS: Source = source(
    "jpl-horizons",
    "JPL Horizons",
    NASA,
    "NASA/JPL Horizons",
    "https://ssd-api.jpl.nasa.gov/doc/horizons.html",
    NO_ENDORSEMENT,
);

/// Paths of the rovers of Apollo 15 and 16. The page of the report marks it as
/// open to public use.
pub const LRV_REPORT: Source = source(
    "nasa-tn-d-7469",
    "NASA TN D-7469, navigation of the lunar rovers",
    NASA,
    "NASA/MSFC, E. C. Smith, W. C. Mastin (1973)",
    "https://ntrs.nasa.gov/citations/19740003321",
    NO_ENDORSEMENT,
);

/// The page asks nothing but to name the authors.
pub const APOLLO_17: Source = source(
    "usgs-apollo17-haase",
    "Apollo 17 landing site map",
    "LicenseRef-USGS-CiteAuthors",
    "I. Haase et al. (2018), TU Berlin, DLR, LROC Team, USGS Astrogeology",
    "https://astrogeology.usgs.gov/search/map/moon_apollo_17_lroc_nac_landing_site_orthomosaic_50cm",
    "",
);

/// Facts only: places and days of landings up to 2000. Its second edition
/// (SP-2018-4041) says nothing about its terms and is not taken.
pub const DEEP_SPACE_CHRONICLE: Source = source(
    "deep-space-chronicle",
    "Deep Space Chronicle, NASA SP-2002-4524",
    NASA,
    "NASA History Division, A. A. Siddiqi (2002)",
    "https://ntrs.nasa.gov/citations/20020052429",
    NO_ENDORSEMENT,
);

/// Facts only: places of impacts after 2000. The terms of NASA allow factual
/// use of what is on its site; pictures of others there are marked and are not
/// taken.
pub const NASA_SCIENCE: Source = source(
    "nasa-science",
    "NASA Science, pages of the missions",
    NASA,
    "NASA Science",
    NASA_TERMS,
    NO_ENDORSEMENT,
);

/// Facts only: places and times of the Apollo landings and impacts.
pub const APOLLO_NUMBERS: Source = source(
    "apollo-by-the-numbers",
    "Apollo by the Numbers, NASA SP-2000-4029",
    NASA,
    "NASA History Division, R. W. Orloff (2000)",
    "https://ntrs.nasa.gov/citations/20010008244",
    NO_ENDORSEMENT,
);
