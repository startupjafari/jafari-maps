//! Feature classes. The numbers are part of the file formats: never reuse or
//! renumber one, only add. `min_zoom` is the first zoom where a class may show.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Layer {
    /// Land cover and land use polygons.
    Land = 1,
    /// Water polygons.
    Water = 2,
    /// Rivers and canals as lines.
    Waterway = 3,
    Building = 4,
    Road = 5,
    Rail = 6,
    Aeroway = 7,
    Boundary = 8,
    /// Settlements, regions and countries as label points.
    Place = 9,
    /// Organisations and points of interest (points).
    Poi = 10,
    /// Address points: search only, not drawn as features except house numbers.
    Address = 11,
}

impl Layer {
    pub const ALL: [Self; 11] = [
        Self::Land,
        Self::Water,
        Self::Waterway,
        Self::Building,
        Self::Road,
        Self::Rail,
        Self::Aeroway,
        Self::Boundary,
        Self::Place,
        Self::Poi,
        Self::Address,
    ];

    pub fn from_u8(v: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|l| *l as u8 == v)
    }
}

/// A class number from the table below. Unknown numbers (from a newer file)
/// survive reading and writing; [`Class::info`] is `None` for them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Class(pub u16);

#[derive(Debug, PartialEq, Eq)]
pub struct ClassInfo {
    pub class: Class,
    pub name: &'static str,
    pub layer: Layer,
    pub min_zoom: u8,
}

macro_rules! classes {
    ($($(#[$doc:meta])* $konst:ident = $num:literal, $name:literal, $layer:ident, $zoom:literal;)*) => {
        impl Class { $($(#[$doc])* pub const $konst: Class = Class($num);)* }
        /// Every class, ordered by number.
        pub const CLASSES: &[ClassInfo] = &[$(ClassInfo {
            class: Class($num), name: $name, layer: Layer::$layer, min_zoom: $zoom,
        }),*];
    };
}

classes! {
    LAND = 100, "land", Land, 0;
    FOREST = 101, "forest", Land, 6;
    GRASS = 102, "grass", Land, 9;
    SCRUB = 103, "scrub", Land, 9;
    FARMLAND = 104, "farmland", Land, 8;
    WETLAND = 105, "wetland", Land, 8;
    SAND = 106, "sand", Land, 7;
    ROCK = 107, "rock", Land, 9;
    GLACIER = 108, "glacier", Land, 6;
    PARK = 110, "park", Land, 10;
    NATURE_RESERVE = 111, "nature_reserve", Land, 7;
    GARDEN = 112, "garden", Land, 13;
    PITCH = 113, "pitch", Land, 13;
    CEMETERY = 114, "cemetery", Land, 12;
    RESIDENTIAL = 120, "residential", Land, 8;
    COMMERCIAL = 121, "commercial", Land, 11;
    INDUSTRIAL = 122, "industrial", Land, 10;
    MILITARY = 123, "military", Land, 10;
    EDUCATION = 124, "education", Land, 12;
    HOSPITAL_AREA = 125, "hospital_area", Land, 12;
    PARKING_AREA = 126, "parking_area", Land, 14;
    PEDESTRIAN_AREA = 127, "pedestrian_area", Land, 13;

    OCEAN = 200, "ocean", Water, 0;
    LAKE = 201, "lake", Water, 4;
    RIVER_AREA = 202, "river_area", Water, 7;
    RESERVOIR = 203, "reservoir", Water, 5;
    POOL = 204, "pool", Water, 15;

    RIVER = 300, "river", Waterway, 6;
    CANAL = 301, "canal", Waterway, 9;
    STREAM = 302, "stream", Waterway, 12;
    DITCH = 303, "ditch", Waterway, 14;
    DAM = 304, "dam", Waterway, 13;

    BUILDING = 400, "building", Building, 13;
    BUILDING_PART = 401, "building_part", Building, 14;

    MOTORWAY = 500, "motorway", Road, 4;
    TRUNK = 501, "trunk", Road, 5;
    PRIMARY = 502, "primary", Road, 7;
    SECONDARY = 503, "secondary", Road, 8;
    TERTIARY = 504, "tertiary", Road, 10;
    UNCLASSIFIED = 505, "unclassified", Road, 11;
    RESIDENTIAL_ROAD = 506, "residential_road", Road, 12;
    LIVING_STREET = 507, "living_street", Road, 12;
    SERVICE = 508, "service", Road, 13;
    TRACK = 509, "track", Road, 12;
    PEDESTRIAN = 510, "pedestrian", Road, 13;
    FOOTWAY = 511, "footway", Road, 14;
    CYCLEWAY = 512, "cycleway", Road, 13;
    PATH = 513, "path", Road, 13;
    STEPS = 514, "steps", Road, 14;
    MOTORWAY_LINK = 520, "motorway_link", Road, 9;
    TRUNK_LINK = 521, "trunk_link", Road, 9;
    PRIMARY_LINK = 522, "primary_link", Road, 10;
    SECONDARY_LINK = 523, "secondary_link", Road, 11;
    TERTIARY_LINK = 524, "tertiary_link", Road, 12;
    ROAD_CONSTRUCTION = 530, "road_construction", Road, 12;
    FERRY = 531, "ferry", Road, 8;

    RAILWAY = 600, "railway", Rail, 7;
    RAILWAY_YARD = 601, "railway_yard", Rail, 13;
    SUBWAY = 602, "subway", Rail, 12;
    TRAM = 603, "tram", Rail, 13;
    LIGHT_RAIL = 604, "light_rail", Rail, 12;
    AERIALWAY = 605, "aerialway", Rail, 13;

    RUNWAY = 700, "runway", Aeroway, 10;
    TAXIWAY = 701, "taxiway", Aeroway, 12;
    APRON = 702, "apron", Aeroway, 12;
    AERODROME = 703, "aerodrome", Aeroway, 10;

    COUNTRY_BORDER = 800, "country_border", Boundary, 0;
    REGION_BORDER = 801, "region_border", Boundary, 4;
    DISTRICT_BORDER = 802, "district_border", Boundary, 9;

    COUNTRY = 900, "country", Place, 1;
    REGION = 901, "region", Place, 4;
    DISTRICT = 902, "district", Place, 9;
    CITY = 903, "city", Place, 4;
    TOWN = 904, "town", Place, 7;
    VILLAGE = 905, "village", Place, 10;
    HAMLET = 906, "hamlet", Place, 12;
    SUBURB = 907, "suburb", Place, 11;
    NEIGHBOURHOOD = 908, "neighbourhood", Place, 13;
    LOCALITY = 909, "locality", Place, 14;
    PEAK = 920, "peak", Place, 10;
    MOUNTAIN_PASS = 921, "mountain_pass", Place, 12;

    FOOD = 1000, "food", Poi, 15;
    CAFE = 1001, "cafe", Poi, 15;
    BAR = 1002, "bar", Poi, 16;
    SHOP = 1010, "shop", Poi, 16;
    SUPERMARKET = 1011, "supermarket", Poi, 15;
    MALL = 1012, "mall", Poi, 13;
    MARKET = 1013, "market", Poi, 14;
    PHARMACY = 1020, "pharmacy", Poi, 15;
    HOSPITAL = 1021, "hospital", Poi, 13;
    CLINIC = 1022, "clinic", Poi, 15;
    SCHOOL = 1030, "school", Poi, 14;
    KINDERGARTEN = 1031, "kindergarten", Poi, 15;
    UNIVERSITY = 1032, "university", Poi, 13;
    LIBRARY = 1033, "library", Poi, 15;
    BANK = 1040, "bank", Poi, 15;
    ATM = 1041, "atm", Poi, 17;
    POST = 1042, "post", Poi, 15;
    GOVERNMENT = 1050, "government", Poi, 14;
    POLICE = 1051, "police", Poi, 14;
    FIRE_STATION = 1052, "fire_station", Poi, 14;
    EMBASSY = 1053, "embassy", Poi, 15;
    OFFICE = 1054, "office", Poi, 16;
    HOTEL = 1060, "hotel", Poi, 15;
    ATTRACTION = 1061, "attraction", Poi, 13;
    MUSEUM = 1062, "museum", Poi, 14;
    MONUMENT = 1063, "monument", Poi, 15;
    VIEWPOINT = 1064, "viewpoint", Poi, 14;
    THEATRE = 1065, "theatre", Poi, 14;
    CINEMA = 1066, "cinema", Poi, 14;
    STADIUM = 1067, "stadium", Poi, 13;
    SPORT = 1068, "sport", Poi, 15;
    PARK_POI = 1069, "park_poi", Poi, 13;
    MOSQUE = 1070, "mosque", Poi, 14;
    CHURCH = 1071, "church", Poi, 14;
    WORSHIP = 1072, "worship", Poi, 14;
    FUEL = 1080, "fuel", Poi, 13;
    CHARGING = 1081, "charging", Poi, 14;
    PARKING = 1082, "parking", Poi, 15;
    CAR_SERVICE = 1083, "car_service", Poi, 16;
    BUS_STOP = 1090, "bus_stop", Poi, 16;
    BUS_STATION = 1091, "bus_station", Poi, 13;
    TRAIN_STATION = 1092, "train_station", Poi, 11;
    SUBWAY_STATION = 1093, "subway_station", Poi, 12;
    AIRPORT = 1094, "airport", Poi, 9;
    TOILETS = 1100, "toilets", Poi, 16;
    DRINKING_WATER = 1101, "drinking_water", Poi, 16;
    CAMP = 1102, "camp", Poi, 14;
    POI_OTHER = 1199, "poi_other", Poi, 17;

    HOUSE_NUMBER = 1200, "house_number", Address, 17;

    // Names of other bodies, by the types of the IAU gazetteer. When a name
    // appears depends on its diameter; the zoom is that of the largest.
    CRATER = 1300, "crater", Place, 0;
    MARE = 1301, "mare", Place, 0;
    MONS = 1302, "mons", Place, 0;
    VALLIS = 1303, "vallis", Place, 0;
    RIMA = 1304, "rima", Place, 0;
    RUPES = 1305, "rupes", Place, 0;
    LACUS = 1306, "lacus", Place, 0;
    SINUS = 1307, "sinus", Place, 0;
    PALUS = 1308, "palus", Place, 0;
    OCEANUS = 1309, "oceanus", Place, 0;
    PLANITIA = 1310, "planitia", Place, 0;
    DORSUM = 1311, "dorsum", Place, 0;
    CATENA = 1312, "catena", Place, 0;
    PROMONTORIUM = 1313, "promontorium", Place, 0;
    /// Any other type; its code is in the attribute `kind`.
    PLANET_FEATURE = 1320, "planet_feature", Place, 0;
    LANDING_SITE = 1330, "landing_site", Poi, 1;
    ROVER_TRACK = 1331, "rover_track", Road, 9;
}

impl Class {
    /// A named landform of another body: its label depends on the diameter.
    pub fn is_landform(self) -> bool {
        (Self::CRATER..=Self::PLANET_FEATURE).contains(&self)
    }

    pub fn info(self) -> Option<&'static ClassInfo> {
        let i = CLASSES.binary_search_by_key(&self, |c| c.class).ok()?;
        Some(&CLASSES[i])
    }

    pub fn by_name(name: &str) -> Option<Self> {
        CLASSES.iter().find(|c| c.name == name).map(|c| c.class)
    }

    pub fn layer(self) -> Option<Layer> {
        self.info().map(|i| i.layer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_sorted_and_names_are_unique() {
        assert!(CLASSES.windows(2).all(|w| w[0].class < w[1].class));
        for c in CLASSES {
            assert_eq!(Class::by_name(c.name), Some(c.class), "{}", c.name);
            assert_eq!(c.class.info(), Some(c));
        }
        assert_eq!(Class(9999).info(), None);
        for c in CLASSES {
            let landform = (1300..1330).contains(&c.class.0);
            assert_eq!(c.class.is_landform(), landform, "{}", c.name);
        }
    }
}
