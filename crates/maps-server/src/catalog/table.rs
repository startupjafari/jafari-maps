//! The layers made of the objects of the map: which classes and kinds each
//! one shows. A kind is the tag that decided the class, `amenity=dentist`.

use geocore::Class;

/// Kazakh, Russian, English.
pub type Names3 = [&'static str; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Geometry {
    Point,
    Line,
    Area,
}

pub struct CategoryDef {
    pub id: &'static str,
    pub names: Names3,
    /// Without kinds: whatever of the class no other rule names.
    pub rules: &'static [(Class, &'static [&'static str])],
}

pub struct LayerDef {
    pub id: &'static str,
    pub group: &'static str,
    pub names: Names3,
    pub color: &'static str,
    /// Name of a lucide icon.
    pub icon: &'static str,
    pub min_zoom: u8,
    pub geometry: Geometry,
    /// From this zoom lines and areas are drawn as they are.
    pub shape_zoom: u8,
    pub categories: &'static [CategoryDef],
}

#[rustfmt::skip]
pub const GROUPS: &[(&str, Names3)] = &[
    ("services", ["Қызметтер", "Услуги и учреждения", "Services"]),
    ("transport", ["Көлік", "Транспорт", "Transport"]),
    ("leisure", ["Демалыс және туризм", "Отдых и туризм", "Leisure and travel"]),
    ("nature", ["Табиғат", "Природа", "Nature"]),
    ("live", ["Бақылаулар мен болжамдар", "Наблюдения и прогнозы", "Observations and forecasts"]),
    ("other", ["Басқа", "Другое", "Other"]),
];

type Rules = &'static [(Class, &'static [&'static str])];

const fn cat(id: &'static str, names: Names3, rules: Rules) -> CategoryDef {
    CategoryDef { id, names, rules }
}

/// A layer of points; [`LayerDef::shapes`] changes that.
const fn layer(
    id: &'static str,
    group: &'static str,
    names: Names3,
    color: &'static str,
    icon: &'static str,
    min_zoom: u8,
    categories: &'static [CategoryDef],
) -> LayerDef {
    LayerDef {
        id,
        group,
        names,
        color,
        icon,
        min_zoom,
        geometry: Geometry::Point,
        shape_zoom: 0,
        categories,
    }
}

impl LayerDef {
    const fn shapes(mut self, geometry: Geometry, zoom: u8) -> Self {
        self.geometry = geometry;
        self.shape_zoom = zoom;
        self
    }
}

type C = Class;

#[rustfmt::skip]
pub const LAYERS: &[LayerDef] = &[
    layer("education", "services", ["Білім беру", "Образование", "Education"], "#3B82F6", "graduation-cap", 0, &[
        cat("school", ["Мектептер", "Школы", "Schools"], &[(C::SCHOOL, &[])]),
        cat("kindergarten", ["Балабақшалар", "Детские сады", "Kindergartens"], &[(C::KINDERGARTEN, &[])]),
        cat("university", ["Университеттер", "Университеты", "Universities"], &[(C::UNIVERSITY, &[])]),
        cat("college", ["Колледждер", "Колледжи", "Colleges"], &[(C::UNIVERSITY, &["amenity=college"])]),
        cat("courses", ["Курстар мен оқу орталықтары", "Курсы и учебные центры", "Courses and training"], &[
            (C::OFFICE, &["office=educational_institution", "amenity=training"]),
            (C::POI_OTHER, &["amenity=language_school", "amenity=music_school", "amenity=driving_school", "amenity=training"]),
        ]),
    ]),
    layer("health", "services", ["Денсаулық сақтау", "Здравоохранение", "Healthcare"], "#EF4444", "hospital", 0, &[
        cat("hospital", ["Ауруханалар", "Больницы", "Hospitals"], &[(C::HOSPITAL, &[])]),
        cat("clinic", ["Емханалар мен клиникалар", "Поликлиники и клиники", "Clinics"], &[(C::CLINIC, &[])]),
        cat("doctors", ["Дәрігер кабинеттері", "Врачебные кабинеты", "Doctors"], &[(C::CLINIC, &["amenity=doctors"])]),
        cat("dentist", ["Стоматология", "Стоматологии", "Dentists"], &[(C::CLINIC, &["amenity=dentist"])]),
        cat("laboratory", ["Зертханалар", "Лаборатории", "Laboratories"], &[(C::CLINIC, &["healthcare=laboratory"])]),
        cat("veterinary", ["Ветеринарлық клиникалар", "Ветеринарные клиники", "Veterinary clinics"], &[(C::POI_OTHER, &["amenity=veterinary"])]),
    ]),
    layer("government", "services", ["Мемлекеттік мекемелер", "Государственные учреждения", "Government"], "#6366F1", "landmark", 0, &[
        cat("agency", ["Мемлекеттік органдар", "Государственные органы", "Government offices"], &[(C::GOVERNMENT, &[])]),
        cat("townhall", ["Әкімдіктер", "Акиматы", "Town halls"], &[(C::GOVERNMENT, &["amenity=townhall"])]),
        cat("court", ["Соттар", "Суды", "Courts"], &[(C::GOVERNMENT, &["amenity=courthouse"])]),
        cat("embassy", ["Елшіліктер мен консулдықтар", "Посольства и консульства", "Embassies and consulates"], &[(C::EMBASSY, &[])]),
        cat("border", ["Шекара және кеден", "Граница и таможня", "Border and customs"], &[(C::POI_OTHER, &["amenity=border_control", "amenity=customs"])]),
    ]),
    layer("finance", "services", ["Банктер мен банкоматтар", "Банки и банкоматы", "Banks and ATMs"], "#0D9488", "banknote", 0, &[
        cat("bank", ["Банктер", "Банки", "Banks"], &[(C::BANK, &[])]),
        cat("atm", ["Банкоматтар", "Банкоматы", "ATMs"], &[(C::ATM, &[])]),
        cat("exchange", ["Валюта айырбастау", "Обмен валюты", "Currency exchange"], &[(C::BANK, &["amenity=bureau_de_change"])]),
        cat("payment_terminal", ["Төлем терминалдары", "Платёжные терминалы", "Payment terminals"], &[(C::POI_OTHER, &["amenity=payment_terminal"])]),
    ]),
    layer("pharmacies", "services", ["Дәріханалар", "Аптеки", "Pharmacies"], "#16A34A", "pill", 0, &[
        cat("pharmacy", ["Дәріханалар", "Аптеки", "Pharmacies"], &[(C::PHARMACY, &[])]),
    ]),
    layer("shops", "services", ["Дүкендер мен сауда орталықтары", "Магазины и торговые центры", "Shops and malls"], "#DB2777", "shopping-cart", 0, &[
        cat("mall", ["Сауда орталықтары", "Торговые центры", "Shopping malls"], &[(C::MALL, &[])]),
        cat("supermarket", ["Супермаркеттер", "Супермаркеты", "Supermarkets"], &[(C::SUPERMARKET, &[])]),
        cat("market", ["Базарлар", "Рынки", "Markets"], &[(C::MARKET, &[])]),
        cat("convenience", ["Азық-түлік дүкендері", "Продукты у дома", "Convenience stores"], &[(C::SHOP, &["shop=convenience", "shop=kiosk", "shop=general"])]),
        cat("specialty_food", ["Нан, ет, көкөніс, сусын", "Хлеб, мясо, овощи, напитки", "Specialty food"], &[(C::SHOP, &[
            "shop=bakery", "shop=butcher", "shop=confectionery", "shop=pastry", "shop=greengrocer", "shop=farm", "shop=food",
            "shop=dairy", "shop=seafood", "shop=alcohol", "shop=wine", "shop=beverages", "shop=coffee", "shop=tea",
        ])]),
        cat("clothes", ["Киім және аяқ киім", "Одежда и обувь", "Clothes and shoes"], &[(C::SHOP, &["shop=clothes", "shop=shoes", "shop=fabric"])]),
        cat("electronics", ["Электроника", "Электроника и связь", "Electronics"], &[(C::SHOP, &[
            "shop=electronics", "shop=computer", "shop=mobile_phone", "shop=hifi", "shop=appliance", "shop=video_games",
        ])]),
        cat("home", ["Үй және құрылыс", "Дом и ремонт", "Home and building"], &[(C::SHOP, &[
            "shop=doityourself", "shop=hardware", "shop=furniture", "shop=houseware", "shop=trade", "shop=electrical", "shop=bed",
            "shop=curtain", "shop=interior_decoration", "shop=doors", "shop=kitchen", "shop=tiles", "shop=bathroom_furnishing",
            "shop=carpet", "shop=paint",
        ])]),
        cat("beauty", ["Сұлулық және шаштараз", "Красота и парикмахерские", "Beauty and hair"], &[(C::SHOP, &[
            "shop=beauty", "shop=hairdresser", "shop=cosmetics", "shop=massage", "shop=perfumery",
        ])]),
        cat("gifts", ["Гүлдер мен сыйлықтар", "Цветы и подарки", "Flowers and gifts"], &[(C::SHOP, &["shop=florist", "shop=gift"])]),
        cat("children", ["Балалар тауарлары", "Детские товары", "For children"], &[(C::SHOP, &["shop=toys", "shop=baby_goods"])]),
        cat("pickup", ["Тапсырыс беру орындары", "Пункты выдачи заказов", "Pick-up points"], &[
            (C::SHOP, &["shop=outpost"]),
            (C::POI_OTHER, &["amenity=parcel_locker"]),
        ]),
        cat("pawnbroker", ["Ломбардтар мен қарыздар", "Ломбарды и займы", "Pawnbrokers and loans"], &[(C::SHOP, &["shop=pawnbroker", "shop=money_lender"])]),
        cat("other_shop", ["Басқа дүкендер", "Другие магазины", "Other shops"], &[(C::SHOP, &[])]),
    ]),
    layer("food", "services", ["Мейрамханалар мен кафелер", "Рестораны и кафе", "Restaurants and cafes"], "#EA580C", "utensils", 0, &[
        cat("restaurant", ["Мейрамханалар", "Рестораны", "Restaurants"], &[(C::FOOD, &[])]),
        cat("cafe", ["Кафелер", "Кафе", "Cafes"], &[(C::CAFE, &[])]),
        cat("fast_food", ["Фастфуд", "Фастфуд", "Fast food"], &[(C::FOOD, &["amenity=fast_food"])]),
        cat("bar", ["Барлар мен пабтар", "Бары и пабы", "Bars and pubs"], &[(C::BAR, &[])]),
        cat("nightclub", ["Түнгі клубтар", "Ночные клубы", "Nightclubs"], &[(C::BAR, &["amenity=nightclub"])]),
    ]),
    layer("city", "services", ["Қалалық инфрақұрылым", "Городская инфраструктура", "City infrastructure"], "#64748B", "building-2", 0, &[
        cat("post", ["Пошта", "Почта", "Post offices"], &[(C::POST, &[])]),
        cat("police", ["Полиция", "Полиция", "Police"], &[(C::POLICE, &[])]),
        cat("fire_station", ["Өрт сөндіру бөлімдері", "Пожарные части", "Fire stations"], &[(C::FIRE_STATION, &[])]),
        cat("library", ["Кітапханалар", "Библиотеки", "Libraries"], &[(C::LIBRARY, &[])]),
        cat("community", ["Мәдениет үйлері мен әлеуметтік орталықтар", "Дома культуры и социальные центры", "Community and social centres"], &[
            (C::POI_OTHER, &["amenity=community_centre", "amenity=social_facility"]),
        ]),
        cat("worship", ["Мешіттер мен ғибадатханалар", "Мечети и храмы", "Places of worship"], &[(C::MOSQUE, &[]), (C::CHURCH, &[]), (C::WORSHIP, &[])]),
        cat("toilets", ["Дәретханалар", "Туалеты", "Toilets"], &[(C::TOILETS, &[])]),
        cat("drinking_water", ["Ауыз су", "Питьевая вода", "Drinking water"], &[(C::DRINKING_WATER, &[])]),
        cat("cemetery", ["Зираттар", "Кладбища", "Cemeteries"], &[(C::CEMETERY, &[]), (C::POI_OTHER, &["amenity=grave_yard"])]),
    ]),
    layer("fuel", "transport", ["ЖҚС және автосервис", "АЗС и СТО", "Fuel and car service"], "#CA8A04", "fuel", 0, &[
        cat("fuel_station", ["Жанармай құю станциялары", "АЗС", "Fuel stations"], &[(C::FUEL, &[])]),
        cat("car_repair", ["Автосервистер", "СТО и автосервисы", "Car repair"], &[(C::CAR_SERVICE, &["shop=car_repair", "shop=motorcycle_repair"])]),
        cat("tyres", ["Шина жөндеу", "Шиномонтаж", "Tyres"], &[(C::CAR_SERVICE, &["shop=tyres"])]),
        cat("car_wash", ["Автожуу орындары", "Автомойки", "Car washes"], &[(C::CAR_SERVICE, &["amenity=car_wash"])]),
        cat("car_parts", ["Автобөлшектер", "Автозапчасти", "Car parts"], &[(C::CAR_SERVICE, &["shop=car_parts"])]),
        cat("car_dealer", ["Автосалондар", "Автосалоны", "Car dealers"], &[(C::CAR_SERVICE, &["shop=car"])]),
        cat("car_other", ["Автокөлікті жалға алу және техбайқау", "Прокат и техосмотр", "Car rental and inspection"], &[(C::CAR_SERVICE, &[])]),
    ]),
    layer("charging", "transport", ["Зарядтау станциялары", "Зарядные станции", "Charging stations"], "#65A30D", "plug-zap", 0, &[
        cat("charging_station", ["Зарядтау станциялары", "Зарядные станции", "Charging stations"], &[(C::CHARGING, &[])]),
    ]),
    layer("parking", "transport", ["Автотұрақтар", "Парковки", "Parking"], "#2563EB", "square-parking", 8, &[
        cat("car_park", ["Автотұрақтар", "Парковки", "Car parks"], &[(C::PARKING, &[])]),
    ]),
    layer("transit", "transport", ["Қоғамдық көлік", "Общественный транспорт", "Public transport"], "#0891B2", "bus-front", 8, &[
        cat("bus_stop", ["Автобус аялдамалары", "Автобусные остановки", "Bus stops"], &[(C::BUS_STOP, &[])]),
        cat("tram_stop", ["Трамвай аялдамалары", "Трамвайные остановки", "Tram stops"], &[(C::BUS_STOP, &["railway=tram_stop"])]),
        cat("bus_station", ["Автовокзалдар", "Автовокзалы и автостанции", "Bus stations"], &[(C::BUS_STATION, &[])]),
        cat("subway_station", ["Метро станциялары", "Станции метро", "Subway stations"], &[(C::SUBWAY_STATION, &[])]),
        cat("taxi", ["Такси тұрақтары", "Стоянки такси", "Taxi ranks"], &[(C::POI_OTHER, &["amenity=taxi"])]),
        cat("bicycle_rental", ["Велосипед жалдау", "Прокат велосипедов", "Bicycle rental"], &[(C::POI_OTHER, &["amenity=bicycle_rental"])]),
    ]),
    layer("stations", "transport", ["Теміржол станциялары мен әуежайлар", "Ж/д станции и аэропорты", "Railway stations and airports"], "#7C3AED", "train-front", 0, &[
        cat("railway_station", ["Теміржол станциялары", "Железнодорожные станции", "Railway stations"], &[(C::TRAIN_STATION, &[])]),
        cat("railway_halt", ["Аялдама пункттері", "Остановочные пункты", "Railway halts"], &[(C::TRAIN_STATION, &["railway=halt"])]),
        cat("airport", ["Әуежайлар мен әуеайлақтар", "Аэропорты и аэродромы", "Airports and airfields"], &[(C::AIRPORT, &[])]),
        cat("terminal", ["Әуежай терминалдары", "Терминалы аэропортов", "Airport terminals"], &[(C::POI_OTHER, &["aeroway=terminal"])]),
    ]),
    layer("roadworks", "transport", ["Жол жөндеу және салу", "Ремонт и строительство дорог", "Road works"], "#D97706", "construction", 5, &[
        cat("road_construction", ["Салынып жатқан жолдар", "Строящиеся дороги", "Roads under construction"], &[(C::ROAD_CONSTRUCTION, &[])]),
    ]).shapes(Geometry::Line, 9),
    layer("hotels", "leisure", ["Қонақүйлер", "Гостиницы", "Hotels"], "#9333EA", "bed-double", 0, &[
        cat("hotel", ["Қонақүйлер", "Гостиницы", "Hotels"], &[(C::HOTEL, &[])]),
        cat("hostel", ["Хостелдер", "Хостелы", "Hostels"], &[(C::HOTEL, &["tourism=hostel"])]),
        cat("guest_house", ["Қонақ үйлері мен пәтерлер", "Гостевые дома и апартаменты", "Guest houses and apartments"], &[
            (C::HOTEL, &["tourism=guest_house", "tourism=chalet", "tourism=apartment"]),
        ]),
        cat("motel", ["Мотельдер", "Мотели", "Motels"], &[(C::HOTEL, &["tourism=motel"])]),
        cat("resort", ["Демалыс базалары", "Базы отдыха", "Resorts"], &[(C::HOTEL, &["leisure=resort"])]),
        cat("camp", ["Кемпингтер мен баспаналар", "Кемпинги и приюты", "Camps and huts"], &[(C::CAMP, &[])]),
    ]),
    layer("sport", "leisure", ["Спорт", "Спорт", "Sport"], "#059669", "dumbbell", 0, &[
        cat("stadium", ["Стадиондар", "Стадионы", "Stadiums"], &[(C::STADIUM, &[]), (C::PITCH, &["leisure=stadium"])]),
        cat("sports_centre", ["Спорт кешендері", "Спортивные комплексы", "Sports centres"], &[(C::SPORT, &[])]),
        cat("fitness", ["Фитнес", "Фитнес", "Fitness"], &[(C::SPORT, &["leisure=fitness_centre"])]),
        cat("swimming", ["Бассейндер мен аквапарктер", "Бассейны и аквапарки", "Swimming pools and water parks"], &[
            (C::SPORT, &["leisure=swimming_pool", "leisure=water_park"]),
        ]),
        cat("sauna", ["Моншалар мен сауналар", "Бани и сауны", "Baths and saunas"], &[(C::SPORT, &["leisure=sauna", "amenity=public_bath"])]),
        cat("pitch", ["Спорт алаңдары", "Спортивные площадки", "Sports pitches"], &[(C::PITCH, &["leisure=pitch", "leisure=track"])]),
    ]),
    layer("tourism", "leisure", ["Туристік орындар", "Туристические объекты", "Tourist attractions"], "#C026D3", "camera", 0, &[
        cat("attraction", ["Көрікті жерлер", "Достопримечательности", "Attractions"], &[(C::ATTRACTION, &[])]),
        cat("historic", ["Тарихи орындар", "Исторические места", "Historic sites"], &[(C::ATTRACTION, &[
            "historic=ruins", "historic=mound", "historic=archaeological_site", "historic=castle", "historic=fort",
            "historic=building", "historic=city_gate",
        ])]),
        cat("museum", ["Мұражайлар мен галереялар", "Музеи и галереи", "Museums and galleries"], &[(C::MUSEUM, &[])]),
        cat("monument", ["Ескерткіштер", "Памятники и мемориалы", "Monuments and memorials"], &[(C::MONUMENT, &[])]),
        cat("artwork", ["Өнер нысандары", "Арт-объекты", "Artworks"], &[(C::MONUMENT, &["tourism=artwork"])]),
        cat("viewpoint", ["Шолу алаңдары", "Смотровые площадки", "Viewpoints"], &[(C::VIEWPOINT, &[])]),
        cat("theatre", ["Театрлар мен кинотеатрлар", "Театры и кинотеатры", "Theatres and cinemas"], &[(C::THEATRE, &[]), (C::CINEMA, &[])]),
        cat("amusement", ["Ойын-сауық және хайуанаттар саябақтары", "Парки развлечений и зоопарки", "Theme parks and zoos"], &[
            (C::ATTRACTION, &["tourism=theme_park", "tourism=zoo", "tourism=aquarium"]),
            (C::PARK, &["tourism=theme_park", "tourism=zoo"]),
        ]),
        cat("natural_sight", ["Бұлақтар, сарқырамалар, үңгірлер", "Родники, водопады, пещеры", "Springs, waterfalls, caves"], &[
            (C::ATTRACTION, &["waterway=waterfall"]),
            (C::POI_OTHER, &["natural=spring", "natural=hot_spring", "natural=geyser", "natural=cave_entrance"]),
        ]),
    ]),
    layer("parks", "leisure", ["Саябақтар мен демалыс аймақтары", "Парки и зоны отдыха", "Parks and recreation"], "#4D9A2A", "trees", 0, &[
        cat("park", ["Саябақтар", "Парки", "Parks"], &[(C::PARK, &["leisure=park", "leisure=dog_park"]), (C::PARK_POI, &[])]),
        cat("garden", ["Бақтар", "Сады", "Gardens"], &[(C::GARDEN, &["leisure=garden"]), (C::PARK_POI, &["leisure=garden"])]),
        cat("nature_reserve", ["Қорықтар мен ұлттық парктер", "Заповедники и нацпарки", "Reserves and national parks"], &[
            (C::NATURE_RESERVE, &[]),
            (C::PARK_POI, &["leisure=nature_reserve", "boundary=protected_area", "boundary=national_park"]),
        ]),
        cat("playground", ["Балалар алаңдары", "Детские площадки", "Playgrounds"], &[(C::PITCH, &["leisure=playground"])]),
        cat("beach", ["Жағажайлар", "Пляжи", "Beaches"], &[(C::SAND, &["natural=beach"])]),
    ]).shapes(Geometry::Area, 10),
    layer("water", "nature", ["Өзендер мен көлдер", "Реки и озёра", "Rivers and lakes"], "#0EA5E9", "waves", 4, &[
        cat("lake", ["Көлдер мен тоғандар", "Озёра и пруды", "Lakes and ponds"], &[(C::LAKE, &[])]),
        cat("river", ["Өзендер", "Реки", "Rivers"], &[(C::RIVER, &[]), (C::RIVER_AREA, &[])]),
        cat("reservoir", ["Су қоймалары", "Водохранилища", "Reservoirs"], &[(C::RESERVOIR, &[])]),
        cat("canal", ["Каналдар", "Каналы", "Canals"], &[(C::CANAL, &[])]),
        cat("stream", ["Бұлақтар мен жылғалар", "Ручьи", "Streams"], &[(C::STREAM, &[])]),
        cat("glacier", ["Мұздықтар", "Ледники", "Glaciers"], &[(C::GLACIER, &[])]),
    ]).shapes(Geometry::Area, 8),
    layer("forest", "nature", ["Ормандар", "Леса", "Forests"], "#15803D", "tree-pine", 4, &[
        cat("wood", ["Ормандар", "Леса", "Forests"], &[(C::FOREST, &[])]),
    ]).shapes(Geometry::Area, 9),
];

/// Whether layers can be made of this class. Buildings, roads and addresses
/// are many and say nothing as marks.
pub fn indexed(c: Class) -> bool {
    use geocore::Layer;
    match c.layer() {
        Some(Layer::Poi | Layer::Place) => true,
        Some(Layer::Land) => !matches!(c, Class::LAND | Class::RESIDENTIAL),
        Some(Layer::Water) => !matches!(c, Class::OCEAN | Class::POOL),
        Some(Layer::Waterway) => c != Class::DITCH,
        _ => matches!(c, Class::ROAD_CONSTRUCTION | Class::AERODROME),
    }
}

/// Whether some layer draws the shapes of this class.
pub fn drawn(c: Class) -> bool {
    let mut layers = LAYERS.iter().filter(|l| l.geometry != Geometry::Point);
    layers.any(|l| {
        let mut rules = l.categories.iter().flat_map(|c| c.rules);
        rules.any(|r| r.0 == c)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn the_table_is_consistent() {
        let (mut layers, mut categories, mut colors) =
            (HashSet::new(), HashSet::new(), HashSet::new());
        let mut rules = HashSet::new();
        for l in LAYERS {
            assert!(layers.insert(l.id), "{} twice", l.id);
            assert!(colors.insert(l.color), "{} twice", l.color);
            assert!(GROUPS.iter().any(|g| g.0 == l.group), "{}", l.group);
            assert!(!l.icon.is_empty() && l.categories.len() < 250);
            for c in l.categories {
                assert!(categories.insert(c.id), "{} twice", c.id);
                assert!(c.names.iter().all(|n| !n.is_empty()));
                for (class, kinds) in c.rules {
                    assert!(indexed(*class), "{class:?} of {}", c.id);
                    // One object belongs to one category.
                    if kinds.is_empty() {
                        assert!(rules.insert((*class, "")), "{class:?} twice");
                    }
                    for k in *kinds {
                        assert!(rules.insert((*class, *k)), "{class:?} {k} twice");
                    }
                }
            }
        }
    }
}
