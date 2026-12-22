//! OSM tags to map classes. The rules are listed in `docs/DATASETS.md`.

use geocore::Class;

pub type Tags<'a> = [(&'a str, &'a str)];

/// A class and the key of the tag that decided it.
pub type Hit = (Class, &'static str);

pub fn get<'a>(tags: &Tags<'a>, key: &str) -> Option<&'a str> {
    tags.iter().find(|t| t.0 == key).map(|t| t.1)
}

fn is(tags: &Tags, key: &str, values: &[&str]) -> bool {
    get(tags, key).is_some_and(|v| values.contains(&v))
}

/// Present and not switched off.
fn on(tags: &Tags, key: &str) -> bool {
    get(tags, key).is_some_and(|v| v != "no")
}

fn named(tags: &Tags) -> bool {
    tags.iter()
        .any(|(k, _)| *k == "name" || k.starts_with("name:"))
}

/// Attributes kept in `features.jgf`; everything else in OSM is editing
/// notes, imports and details the map does not use.
pub fn keep_attr(key: &str) -> bool {
    matches!(
        key,
        "name"
            | "alt_name"
            | "old_name"
            | "int_name"
            | "short_name"
            | "official_name"
            | "ref"
            | "phone"
            | "website"
            | "opening_hours"
            | "operator"
            | "brand"
            | "cuisine"
            | "population"
            | "admin_level"
            | "ele"
            | "height"
            | "min_height"
            | "building:levels"
            | "building:min_level"
            | "layer"
            | "bridge"
            | "tunnel"
            | "oneway"
            | "surface"
            | "wikidata"
            | "intermittent"
            | "iata"
            | "email"
    ) || key.starts_with("addr:")
        || key.starts_with("contact:")
        || key.strip_prefix("name:").is_some_and(|l| l.len() <= 8)
}

// ------------------------------------------------------------------- lines --

pub fn road(tags: &Tags) -> Option<Hit> {
    let Some(v) = get(tags, "highway") else {
        return is(tags, "route", &["ferry"]).then_some((Class::FERRY, "route"));
    };
    let class = match v {
        "motorway" => Class::MOTORWAY,
        "trunk" => Class::TRUNK,
        "primary" => Class::PRIMARY,
        "secondary" => Class::SECONDARY,
        "tertiary" => Class::TERTIARY,
        "unclassified" | "road" => Class::UNCLASSIFIED,
        "residential" => Class::RESIDENTIAL_ROAD,
        "living_street" => Class::LIVING_STREET,
        "service" | "busway" | "bus_guideway" | "escape" | "raceway" => Class::SERVICE,
        "track" => Class::TRACK,
        "pedestrian" => Class::PEDESTRIAN,
        "footway" => Class::FOOTWAY,
        "cycleway" => Class::CYCLEWAY,
        "path" | "bridleway" | "via_ferrata" => Class::PATH,
        "steps" => Class::STEPS,
        "motorway_link" => Class::MOTORWAY_LINK,
        "trunk_link" => Class::TRUNK_LINK,
        "primary_link" => Class::PRIMARY_LINK,
        "secondary_link" => Class::SECONDARY_LINK,
        "tertiary_link" => Class::TERTIARY_LINK,
        "construction" => Class::ROAD_CONSTRUCTION,
        _ => return None, // corridors, platforms, proposals, rest areas
    };
    Some((class, "highway"))
}

/// Classes of a way drawn as a line.
pub fn lines(tags: &Tags, out: &mut Vec<Hit>) {
    out.extend(road(tags));
    if let Some(v) = get(tags, "railway") {
        let side = is(tags, "service", &["yard", "siding", "spur", "crossover"]);
        out.extend(match v {
            "rail" | "narrow_gauge" | "preserved" if side => Some((Class::RAILWAY_YARD, "railway")),
            "rail" | "narrow_gauge" | "preserved" => Some((Class::RAILWAY, "railway")),
            "subway" => Some((Class::SUBWAY, "railway")),
            "tram" => Some((Class::TRAM, "railway")),
            "light_rail" | "monorail" | "funicular" => Some((Class::LIGHT_RAIL, "railway")),
            _ => None,
        });
    }
    if is(
        tags,
        "aerialway",
        &[
            "cable_car",
            "gondola",
            "mixed_lift",
            "chair_lift",
            "drag_lift",
            "t-bar",
            "j-bar",
            "platter",
            "rope_tow",
            "magic_carpet",
        ],
    ) {
        out.push((Class::AERIALWAY, "aerialway"));
    }
    match get(tags, "aeroway") {
        Some("runway") => out.push((Class::RUNWAY, "aeroway")),
        Some("taxiway" | "taxilane") => out.push((Class::TAXIWAY, "aeroway")),
        _ => {}
    }
    out.extend(match get(tags, "waterway") {
        Some("river") => Some((Class::RIVER, "waterway")),
        Some("canal") => Some((Class::CANAL, "waterway")),
        Some("stream" | "tidal_channel") => Some((Class::STREAM, "waterway")),
        Some("ditch" | "drain") => Some((Class::DITCH, "waterway")),
        Some("dam" | "weir") => Some((Class::DAM, "waterway")),
        _ => None,
    });
}

// ------------------------------------------------------------------- areas --

/// Does a closed way describe an area rather than a loop road or fence?
pub fn closed_way_is_area(tags: &Tags) -> bool {
    match get(tags, "area") {
        Some("yes") => return true,
        Some("no") => return false,
        _ => {}
    }
    const AREA_KEYS: &[&str] = &[
        "building",
        "building:part",
        "landuse",
        "leisure",
        "amenity",
        "shop",
        "tourism",
        "place",
        "water",
        "boundary",
        "historic",
        "office",
        "craft",
        "healthcare",
        "public_transport",
        "military",
    ];
    tags.iter().any(|&(k, v)| match k {
        "natural" => !matches!(
            v,
            "coastline"
                | "ridge"
                | "cliff"
                | "tree_row"
                | "arete"
                | "valley"
                | "gully"
                | "earth_bank"
        ),
        "waterway" => matches!(v, "riverbank" | "dock" | "boatyard" | "dam"),
        "aeroway" => !matches!(v, "runway" | "taxiway" | "taxilane"),
        "highway" => matches!(v, "rest_area" | "services" | "platform"),
        "man_made" => matches!(v, "bridge" | "pier" | "works" | "wastewater_plant"),
        "railway" => matches!(v, "station" | "platform"),
        "power" => matches!(v, "plant" | "substation" | "generator"),
        _ => AREA_KEYS.contains(&k) && v != "no",
    })
}

fn water(tags: &Tags) -> Option<Hit> {
    if get(tags, "natural") == Some("water") {
        if is(tags, "place", &["sea", "ocean"]) || is(tags, "water", &["sea", "ocean"]) {
            return Some((Class::OCEAN, "natural"));
        }
        let class = match get(tags, "water") {
            Some("river" | "canal" | "stream" | "ditch" | "drain" | "lock" | "rapids") => {
                Class::RIVER_AREA
            }
            Some("reservoir" | "basin" | "wastewater") => Class::RESERVOIR,
            Some("pool") => Class::POOL,
            _ => Class::LAKE,
        };
        return Some((
            class,
            if get(tags, "water").is_some() {
                "water"
            } else {
                "natural"
            },
        ));
    }
    match (get(tags, "waterway"), get(tags, "landuse")) {
        (Some("riverbank" | "dock"), _) => Some((Class::RIVER_AREA, "waterway")),
        (_, Some("reservoir" | "basin" | "salt_pond")) => Some((Class::RESERVOIR, "landuse")),
        _ if get(tags, "leisure") == Some("swimming_pool") => Some((Class::POOL, "leisure")),
        _ => None,
    }
}

fn land(tags: &Tags) -> Option<Hit> {
    let by = |key, class| Some((class, key));
    let first = match get(tags, "landuse") {
        Some("forest") => by("landuse", Class::FOREST),
        Some("grass" | "meadow" | "village_green" | "recreation_ground" | "greenfield") => {
            by("landuse", Class::GRASS)
        }
        Some(
            "farmland"
            | "farmyard"
            | "orchard"
            | "vineyard"
            | "greenhouse_horticulture"
            | "plant_nursery",
        ) => by("landuse", Class::FARMLAND),
        Some("residential" | "allotments") => by("landuse", Class::RESIDENTIAL),
        Some("commercial" | "retail") => by("landuse", Class::COMMERCIAL),
        Some(
            "industrial" | "quarry" | "landfill" | "railway" | "garages" | "port" | "depot"
            | "construction" | "brownfield",
        ) => by("landuse", Class::INDUSTRIAL),
        Some("military") => by("landuse", Class::MILITARY),
        Some("cemetery") => by("landuse", Class::CEMETERY),
        Some("education") => by("landuse", Class::EDUCATION),
        Some("flowerbed") => by("landuse", Class::GARDEN),
        _ => None,
    };
    // More specific meanings win over plain land use.
    let special = match (get(tags, "leisure"), get(tags, "amenity")) {
        (Some("park" | "dog_park"), _) => by("leisure", Class::PARK),
        (Some("garden"), _) => by("leisure", Class::GARDEN),
        (Some("pitch" | "track" | "playground" | "stadium"), _) => by("leisure", Class::PITCH),
        (Some("golf_course" | "common"), _) => by("leisure", Class::GRASS),
        (Some("nature_reserve"), _) => by("leisure", Class::NATURE_RESERVE),
        (_, Some("school" | "kindergarten" | "college" | "university")) => {
            by("amenity", Class::EDUCATION)
        }
        (_, Some("hospital" | "clinic")) => by("amenity", Class::HOSPITAL_AREA),
        (_, Some("parking")) => by("amenity", Class::PARKING_AREA),
        (_, Some("grave_yard")) => by("amenity", Class::CEMETERY),
        _ => None,
    };
    special
        .or(first)
        .or_else(|| match get(tags, "natural") {
            Some("wood") => by("natural", Class::FOREST),
            Some("scrub" | "heath") => by("natural", Class::SCRUB),
            Some("grassland" | "fell" | "tundra") => by("natural", Class::GRASS),
            Some("wetland" | "mud") => by("natural", Class::WETLAND),
            Some("sand" | "beach" | "dune" | "shoal" | "desert") => by("natural", Class::SAND),
            Some("bare_rock" | "scree" | "shingle" | "rock" | "blockfield") => {
                by("natural", Class::ROCK)
            }
            Some("glacier") => by("natural", Class::GLACIER),
            _ => None,
        })
        .or_else(|| match get(tags, "tourism") {
            Some("zoo" | "theme_park") => by("tourism", Class::PARK),
            _ => None,
        })
        .or_else(|| match get(tags, "boundary") {
            Some("protected_area" | "national_park") => by("boundary", Class::NATURE_RESERVE),
            _ => None,
        })
        .or_else(|| {
            is(
                tags,
                "highway",
                &["pedestrian", "footway", "service", "living_street"],
            )
            .then_some((Class::PEDESTRIAN_AREA, "highway"))
        })
        .or_else(|| is(tags, "place", &["square"]).then_some((Class::PEDESTRIAN_AREA, "place")))
        .or_else(|| is(tags, "man_made", &["pier"]).then_some((Class::PEDESTRIAN_AREA, "man_made")))
}

pub fn is_building(tags: &Tags) -> bool {
    on(tags, "building")
}

/// Drawn classes of a closed way or a multipolygon. Points of interest and
/// boundaries are separate, see [`poi`] and [`border`].
pub fn areas(tags: &Tags, out: &mut Vec<Hit>) {
    if is_building(tags) {
        out.push((Class::BUILDING, "building"));
        return; // `amenity=school` on a building is not a school yard.
    }
    if on(tags, "building:part") {
        out.push((Class::BUILDING_PART, "building:part"));
        return;
    }
    match get(tags, "aeroway") {
        Some("aerodrome") => out.push((Class::AERODROME, "aeroway")),
        Some("apron") => out.push((Class::APRON, "aeroway")),
        Some("runway") => out.push((Class::RUNWAY, "aeroway")),
        Some("taxiway") => out.push((Class::TAXIWAY, "aeroway")),
        _ => {}
    }
    if get(tags, "waterway") == Some("dam") {
        out.push((Class::DAM, "waterway"));
    }
    if out.is_empty() {
        out.extend(water(tags).or_else(|| land(tags)));
    }
}

/// Class of an administrative boundary and its level.
pub fn border(tags: &Tags) -> Option<(Hit, u8)> {
    if get(tags, "boundary") != Some("administrative") {
        return None;
    }
    let level: u8 = get(tags, "admin_level")?.parse().ok()?;
    let class = match level {
        2 => Class::COUNTRY_BORDER,
        3 | 4 => Class::REGION_BORDER,
        5..=10 => Class::DISTRICT_BORDER,
        _ => return None,
    };
    Some(((class, "boundary"), level))
}

// ------------------------------------------------------------------ points --

pub fn place(tags: &Tags) -> Option<Hit> {
    let class = match get(tags, "place") {
        Some("country") => Class::COUNTRY,
        Some("state" | "province") => Class::REGION,
        Some("district" | "county" | "municipality") => Class::DISTRICT,
        Some("city") => Class::CITY,
        Some("town") => Class::TOWN,
        Some("village") => Class::VILLAGE,
        Some("hamlet" | "isolated_dwelling" | "farm") => Class::HAMLET,
        Some("suburb" | "borough") => Class::SUBURB,
        Some("quarter" | "neighbourhood" | "city_block") => Class::NEIGHBOURHOOD,
        Some(
            "locality" | "island" | "islet" | "archipelago" | "square" | "allotments" | "region",
        ) => Class::LOCALITY,
        Some(_) => return None,
        None => {
            return if on(tags, "mountain_pass") || is(tags, "natural", &["saddle"]) {
                named(tags).then_some((
                    Class::MOUNTAIN_PASS,
                    if on(tags, "mountain_pass") {
                        "mountain_pass"
                    } else {
                        "natural"
                    },
                ))
            } else {
                is(tags, "natural", &["peak", "volcano"]).then_some((Class::PEAK, "natural"))
            };
        }
    };
    named(tags).then_some((class, "place"))
}

/// The organisation or point of interest an object stands for: one, the most
/// specific. Things that say nothing without a name need one.
pub fn poi(tags: &Tags) -> Option<Hit> {
    let named = named(tags);
    let by = |key, class| Some((class, key));
    let if_named = |key, class| named.then_some((class, key));

    // Transport first: a station with a cafe tag is still a station.
    match get(tags, "aeroway") {
        Some("aerodrome") => return if_named("aeroway", Class::AIRPORT),
        Some("terminal") => return if_named("aeroway", Class::POI_OTHER),
        _ => {}
    }
    match get(tags, "railway") {
        Some("station") if is(tags, "station", &["subway"]) || on(tags, "subway") => {
            return by("railway", Class::SUBWAY_STATION);
        }
        Some("station" | "halt") => return if_named("railway", Class::TRAIN_STATION),
        Some("tram_stop") => return by("railway", Class::BUS_STOP),
        _ => {}
    }
    match get(tags, "highway") {
        Some("bus_stop") => return by("highway", Class::BUS_STOP),
        Some("services" | "rest_area") if named => return by("highway", Class::POI_OTHER),
        _ => {}
    }

    if let Some(v) = get(tags, "amenity") {
        let hit = match v {
            "restaurant" | "fast_food" | "food_court" | "canteen" => by("amenity", Class::FOOD),
            "cafe" | "ice_cream" => by("amenity", Class::CAFE),
            "bar" | "pub" | "biergarten" | "nightclub" | "hookah_lounge" => {
                by("amenity", Class::BAR)
            }
            "marketplace" => by("amenity", Class::MARKET),
            "pharmacy" => by("amenity", Class::PHARMACY),
            "hospital" => by("amenity", Class::HOSPITAL),
            "clinic" | "doctors" | "dentist" => by("amenity", Class::CLINIC),
            "school" => by("amenity", Class::SCHOOL),
            "kindergarten" | "childcare" => by("amenity", Class::KINDERGARTEN),
            "university" | "college" => by("amenity", Class::UNIVERSITY),
            "library" => by("amenity", Class::LIBRARY),
            "bank" | "bureau_de_change" => by("amenity", Class::BANK),
            "atm" => by("amenity", Class::ATM),
            "post_office" => by("amenity", Class::POST),
            "townhall" | "courthouse" => by("amenity", Class::GOVERNMENT),
            "police" => by("amenity", Class::POLICE),
            "fire_station" => by("amenity", Class::FIRE_STATION),
            "embassy" => by("amenity", Class::EMBASSY),
            "theatre" | "arts_centre" => by("amenity", Class::THEATRE),
            "cinema" => by("amenity", Class::CINEMA),
            "place_of_worship" => by("amenity", worship(tags)),
            "fuel" => by("amenity", Class::FUEL),
            "charging_station" => by("amenity", Class::CHARGING),
            "parking" => by("amenity", Class::PARKING),
            "car_wash" | "vehicle_inspection" | "car_rental" => by("amenity", Class::CAR_SERVICE),
            "bus_station" => by("amenity", Class::BUS_STATION),
            "toilets" => by("amenity", Class::TOILETS),
            "drinking_water" | "water_point" => by("amenity", Class::DRINKING_WATER),
            "public_bath" => if_named("amenity", Class::SPORT),
            _ => None,
        };
        if hit.is_some() {
            return hit;
        }
    }
    if let Some(v) = get(tags, "shop").filter(|v| !matches!(*v, "no" | "vacant")) {
        return by(
            "shop",
            match v {
                "supermarket" | "hypermarket" | "wholesale" => Class::SUPERMARKET,
                "mall" | "department_store" => Class::MALL,
                "car_repair" | "tyres" | "car" | "car_parts" | "motorcycle_repair" => {
                    Class::CAR_SERVICE
                }
                "fuel" => Class::FUEL,
                "chemist" if is(tags, "dispensing", &["yes"]) => Class::PHARMACY,
                _ => Class::SHOP,
            },
        );
    }
    let hit = match get(tags, "tourism") {
        Some("hotel" | "motel" | "hostel" | "guest_house" | "apartment" | "chalet") => {
            by("tourism", Class::HOTEL)
        }
        Some("museum" | "gallery") => by("tourism", Class::MUSEUM),
        Some("viewpoint") => by("tourism", Class::VIEWPOINT),
        Some("attraction" | "zoo" | "theme_park" | "aquarium") => {
            if_named("tourism", Class::ATTRACTION)
        }
        Some("artwork") => if_named("tourism", Class::MONUMENT),
        Some("camp_site" | "caravan_site" | "wilderness_hut" | "alpine_hut") => {
            by("tourism", Class::CAMP)
        }
        _ => None,
    };
    if hit.is_some() {
        return hit;
    }
    let hit = match get(tags, "healthcare") {
        Some("hospital") => by("healthcare", Class::HOSPITAL),
        Some("pharmacy") => by("healthcare", Class::PHARMACY),
        Some(v) if v != "no" => by("healthcare", Class::CLINIC),
        _ => None,
    };
    if hit.is_some() {
        return hit;
    }
    let hit = match get(tags, "leisure") {
        Some("stadium") => if_named("leisure", Class::STADIUM),
        Some("park" | "garden" | "nature_reserve") => if_named("leisure", Class::PARK_POI),
        Some(
            "sports_centre" | "fitness_centre" | "sports_hall" | "ice_rink" | "water_park"
            | "golf_course" | "swimming_pool" | "sauna" | "horse_riding" | "bowling_alley",
        ) => if_named("leisure", Class::SPORT),
        Some("resort") => if_named("leisure", Class::HOTEL),
        _ => None,
    };
    if hit.is_some() {
        return hit;
    }
    let hit = match get(tags, "historic") {
        Some("memorial" | "monument" | "tomb" | "mausoleum") => {
            if_named("historic", Class::MONUMENT)
        }
        Some(v) if !matches!(v, "no" | "boundary_stone" | "yes") => {
            if_named("historic", Class::ATTRACTION)
        }
        _ => None,
    };
    if hit.is_some() {
        return hit;
    }
    let hit = match get(tags, "office") {
        Some("government" | "administrative") => if_named("office", Class::GOVERNMENT),
        Some("diplomatic") => if_named("office", Class::EMBASSY),
        Some(v) if v != "no" => if_named("office", Class::OFFICE),
        _ => None,
    };
    if hit.is_some() {
        return hit;
    }
    if is(tags, "public_transport", &["station"]) && on(tags, "bus") {
        return if_named("public_transport", Class::BUS_STATION);
    }
    if is(tags, "public_transport", &["platform"]) && (on(tags, "bus") || on(tags, "trolleybus")) {
        return if_named("public_transport", Class::BUS_STOP);
    }
    if on(tags, "craft") {
        return if_named("craft", Class::OFFICE);
    }
    if is(tags, "diplomatic", &["embassy", "consulate"]) {
        return if_named("diplomatic", Class::EMBASSY);
    }
    // The rest is worth a place in search when it has a name.
    if is(tags, "amenity", &NOT_POI) {
        return None;
    }
    if on(tags, "amenity") {
        return if_named("amenity", Class::POI_OTHER);
    }
    if is(
        tags,
        "natural",
        &["spring", "hot_spring", "geyser", "cave_entrance"],
    ) {
        return if_named("natural", Class::POI_OTHER);
    }
    if is(tags, "waterway", &["waterfall"]) {
        return if_named("waterway", Class::ATTRACTION);
    }
    if is(tags, "boundary", &["national_park", "protected_area"]) {
        return if_named("boundary", Class::PARK_POI);
    }
    if is(
        tags,
        "man_made",
        &[
            "works",
            "lighthouse",
            "observatory",
            "water_works",
            "wastewater_plant",
            "tower",
        ],
    ) {
        return if_named("man_made", Class::POI_OTHER);
    }
    if is(tags, "power", &["plant"]) {
        return if_named("power", Class::POI_OTHER);
    }
    None
}

/// Street furniture: not something people look for by name.
const NOT_POI: [&str; 10] = [
    "bench",
    "waste_basket",
    "waste_disposal",
    "parking_space",
    "parking_entrance",
    "vehicle_ramp",
    "recycling",
    "vending_machine",
    "bicycle_parking",
    "no",
];

fn worship(tags: &Tags) -> Class {
    match get(tags, "religion") {
        Some("muslim") => Class::MOSQUE,
        Some("christian") => Class::CHURCH,
        _ if is(tags, "building", &["mosque"]) => Class::MOSQUE,
        _ if is(tags, "building", &["church", "cathedral", "chapel"]) => Class::CHURCH,
        _ => Class::WORSHIP,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(tags: &Tags) -> Vec<Class> {
        let mut out = Vec::new();
        areas(tags, &mut out);
        out.iter().map(|h| h.0).collect()
    }

    #[test]
    fn areas_and_organisations() {
        let school = [("amenity", "school"), ("name", "№ 1")];
        assert_eq!(all(&school), [Class::EDUCATION]);
        assert_eq!(poi(&school), Some((Class::SCHOOL, "amenity")));
        let in_building = [("building", "yes"), ("amenity", "school")];
        assert_eq!(all(&in_building), [Class::BUILDING]);
        assert_eq!(
            all(&[("building", "no"), ("landuse", "forest")]),
            [Class::FOREST]
        );
        assert_eq!(
            all(&[("natural", "water"), ("place", "sea")]),
            [Class::OCEAN]
        );
        assert_eq!(
            all(&[("water", "river"), ("natural", "water")]),
            [Class::RIVER_AREA]
        );
        assert_eq!(poi(&[("amenity", "bench"), ("name", "x")]), None);
        assert_eq!(poi(&[("office", "company")]), None);
        assert_eq!(
            poi(&[("amenity", "place_of_worship"), ("religion", "muslim")]),
            Some((Class::MOSQUE, "amenity"))
        );
    }

    #[test]
    fn closed_roads_are_not_areas() {
        assert!(!closed_way_is_area(&[
            ("highway", "residential"),
            ("junction", "roundabout")
        ]));
        assert!(closed_way_is_area(&[
            ("highway", "pedestrian"),
            ("area", "yes")
        ]));
        assert!(!closed_way_is_area(&[("barrier", "fence")]));
        assert!(!closed_way_is_area(&[("natural", "coastline")]));
        assert!(closed_way_is_area(&[("natural", "wood")]));
    }

    #[test]
    fn borders_by_level() {
        let b = |l| border(&[("boundary", "administrative"), ("admin_level", l)]).map(|b| b.0.0);
        assert_eq!(b("2"), Some(Class::COUNTRY_BORDER));
        assert_eq!(b("4"), Some(Class::REGION_BORDER));
        assert_eq!(b("6"), Some(Class::DISTRICT_BORDER));
        assert_eq!((b("11"), b("x")), (None, None));
    }
}
