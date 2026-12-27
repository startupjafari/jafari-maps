//! Reads short requests without the model: the kinds a message from another
//! program or a chat has. Whatever is not understood is told so.

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Topic {
    Weather,
    Quakes,
    Fires,
    /// Everything that may threaten a place.
    Danger,
    Route,
    Distance,
    Height,
    Place,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Wish {
    pub topic: Topic,
    pub places: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Kk,
    Ru,
    En,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Self::Kk => "kk",
            Self::Ru => "ru",
            Self::En => "en",
        }
    }
    pub fn from_code(s: &str) -> Option<Self> {
        [Self::Kk, Self::Ru, Self::En]
            .into_iter()
            .find(|l| l.code() == s)
    }
    /// Letters that only Kazakh has, or words of it without them.
    pub fn of(text: &str) -> Self {
        let low = text.to_lowercase();
        let words = ["ауа", "райы", "маршрут"];
        if low.chars().any(|c| "әғқңөұүһі".contains(c)) || low.contains(&words[..2].join(" "))
        {
            Self::Kk
        } else if low.chars().any(|c| ('а'..='я').contains(&c) || c == 'ё') {
            Self::Ru
        } else {
            Self::En
        }
    }
}

/// Beginnings of words that name a topic.
const TOPICS: [(Topic, &[&str]); 7] = [
    (
        Topic::Weather,
        &["погод", "прогноз", "weather", "forecast", "ауа", "райы"],
    ),
    (
        Topic::Quakes,
        &["землетряс", "сілкін", "earthquake", "quake", "жер"],
    ),
    (Topic::Fires, &["пожар", "өрт", "fire", "wildfire"]),
    (
        Topic::Danger,
        &[
            "безопас",
            "опасн",
            "угроз",
            "safe",
            "danger",
            "threat",
            "қауіп",
        ],
    ),
    (
        Topic::Route,
        &[
            "маршрут",
            "доехать",
            "ехать",
            "дорог",
            "route",
            "drive",
            "жол",
            "бағыт",
        ],
    ),
    (
        Topic::Distance,
        &["расстояни", "distance", "far", "қашықт", "арасы"],
    ),
    (
        Topic::Height,
        &["высот", "height", "elevation", "altitude", "биікт"],
    ),
];

/// Say nothing of what is asked. In lower case.
const EMPTY: &str = " покажи показать найди где находится какая какой какое какие какова сколько \
    сейчас сегодня завтра рядом возле около вблизи в во на над по ли там есть были было что с со за \
    последние сутки день часа уровнем моря ближайшие построй проложи как доехать мне можно \
    пожалуйста лети the a an what what's is are was in on at near around of show me find where \
    now today tomorrow there any how high long please by last day above sea level fly \
    көрсет көрсетші тап қандай қандайы қазір бүгін ертең жақын жақында жанында маңында маңындағы бар ма ме \
    ба бе қайда неше қанша туралы ";
const FROM: [&str; 5] = ["от", "из", "from", "between", "между"];
const TO: [&str; 7] = ["до", "в", "к", "to", "и", "and", "на"];
const FROM_KK: [&str; 6] = ["дан", "ден", "тан", "тен", "нан", "нен"];
const TO_KK: [&str; 4] = ["ға", "ге", "қа", "ке"];

fn without<'a>(word: &'a str, endings: &[&str]) -> Option<&'a str> {
    let cut = |e: &&str| word.strip_suffix(*e).filter(|w| w.chars().count() > 2);
    endings.iter().find_map(cut)
}

/// `None`: there is neither a topic nor a place.
pub fn read(text: &str, lang: Lang) -> Option<Wish> {
    let words: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || ",;:!?\"«»()".contains(c))
        .map(|w| {
            // "-33.5" is a number.
            let w = w.trim_end_matches(|c: char| ".-–—".contains(c));
            let bare = w.trim_start_matches(|c: char| ".-–—".contains(c));
            let number = bare.starts_with(|c: char| c.is_ascii_digit());
            if number && w.starts_with('-') {
                w
            } else {
                bare
            }
        })
        .filter(|w| !w.is_empty())
        .collect();
    let topic_of = |low: &str| {
        let of = |t: &&(Topic, &[&str])| t.1.iter().any(|b| low.starts_with(b));
        TOPICS.iter().find(of).map(|t| t.0)
    };
    let topic = words.iter().find_map(|w| topic_of(&w.to_lowercase()));
    // "Earthquakes near Almaty": the later words must not change it.
    let two = matches!(topic, Some(Topic::Route | Topic::Distance));
    let mut places = [Vec::new(), Vec::new()];
    let (mut now, mut backwards) = (0, false);
    for w in words {
        let low = w.to_lowercase();
        // A name begins with a capital letter: "Огненная Земля" is no fire.
        let named = w.chars().next().is_some_and(char::is_uppercase);
        if topic_of(&low).is_some() && (!named || places[now].is_empty()) {
            continue;
        }
        if two {
            if FROM.contains(&low.as_str()) {
                // "How far is Almaty from Astana".
                backwards = !places[0].is_empty();
                now = usize::from(backwards);
                continue;
            }
            if TO.contains(&low.as_str()) {
                now = usize::from(!places[0].is_empty());
                continue;
            }
            if lang == Lang::Kk {
                if low == "дейін" || low == "пен" || low == "мен" {
                    now = 1;
                    continue;
                }
                if let Some(cut) = without(w, &FROM_KK) {
                    places[0].push(cut.to_owned());
                    now = 1;
                    continue;
                }
                if now == 1
                    && let Some(cut) = without(w, &TO_KK)
                {
                    places[1].push(cut.to_owned());
                    continue;
                }
            }
        }
        if !EMPTY.contains(&format!(" {low} ")) {
            places[now].push(w.to_owned());
        }
    }
    if backwards {
        places.reverse();
    }
    let places: Vec<String> = places
        .into_iter()
        .map(|p| p.join(" "))
        .filter(|p| p.chars().count() > 1)
        .collect();
    (!places.is_empty()).then(|| Wish {
        topic: topic.unwrap_or(Topic::Place),
        places,
    })
}

/// How the place may be called on the map: "в Астане", "Алматыда". As it was
/// said comes first.
pub fn forms(place: &str, lang: Lang) -> Vec<String> {
    let mut out = vec![place.to_owned()];
    let (head, last) = match place.rsplit_once(' ') {
        Some((h, l)) => (format!("{h} "), l),
        None => (String::new(), place),
    };
    let mut add = |stem: &str, end: &str| {
        let form = format!("{head}{stem}{end}");
        if stem.chars().count() > 1 && !out.contains(&form) {
            out.push(form);
        }
    };
    if lang == Lang::Kk {
        for e in [
            "ндағы",
            "ндегі",
            "дағы",
            "дегі",
            "тағы",
            "тегі",
            "да",
            "де",
            "та",
            "те",
            "ның",
            "нің",
            "дың",
            "дің",
            "тың",
            "тің",
            "ға",
            "ге",
            "қа",
            "ке",
        ] {
            if let Some(stem) = last.strip_suffix(e) {
                add(stem, "");
            }
        }
    } else if lang == Lang::Ru {
        for (end, back) in [
            ("ом", &[""][..]),
            ("ой", &["а", "ая"]),
            ("е", &["а", "", "ь", "я", "о"]),
            ("и", &["ь", "я", "а"]),
            ("ы", &["а"]),
            ("у", &["а", ""]),
            ("ю", &["я", "ь"]),
            ("а", &[""]),
            ("я", &["ь", "й"]),
        ] {
            if let Some(stem) = last.strip_suffix(end) {
                for b in back {
                    add(stem, b);
                }
            }
        }
    }
    out.truncate(6);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_requests_are_read_in_three_languages() {
        let is = |text: &str, topic, places: &[&str]| {
            let lang = Lang::of(text);
            let want = Wish {
                topic,
                places: places.iter().map(|p| (*p).to_owned()).collect(),
            };
            assert_eq!(read(text, lang), Some(want), "{text}");
        };
        is("Погода в Астане", Topic::Weather, &["Астане"]);
        is("weather in New York today", Topic::Weather, &["New York"]);
        is("Алматыдағы ауа райы", Topic::Weather, &["Алматыдағы"]);
        is("землетрясения рядом с Алматы", Topic::Quakes, &["Алматы"]);
        is("Есть ли пожары около Семея?", Topic::Fires, &["Семея"]);
        is(
            "маршрут от Алматы до Шымкента",
            Topic::Route,
            &["Алматы", "Шымкента"],
        );
        is(
            "сколько ехать из Алматы в Тараз",
            Topic::Route,
            &["Алматы", "Тараз"],
        );
        is(
            "distance between Paris and Lyon",
            Topic::Distance,
            &["Paris", "Lyon"],
        );
        is(
            "Алматыдан Астанаға дейін қашықтық",
            Topic::Distance,
            &["Алматы", "Астана"],
        );
        is(
            "how far is Almaty from Astana",
            Topic::Distance,
            &["Astana", "Almaty"],
        );
        is(
            "Алматы мен Астана арасы қанша",
            Topic::Distance,
            &["Алматы", "Астана"],
        );
        is("высота Хан-Тенгри", Topic::Height, &["Хан-Тенгри"]);
        is("погода в -33.5, 70.25", Topic::Weather, &["-33.5 70.25"]);
        is("где находится Байконур", Topic::Place, &["Байконур"]);
        assert_eq!(read("что там сейчас?", Lang::Ru), None);
        assert_eq!(read("погода", Lang::Ru), None);
    }

    #[test]
    fn a_declined_name_has_its_first_form() {
        let has = |p: &str, l, want: &str| {
            let f = forms(p, l);
            assert!(f.iter().any(|x| x == want), "{p}: {f:?}");
            assert_eq!(f[0], p);
        };
        has("Астане", Lang::Ru, "Астана");
        has("Шымкента", Lang::Ru, "Шымкент");
        has("Семея", Lang::Ru, "Семей");
        has("Казани", Lang::Ru, "Казань");
        has("Алматыдағы", Lang::Kk, "Алматы");
        assert_eq!(forms("Paris", Lang::En), ["Paris"]);
    }
}
