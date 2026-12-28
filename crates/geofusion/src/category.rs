//! Categories of other sources as our classes. `kind` uses the values of
//! OpenStreetMap tags: search, tiles and the interface know them.

use geocore::Class;

/// Category of Overture, class, `kind`. A category that is not listed takes
/// the meaning of the one above it in the hierarchy.
const OVERTURE: &[(&str, Class, &str)] = &[
    // Food
    ("food_and_drink", Class::FOOD, "amenity=restaurant"),
    ("restaurant", Class::FOOD, "amenity=restaurant"),
    ("casual_eatery", Class::FOOD, "amenity=fast_food"),
    ("fast_food_restaurant", Class::FOOD, "amenity=fast_food"),
    ("food_court", Class::FOOD, "amenity=food_court"),
    ("cafe", Class::CAFE, "amenity=cafe"),
    ("non_alcoholic_beverage_venue", Class::CAFE, "amenity=cafe"),
    ("bakery", Class::SHOP, "shop=bakery"),
    ("alcoholic_beverage_venue", Class::BAR, "amenity=bar"),
    ("brewery", Class::OFFICE, "craft=brewery"),
    ("winery", Class::OFFICE, "craft=winery"),
    ("distillery", Class::OFFICE, "craft=distillery"),
    // Shops
    ("shopping", Class::SHOP, "shop=yes"),
    ("shopping_mall", Class::MALL, "shop=mall"),
    ("department_store", Class::MALL, "shop=department_store"),
    ("market", Class::MARKET, "amenity=marketplace"),
    ("superstore", Class::SUPERMARKET, "shop=supermarket"),
    ("warehouse_club_store", Class::SUPERMARKET, "shop=wholesale"),
    ("grocery_store", Class::SUPERMARKET, "shop=supermarket"),
    ("convenience_store", Class::SHOP, "shop=convenience"),
    ("food_and_beverage_store", Class::SHOP, "shop=food"),
    ("fashion_and_apparel_store", Class::SHOP, "shop=clothes"),
    ("electronics_store", Class::SHOP, "shop=electronics"),
    (
        "hardware_home_and_garden_store",
        Class::SHOP,
        "shop=houseware",
    ),
    ("furniture_store", Class::SHOP, "shop=furniture"),
    ("flowers_and_gifts_store", Class::SHOP, "shop=gift"),
    ("florist", Class::SHOP, "shop=florist"),
    (
        "personal_care_and_beauty_store",
        Class::SHOP,
        "shop=cosmetics",
    ),
    ("sporting_goods_store", Class::SHOP, "shop=sports"),
    ("bookstore", Class::SHOP, "shop=books"),
    ("toys_and_games_store", Class::SHOP, "shop=toys"),
    ("animal_and_pet_store", Class::SHOP, "shop=pet"),
    (
        "pharmacy_and_drug_store",
        Class::PHARMACY,
        "amenity=pharmacy",
    ),
    ("vehicle_dealer", Class::CAR_SERVICE, "shop=car"),
    ("vehicle_parts_store", Class::CAR_SERVICE, "shop=car_parts"),
    // Services
    ("personal_or_beauty_service", Class::SHOP, "shop=beauty"),
    ("hair_salon", Class::SHOP, "shop=hairdresser"),
    ("barber", Class::SHOP, "shop=hairdresser"),
    ("wellness_service", Class::SHOP, "shop=massage"),
    ("veterinary_care", Class::POI_OTHER, "amenity=veterinary"),
    ("animal_or_pet_service", Class::SHOP, "shop=pet_grooming"),
    ("food_service", Class::OFFICE, "craft=caterer"),
    ("lifestyle_services", Class::OFFICE, "office=company"),
    ("services_and_business", Class::OFFICE, "office=company"),
    ("legal_service", Class::OFFICE, "office=lawyer"),
    ("real_estate_service", Class::OFFICE, "office=estate_agent"),
    ("bank_or_credit_union", Class::BANK, "amenity=bank"),
    ("currency_exchange", Class::BANK, "amenity=bureau_de_change"),
    ("atm", Class::ATM, "amenity=atm"),
    ("laundry_service", Class::SHOP, "shop=laundry"),
    ("printing_service", Class::SHOP, "shop=copyshop"),
    ("post_office", Class::POST, "amenity=post_office"),
    (
        "child_care_and_day_care",
        Class::KINDERGARTEN,
        "amenity=childcare",
    ),
    (
        "vehicle_rental_service",
        Class::CAR_SERVICE,
        "amenity=car_rental",
    ),
    // Travel
    ("travel_and_transportation", Class::OFFICE, "office=company"),
    ("travel_service", Class::OFFICE, "office=travel_agent"),
    ("vehicle_service", Class::CAR_SERVICE, "shop=car_repair"),
    ("car_wash", Class::CAR_SERVICE, "amenity=car_wash"),
    ("fueling_station", Class::FUEL, "amenity=fuel"),
    (
        "ev_charging_station",
        Class::CHARGING,
        "amenity=charging_station",
    ),
    ("parking", Class::PARKING, "amenity=parking"),
    ("airport", Class::AIRPORT, "aeroway=aerodrome"),
    ("train_station", Class::TRAIN_STATION, "railway=station"),
    ("bus_station", Class::BUS_STATION, "amenity=bus_station"),
    ("lodging", Class::HOTEL, "tourism=hotel"),
    ("hostel", Class::HOTEL, "tourism=hostel"),
    ("private_lodging", Class::HOTEL, "tourism=apartment"),
    ("bed_and_breakfast", Class::HOTEL, "tourism=guest_house"),
    ("campground", Class::CAMP, "tourism=camp_site"),
    // Health
    ("health_care", Class::CLINIC, "amenity=clinic"),
    ("hospital", Class::HOSPITAL, "amenity=hospital"),
    ("dental_clinic", Class::CLINIC, "amenity=dentist"),
    // Education and offices of the state
    ("education", Class::OFFICE, "office=educational_institution"),
    ("place_of_learning", Class::SCHOOL, "amenity=school"),
    ("specialty_school", Class::OFFICE, "amenity=training"),
    ("preschool", Class::KINDERGARTEN, "amenity=kindergarten"),
    (
        "college_university",
        Class::UNIVERSITY,
        "amenity=university",
    ),
    ("library", Class::LIBRARY, "amenity=library"),
    (
        "community_and_government",
        Class::OFFICE,
        "office=association",
    ),
    ("government_office", Class::GOVERNMENT, "office=government"),
    ("courthouse", Class::GOVERNMENT, "amenity=courthouse"),
    ("embassy", Class::EMBASSY, "office=diplomatic"),
    ("police_station", Class::POLICE, "amenity=police"),
    ("fire_station", Class::FIRE_STATION, "amenity=fire_station"),
    (
        "community_center",
        Class::POI_OTHER,
        "amenity=community_centre",
    ),
    // Culture and sport
    (
        "arts_and_entertainment",
        Class::ATTRACTION,
        "tourism=attraction",
    ),
    ("event_venue", Class::POI_OTHER, "amenity=events_venue"),
    ("nightlife_venue", Class::BAR, "amenity=nightclub"),
    ("music_venue", Class::POI_OTHER, "amenity=music_venue"),
    ("gaming_venue", Class::POI_OTHER, "leisure=amusement_arcade"),
    ("casino", Class::POI_OTHER, "amenity=casino"),
    ("museum", Class::MUSEUM, "tourism=museum"),
    ("art_gallery", Class::MUSEUM, "tourism=gallery"),
    ("theatre_venue", Class::THEATRE, "amenity=theatre"),
    ("movie_theater", Class::CINEMA, "amenity=cinema"),
    ("stadium_arena", Class::STADIUM, "leisure=stadium"),
    (
        "cultural_and_historic",
        Class::ATTRACTION,
        "tourism=attraction",
    ),
    ("monument", Class::MONUMENT, "historic=monument"),
    ("memorial_site", Class::MONUMENT, "historic=memorial"),
    ("sculpture_statue", Class::MONUMENT, "tourism=artwork"),
    (
        "place_of_worship",
        Class::WORSHIP,
        "amenity=place_of_worship",
    ),
    (
        "muslim_place_of_worship",
        Class::MOSQUE,
        "amenity=place_of_worship",
    ),
    (
        "christian_place_of_worship",
        Class::CHURCH,
        "amenity=place_of_worship",
    ),
    (
        "sports_and_recreation",
        Class::SPORT,
        "leisure=sports_centre",
    ),
    ("gym", Class::SPORT, "leisure=fitness_centre"),
    ("fitness_studio", Class::SPORT, "leisure=fitness_centre"),
    ("swimming_pool", Class::SPORT, "leisure=swimming_pool"),
    ("park", Class::PARK_POI, "leisure=park"),
    ("playground", Class::POI_OTHER, "leisure=playground"),
];

/// Lakes, rivers, mountains, streets: better taken from the map itself, and
/// here usually posts that somebody made there. A "historic site" is in most
/// cases a village.
const NOT_PLACES: &[&str] = &[
    "geographic_entities",
    "historic_site",
    "astrological_advising",
    "psychic_advising",
];

pub enum Meaning {
    Is(Class, &'static str),
    /// Not an organisation.
    NotAPlace,
    Unknown,
}

/// `path` leads from the general category to the particular one.
pub fn overture(path: &[String], basic: Option<&str>) -> Meaning {
    let all = || path.iter().rev().map(String::as_str).chain(basic);
    if all().any(|c| NOT_PLACES.contains(&c)) {
        return Meaning::NotAPlace;
    }
    all()
        .find_map(|c| OVERTURE.iter().find(|o| o.0 == c))
        .map_or(Meaning::Unknown, |o| Meaning::Is(o.1, o.2))
}

/// GeoNames feature classes: <https://www.geonames.org/export/codes.html>.
/// `None`: roads, historical units and what the map shows better itself.
pub fn geonames(class: char, code: &str, population: u64) -> Option<Class> {
    if code.ends_with('H') && matches!(class, 'A' | 'P' | 'R') {
        return None; // no longer exists
    }
    Some(match (class, code) {
        ('A', "ADM1") => Class::REGION,
        ('A', "ADM2") => Class::DISTRICT,
        ('A' | 'R' | 'U', _) => return None,
        ('P', "PPLX") => Class::NEIGHBOURHOOD,
        ('P', "PPLQ" | "PPLW") => Class::LOCALITY,
        ('P', "PPLC") => Class::CITY,
        ('P', _) => match population {
            100_000.. => Class::CITY,
            10_000.. => Class::TOWN,
            1.. => Class::VILLAGE,
            0 if code.starts_with("PPLA") => Class::VILLAGE,
            0 => Class::HAMLET,
        },
        ('T', "PK" | "MT" | "HLL" | "PKS") => Class::PEAK,
        ('T', "PASS") => Class::MOUNTAIN_PASS,
        ('S', "AIRP") => Class::AIRPORT,
        ('S', "RSTN" | "RSTP") => Class::TRAIN_STATION,
        ('S', "HTL") => Class::HOTEL,
        ('S', "MUS") => Class::MUSEUM,
        ('S', "MSQE") => Class::MOSQUE,
        ('S', "CH") => Class::CHURCH,
        ('S', "HSP") => Class::HOSPITAL,
        ('S', "UNIV") => Class::UNIVERSITY,
        ('S', "MNMT") => Class::MONUMENT,
        ('L', "PRK") => Class::PARK_POI,
        _ => Class::LOCALITY,
    })
}

/// Do two classes speak of the same kind of place? 1 for the same class,
/// 0 when they cannot be one object.
pub fn alike(a: Class, b: Class) -> f32 {
    const GROUPS: &[&[Class]] = &[
        &[Class::FOOD, Class::CAFE, Class::BAR, Class::HOTEL],
        &[
            Class::SHOP,
            Class::SUPERMARKET,
            Class::MALL,
            Class::MARKET,
            Class::PHARMACY,
        ],
        &[Class::HOSPITAL, Class::CLINIC, Class::PHARMACY],
        &[
            Class::SCHOOL,
            Class::KINDERGARTEN,
            Class::UNIVERSITY,
            Class::LIBRARY,
        ],
        &[
            Class::GOVERNMENT,
            Class::POLICE,
            Class::EMBASSY,
            Class::POST,
        ],
        &[Class::HOTEL, Class::CAMP],
        &[
            Class::ATTRACTION,
            Class::MUSEUM,
            Class::MONUMENT,
            Class::VIEWPOINT,
            Class::THEATRE,
            Class::CINEMA,
            Class::STADIUM,
            Class::SPORT,
            Class::PARK_POI,
        ],
        &[
            Class::MOSQUE,
            Class::CHURCH,
            Class::WORSHIP,
            Class::ATTRACTION,
        ],
        &[Class::FUEL, Class::CHARGING, Class::CAR_SERVICE],
        &[
            Class::BUS_STATION,
            Class::TRAIN_STATION,
            Class::SUBWAY_STATION,
        ],
    ];
    // A cash machine carries the name of its bank, a stop that of whatever it
    // stands at; neither is that place.
    const ALONE: &[Class] = &[Class::ATM, Class::BUS_STOP, Class::PARKING, Class::TOILETS];
    // Say little: anything may be entered as an office or a building.
    const VAGUE: &[Class] = &[Class::OFFICE, Class::POI_OTHER, Class::BUILDING];
    // «Boss, Dostyk Plaza» is a shop in the mall.
    const HOSTS: &[Class] = &[Class::MALL, Class::MARKET];
    if a == b {
        1.0
    } else if HOSTS.contains(&a) != HOSTS.contains(&b) {
        0.6
    } else if ALONE.contains(&a) || ALONE.contains(&b) {
        0.0
    } else if GROUPS.iter().any(|g| g.contains(&a) && g.contains(&b)) {
        0.8
    } else if VAGUE.contains(&a) || VAGUE.contains(&b) {
        0.6
    } else {
        0.2
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_known_category_decides() {
        let path = |s: &str| s.split('>').map(str::to_owned).collect::<Vec<_>>();
        let class = |s: &str| match overture(&path(s), None) {
            Meaning::Is(c, _) => Some(c),
            _ => None,
        };
        let sushi = "food_and_drink>restaurant>asian_restaurant>sushi_restaurant";
        assert_eq!(class(sushi), Some(Class::FOOD));
        assert_eq!(
            class("education>place_of_learning>school>preschool"),
            Some(Class::KINDERGARTEN)
        );
        assert_eq!(class("something_new"), None);
        let lake = path("geographic_entities>water_feature>lake");
        assert!(matches!(overture(&lake, None), Meaning::NotAPlace));
        assert!(matches!(
            overture(&[], Some("atm")),
            Meaning::Is(Class::ATM, _)
        ));
    }

    #[test]
    fn the_table_is_sound() {
        for (i, (name, class, kind)) in OVERTURE.iter().enumerate() {
            assert!(OVERTURE[..i].iter().all(|o| o.0 != *name), "{name} twice");
            assert_eq!(class.layer(), Some(geocore::Layer::Poi));
            assert!(kind.contains('='));
        }
    }

    #[test]
    fn a_cash_machine_is_not_its_bank() {
        assert_eq!(alike(Class::ATM, Class::BANK), 0.0);
        assert_eq!(alike(Class::CAFE, Class::FOOD), 0.8);
        assert_eq!(alike(Class::SHOP, Class::SCHOOL), 0.2);
    }
}
