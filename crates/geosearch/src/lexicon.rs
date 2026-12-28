//! Categories: what people call kinds of places in three languages.
//!
//! The index stores category numbers as terms, so words here may change
//! without a rebuild. Numbers are part of the file format: only add.

use crate::text::{self, distance};
use geocore::{Attrs, Class};

pub struct Category {
    pub id: u16,
    /// Shown for unnamed objects: kk, ru, en.
    pub label: [&'static str; 3],
    /// Phrases separated by `|`; the label is always included.
    words: &'static str,
    classes: &'static [Class],
    /// Values of the `kind` attribute.
    kinds: &'static [&'static str],
    cuisines: &'static [&'static str],
}

macro_rules! categories {
    ($($id:literal, $kk:literal, $ru:literal, $en:literal, $words:literal, [$($c:ident)*], [$($k:literal)*], [$($q:literal)*];)*) => {
        pub const CATEGORIES: &[Category] = &[$(Category {
            id: $id, label: [$kk, $ru, $en], words: $words,
            classes: &[$(Class::$c),*], kinds: &[$($k),*], cuisines: &[$($q),*],
        }),*];
    };
}

categories! {
    1, "Дәріхана", "Аптека", "Pharmacy", "аптеки|дарихана|drugstore|chemist|pharmacies", [PHARMACY], [], [];
    2, "Кафе", "Кафе", "Cafe", "кофейня|кофейни|кофе|кофехана|coffee|coffee shop|cafes", [CAFE], [], ["coffee_shop"];
    3, "Мейрамхана", "Ресторан", "Restaurant", "рестораны|restaurants|асхана|столовая|еда|поесть|тамақ|food|тамақтану", [FOOD], [], [];
    4, "Бар", "Бар", "Bar", "бары|паб|pub|bars|пивная|nightclub", [BAR], [], [];
    5, "Фастфуд", "Фастфуд", "Fast food", "фаст фуд|fastfood|донер|doner|шаурма|бургер|бургеры|burger", [], ["amenity=fast_food"], ["burger" "kebab" "doner" "shawarma"];
    6, "Пицца", "Пиццерия", "Pizza", "пицца|pizzeria", [], [], ["pizza"];
    7, "Суши", "Суши", "Sushi", "роллы|sushi bar|японская кухня", [], [], ["sushi" "japanese"];
    10, "Дүкен", "Магазин", "Shop", "магазины|дукен|дүкендер|store|shops|shopping", [SHOP SUPERMARKET], [], [];
    11, "Супермаркет", "Супермаркет", "Supermarket", "супермаркеты|продукты|азық түлік|продуктовый магазин|grocery|supermarkets|гипермаркет", [SUPERMARKET], ["shop=convenience"], [];
    12, "Сауда орталығы", "Торговый центр", "Shopping mall", "тц|трц|торговые центры|сауда ойын сауық орталығы|mall|shopping center|shopping centre|молл", [MALL], [], [];
    13, "Базар", "Рынок", "Market", "базар|рынки|bazaar|markets", [MARKET], [], [];
    14, "Наубайхана", "Пекарня", "Bakery", "хлеб|нан|булочная|bakeries", [], ["shop=bakery"], [];
    15, "Гүлдер", "Цветы", "Flowers", "цветочный магазин|гүл дүкені|florist|flower shop|букет", [], ["shop=florist"], [];
    16, "Сұлулық салоны", "Салон красоты", "Beauty salon", "салоны красоты|beauty|маникюр", [], ["shop=beauty"], [];
    17, "Шаштараз", "Парикмахерская", "Hairdresser", "барбершоп|barbershop|barber|стрижка|haircut", [], ["shop=hairdresser"], [];
    18, "Киім", "Одежда", "Clothes", "магазин одежды|киім дүкені|clothing", [], ["shop=clothes"], [];
    19, "Электроника", "Электроника", "Electronics", "техника|бытовая техника", [], ["shop=electronics" "shop=mobile_phone" "shop=computer"], [];
    20, "Аурухана", "Больница", "Hospital", "больницы|госпиталь|hospitals|роддом|перзентхана", [HOSPITAL], [], [];
    21, "Емхана", "Поликлиника", "Clinic", "клиника|клиники|поликлиники|емханалар|врач|дәрігер|doctor|clinics|медцентр", [CLINIC], [], [];
    22, "Стоматология", "Стоматология", "Dentist", "зубной|тіс дәрігері|dental", [], ["amenity=dentist" "healthcare=dentist"], [];
    23, "Ветеринарлық клиника", "Ветеринарная клиника", "Veterinary", "ветеринар|ветклиника|vet", [], ["amenity=veterinary"], [];
    30, "Мектеп", "Школа", "School", "школы|мектептер|schools|гимназия|лицей", [SCHOOL], [], [];
    31, "Балабақша", "Детский сад", "Kindergarten", "садик|детские сады|балабакша|бала бақша|nursery", [KINDERGARTEN], [], [];
    32, "Университет", "Университет", "University", "вуз|институт|колледж|universities|college", [UNIVERSITY], [], [];
    33, "Кітапхана", "Библиотека", "Library", "библиотеки|китапхана", [LIBRARY], [], [];
    40, "Банк", "Банк", "Bank", "банки|банктер|banks", [BANK], [], [];
    41, "Банкомат", "Банкомат", "ATM", "банкоматы|банкоматтар|cash machine|снять деньги", [ATM], [], [];
    42, "Пошта", "Почта", "Post office", "казпочта|қазпошта|post|почтовое отделение", [POST], [], [];
    43, "Валюта айырбастау", "Обмен валюты", "Currency exchange", "обменник|обменный пункт|айырбас|exchange", [], ["amenity=bureau_de_change"], [];
    50, "Мемлекеттік мекеме", "Госучреждение", "Government", "акимат|әкімдік|әкімшілік", [GOVERNMENT], [], [];
    51, "Полиция", "Полиция", "Police", "полицейский участок|police station|опорный пункт", [POLICE], [], [];
    52, "Өрт сөндіру бөлімі", "Пожарная часть", "Fire station", "пожарная|пожарные", [FIRE_STATION], [], [];
    53, "Елшілік", "Посольство", "Embassy", "консульство|посольства|consulate|консулдық", [EMBASSY], [], [];
    54, "Кеңсе", "Офис", "Office", "офисы|offices", [OFFICE], [], [];
    60, "Қонақүй", "Гостиница", "Hotel", "отель|отели|гостиницы|қонақ үй|конак уй|хостел|hostel|hotels|мотель|ночлег", [HOTEL], [], [];
    61, "Көрікті жер", "Достопримечательность", "Attraction", "достопримечательности|көрікті жерлер|sights|attractions|что посмотреть", [ATTRACTION], [], [];
    62, "Мұражай", "Музей", "Museum", "музеи|мұражайлар|муражай|museums", [MUSEUM], [], [];
    63, "Ескерткіш", "Памятник", "Monument", "памятники|монумент|ескерткіштер|memorial|statue", [MONUMENT], [], [];
    64, "Шолу алаңы", "Смотровая площадка", "Viewpoint", "обзорная площадка", [VIEWPOINT], [], [];
    65, "Театр", "Театр", "Theatre", "театры|theater", [THEATRE], [], [];
    66, "Кинотеатр", "Кинотеатр", "Cinema", "кино|кинотеатры|movie theater|cinemas", [CINEMA], [], [];
    67, "Стадион", "Стадион", "Stadium", "стадионы", [STADIUM], [], [];
    68, "Спорт", "Спорт", "Sport", "фитнес|спортзал|тренажерный зал|gym|fitness|спорт зал|бассейн|жүзу бассейні|swimming pool", [SPORT], [], [];
    69, "Саябақ", "Парк", "Park", "парки|саябақтар|сквер|parks", [PARK_POI PARK], [], [];
    70, "Мешіт", "Мечеть", "Mosque", "мечети|мешит|мешіттер|mosques", [MOSQUE], [], [];
    71, "Шіркеу", "Церковь", "Church", "храм|собор|церкви|cathedral|churches", [CHURCH], [], [];
    72, "Ғибадатхана", "Храм", "Place of worship", "синагога|synagogue|temple", [WORSHIP], [], [];
    80, "Жанармай бекеті", "АЗС", "Gas station", "заправка|заправки|азс|агзс|бензин|жанармай|жқс|жжм|petrol station|petrol|fuel|filling station|автозаправка", [FUEL], [], [];
    81, "Электр зарядтау станциясы", "Зарядная станция", "Charging station", "зарядка|электрозаправка|ev charging|зарядтау", [CHARGING], [], [];
    82, "Автотұрақ", "Парковка", "Parking", "паркинг|автостоянка|стоянка|тұрақ|car park", [PARKING], [], [];
    83, "Автосервис", "Автосервис", "Car service", "сто|шиномонтаж|автомастерская|car repair|вулканизация", [CAR_SERVICE], ["shop=car_repair" "shop=tyres"], [];
    84, "Автожуу", "Автомойка", "Car wash", "мойка|автокөлік жуу|көлік жуу", [], ["amenity=car_wash"], [];
    90, "Аялдама", "Остановка", "Bus stop", "остановки|автобусная остановка|аялдамалар", [BUS_STOP], [], [];
    91, "Автовокзал", "Автовокзал", "Bus station", "автостанция|автобекет|автовокзалы", [BUS_STATION], [], [];
    92, "Теміржол вокзалы", "Железнодорожный вокзал", "Train station", "вокзал|жд вокзал|ж д вокзал|станция|railway station|вокзалы|темір жол вокзалы|駅|站|역", [TRAIN_STATION], [], [];
    93, "Метро", "Метро", "Subway", "станция метро|метро бекеті|metro|metro station|subway station", [SUBWAY_STATION], [], [];
    94, "Әуежай", "Аэропорт", "Airport", "аэропорты|әуежайлар|ауежай|airports", [AIRPORT], [], [];
    100, "Дәретхана", "Туалет", "Toilets", "туалеты|wc|toilet|restroom|әжетхана", [TOILETS], [], [];
    101, "Ауыз су", "Питьевая вода", "Drinking water", "вода|су|water", [DRINKING_WATER], [], [];
    102, "Кемпинг", "Кемпинг", "Camping", "база отдыха|демалыс базасы|camp|campsite", [CAMP], [], [];
    103, "Қону орны", "Место посадки", "Landing site", "қону орындары|места посадок|landing sites", [LANDING_SITE], [], [];
}

/// Former names of renamed towns that people still use and that the source
/// often lacks. The key is the content of the present name.
const FORMER: &[(&str, &[&str])] = &[
    (
        "astan",
        &[
            "Целиноград",
            "Акмола",
            "Ақмола",
            "Нур-Султан",
            "Нұр-Сұлтан",
            "Nur-Sultan",
        ],
    ),
    ("almati", &["Алма-Ата", "Alma-Ata", "Верный"]),
    ("wimkent", &["Чимкент", "Chimkent"]),
    ("semei", &["Семипалатинск", "Semipalatinsk"]),
    ("konaev", &["Капчагай", "Қапшағай", "Kapchagay"]),
    ("taraz", &["Джамбул", "Жамбыл", "Аулие-Ата"]),
    ("atirau", &["Гурьев", "Guryev"]),
    ("aktau", &["Шевченко"]),
    ("aktobe", &["Актюбинск"]),
    ("oskemen", &["Усть-Каменогорск", "Ust-Kamenogorsk"]),
    ("oral", &["Уральск", "Uralsk"]),
    ("kiziljar", &["Петропавловск", "Petropavlovsk"]),
    ("kostanai", &["Кустанай"]),
    ("kizilord", &["Кзыл-Орда"]),
    ("jezkazgan", &["Джезказган"]),
    ("taldikorgan", &["Талды-Курган"]),
];

pub fn former_names(content: &str) -> &'static [&'static str] {
    FORMER.iter().find(|f| f.0 == content).map_or(&[], |f| f.1)
}

/// Term under which objects of a category are indexed; '#' cannot occur in a
/// word key.
pub fn term(id: u16) -> String {
    format!("#{id}")
}

impl Category {
    fn covers(&self, class: Class, attrs: &Attrs) -> bool {
        self.classes.contains(&class)
            || attrs.get("kind").is_some_and(|k| self.kinds.contains(&k))
            || (!self.cuisines.is_empty()
                && attrs
                    .get("cuisine")
                    .is_some_and(|c| c.split(';').any(|c| self.cuisines.contains(&c.trim()))))
    }
}

pub fn categories_of<'a>(
    class: Class,
    attrs: &'a Attrs,
) -> impl Iterator<Item = &'static Category> + 'a {
    CATEGORIES.iter().filter(move |c| c.covers(class, attrs))
}

/// The category name shown when an object has no name of its own.
pub fn label(class: Class, lang: usize) -> Option<&'static str> {
    CATEGORIES
        .iter()
        .find(|c| c.classes.contains(&class))
        .map(|c| c.label[lang.min(2)])
}

struct Phrase {
    category: u16,
    keys: Vec<String>,
}

fn phrases() -> &'static [Phrase] {
    use std::sync::LazyLock;
    static P: LazyLock<Vec<Phrase>> = LazyLock::new(|| {
        CATEGORIES
            .iter()
            .flat_map(|c| {
                c.words.split('|').chain(c.label).map(|w| Phrase {
                    category: c.id,
                    keys: text::tokenize(w).into_iter().map(|t| t.key).collect(),
                })
            })
            .collect()
    });
    &P
}

/// Categories meant by the words starting at `keys[0]`: `(category, words
/// used, quality 0..=1)`. `open` marks that the very last word is unfinished.
pub fn find(keys: &[&str], open: bool) -> Vec<(u16, usize, f32)> {
    let mut out: Vec<(u16, usize, f32)> = Vec::new();
    for p in phrases() {
        let n = p.keys.len();
        if n == 0 || n > keys.len() {
            continue;
        }
        let mut quality = 1.0f32;
        for (i, (want, got)) in p.keys.iter().zip(keys).enumerate() {
            let unfinished = open && i + 1 == keys.len();
            quality *= if want == got {
                1.0
            } else if unfinished && got.len() >= 3 && want.starts_with(got) {
                0.5 + 0.45 * got.len() as f32 / want.len() as f32
            } else if want.len() >= 6
                && got.len() >= 5
                && want.as_bytes()[0] == got.as_bytes()[0]
                && distance(want.as_bytes(), got.as_bytes(), 1).is_some()
            {
                0.75
            } else {
                0.0
            };
        }
        if quality > 0.0 {
            match out.iter_mut().find(|o| o.0 == p.category && o.1 == n) {
                Some(o) => o.2 = o.2.max(quality),
                None => out.push((p.category, n, quality)),
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn best(q: &str) -> Option<u16> {
        let t = text::tokenize(q);
        let k: Vec<_> = t.iter().map(|t| t.key.as_str()).collect();
        find(&k, true)
            .into_iter()
            .max_by(|a, b| (a.1, a.2).partial_cmp(&(b.1, b.2)).unwrap())
            .map(|b| b.0)
    }

    #[test]
    fn categories_in_three_languages() {
        for (q, id) in [
            ("аптека", 1),
            ("дәріхана", 1),
            ("дарихана", 1),
            ("pharmacy", 1),
            ("аптка", 0),
            ("апте", 1),
            ("поликлинника", 21),
            ("детский сад", 31),
            ("балабақша", 31),
            ("coffee", 2),
            ("заправка", 80),
            ("абая", 0),
        ] {
            assert_eq!(best(q).unwrap_or(0), id, "{q}");
        }
    }

    #[test]
    fn former_names_are_keyed_by_present_ones() {
        for n in [
            "Астана",
            "Алматы",
            "Шымкент",
            "Семей",
            "Қонаев",
            "Тараз",
            "Атырау",
            "Ақтау",
            "Ақтөбе",
            "Өскемен",
            "Орал",
            "Қызылжар",
            "Қостанай",
            "Қызылорда",
            "Жезқазған",
            "Талдықорған",
        ] {
            assert!(!former_names(&text::analyze(n).content()).is_empty(), "{n}");
        }
        assert!(former_names("abai").is_empty());
    }

    #[test]
    fn ids_are_unique_and_every_shown_class_has_a_label() {
        assert!(CATEGORIES.windows(2).all(|w| w[0].id < w[1].id));
        for c in geocore::schema::CLASSES {
            if c.layer == geocore::Layer::Poi && c.class != Class::POI_OTHER {
                assert!(label(c.class, 0).is_some(), "{}", c.name);
            }
        }
    }
}
