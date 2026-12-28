//! Instructions in Kazakh, Russian and English.
//!
//! Kazakh and English keep street names as they are. Russian ones are
//! declined, but only words known to be generic ("улица") and adjectives next
//! to them: proper names cannot be declined reliably.

use crate::route::{Maneuver, Modifier};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    Kk,
    #[default]
    Ru,
    En,
}

/// What a manoeuvre is besides its name in the answer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Plain,
    /// The road parts in two, and none of them turns.
    Fork,
    /// From land to a ferry.
    Ferry,
}

pub struct Phrase<'a> {
    pub maneuver: Maneuver,
    pub modifier: Option<Modifier>,
    pub exit: Option<u32>,
    pub name: &'a str,
    pub reference: &'a str,
    /// Bearing after the manoeuvre, degrees.
    pub bearing: f64,
    /// The end of the whole route rather than an intermediate point.
    pub last: bool,
    pub kind: Kind,
}

#[derive(Clone, Copy, PartialEq)]
enum Case {
    Accusative,
    Dative,
}

/// Generic words: nominative, accusative, dative, feminine.
const GENERIC: [(&str, &str, &str, bool); 27] = [
    ("улица", "улицу", "улице", true),
    ("проспект", "проспект", "проспекту", false),
    ("переулок", "переулок", "переулку", false),
    ("проезд", "проезд", "проезду", false),
    ("бульвар", "бульвар", "бульвару", false),
    ("шоссе", "шоссе", "шоссе", false),
    ("площадь", "площадь", "площади", true),
    ("набережная", "набережную", "набережной", true),
    ("аллея", "аллею", "аллее", true),
    ("дорога", "дорогу", "дороге", true),
    ("автодорога", "автодорогу", "автодороге", true),
    ("трасса", "трассу", "трассе", true),
    ("магистраль", "магистраль", "магистрали", true),
    ("автомагистраль", "автомагистраль", "автомагистрали", true),
    ("тупик", "тупик", "тупику", false),
    ("тракт", "тракт", "тракту", false),
    ("мост", "мост", "мосту", false),
    ("тоннель", "тоннель", "тоннелю", false),
    ("линия", "линию", "линии", true),
    ("развязка", "развязку", "развязке", true),
    ("эстакада", "эстакаду", "эстакаде", true),
    ("просека", "просеку", "просеке", true),
    ("объездная", "объездную", "объездной", true),
    ("кольцо", "кольцо", "кольцу", false),
    ("квартал", "квартал", "кварталу", false),
    ("микрорайон", "микрорайон", "микрорайону", false),
    ("путепровод", "путепровод", "путепроводу", false),
];

/// Endings of adjectives: `(nominative, accusative, dative, feminine)`.
const ADJECTIVE: [(&str, &str, &str, bool); 7] = [
    ("-я", "-ю", "-й", true),
    ("-й", "-й", "-му", false),
    ("ая", "ую", "ой", true),
    ("яя", "юю", "ей", true),
    ("ый", "ый", "ому", false),
    ("ий", "ий", "ому", false),
    ("ой", "ой", "ому", false),
];

/// "улица Абая" is a genitive, "улица Ленинградская" an adjective: only
/// endings that personal names in the genitive do not have are declined.
fn is_adjective(w: &str) -> bool {
    const SAFE: [&str; 20] = [
        "ская", "цкая", "чная", "жная", "ьная", "рная", "дная", "тная", "сная", "нная", "вая",
        "ский", "цкий", "чный", "жный", "ьный", "рный", "дный", "нный", "вый",
    ];
    SAFE.iter().any(|s| w.ends_with(s))
}

fn decline(name: &str, case: Case) -> String {
    let pick = |n: &(&str, &'static str, &'static str, bool)| match case {
        Case::Accusative => n.1,
        Case::Dative => n.2,
    };
    let words: Vec<&str> = name.split(' ').collect();
    let generic = words.iter().enumerate().find_map(|(i, w)| {
        let low = w.to_lowercase();
        GENERIC.iter().find(|g| g.0 == low).map(|g| (i, g))
    });
    let Some((at, g)) = generic else {
        return name.to_owned();
    };
    let mut out = Vec::with_capacity(words.len());
    for (i, w) in words.iter().enumerate() {
        if i == at {
            let new = pick(g);
            let upper = w.chars().next().is_some_and(char::is_uppercase);
            out.push(if upper {
                let mut c = new.chars();
                c.next()
                    .map(|f| f.to_uppercase().chain(c).collect())
                    .unwrap_or_default()
            } else {
                new.to_owned()
            });
            continue;
        }
        // Words before the noun can only be adjectives or numbers.
        let ending = ADJECTIVE
            .iter()
            .find(|a| a.3 == g.3 && w.ends_with(a.0) && (i < at || is_adjective(w)));
        out.push(match ending {
            Some(a) => {
                let stem = &w[..w.len() - a.0.len()];
                let soft = a.0 == "ий" && stem.ends_with('н');
                match case {
                    Case::Dative if soft => format!("{stem}ему"),
                    _ => format!("{stem}{}", pick(a)),
                }
            }
            None => (*w).to_owned(),
        });
    }
    out.join(" ")
}

/// "на улицу Абая" — with the preposition, or nothing.
fn ru(p: &Phrase, preposition: &str, case: Case) -> String {
    if !p.name.is_empty() {
        format!(" {preposition} {}", decline(p.name, case))
    } else if !p.reference.is_empty() {
        format!(" {preposition} {} {}", decline("трасса", case), p.reference)
    } else {
        String::new()
    }
}

fn label<'a>(p: &Phrase<'a>) -> &'a str {
    if p.name.is_empty() {
        p.reference
    } else {
        p.name
    }
}

fn left(m: Option<Modifier>) -> Option<bool> {
    match m? {
        Modifier::Left | Modifier::SlightLeft | Modifier::SharpLeft => Some(true),
        Modifier::Right | Modifier::SlightRight | Modifier::SharpRight => Some(false),
        Modifier::Straight => None,
    }
}

fn compass(bearing: f64) -> usize {
    (bearing.rem_euclid(360.0) / 45.0).round() as usize % 8
}

pub fn instruction(lang: Lang, p: &Phrase) -> String {
    match lang {
        Lang::Ru => russian(p),
        Lang::En => english(p),
        Lang::Kk => kazakh(p),
    }
}

fn russian(p: &Phrase) -> String {
    let onto = || ru(p, "на", Case::Accusative);
    let along = || ru(p, "по", Case::Dative);
    let named = |say: &str| match label(p) {
        "" => say.to_owned(),
        name => format!("{say}: {name}"),
    };
    match (p.kind, left(p.modifier)) {
        (Kind::Ferry, _) => return named("Переправьтесь на пароме"),
        (Kind::Fork, Some(true)) => return named("Держитесь левее"),
        (Kind::Fork, Some(false)) => return named("Держитесь правее"),
        _ => {}
    }
    match p.maneuver {
        Maneuver::Depart => {
            let to = [
                "север",
                "северо-восток",
                "восток",
                "юго-восток",
                "юг",
                "юго-запад",
                "запад",
                "северо-запад",
            ][compass(p.bearing)];
            format!("Двигайтесь на {to}{}", along())
        }
        Maneuver::Arrive => {
            let what = if p.last {
                "Вы прибыли на место"
            } else {
                "Вы прибыли в промежуточную точку"
            };
            match left(p.modifier) {
                Some(true) => format!("{what}: слева"),
                Some(false) => format!("{what}: справа"),
                None => what.to_owned(),
            }
        }
        Maneuver::Turn => {
            let turn = match p.modifier {
                Some(Modifier::Left) => "Поверните налево",
                Some(Modifier::Right) => "Поверните направо",
                Some(Modifier::SlightLeft) => "Плавно поверните налево",
                Some(Modifier::SlightRight) => "Плавно поверните направо",
                Some(Modifier::SharpLeft) => "Резко поверните налево",
                Some(Modifier::SharpRight) => "Резко поверните направо",
                Some(Modifier::Straight) | None => "Двигайтесь прямо",
            };
            format!("{turn}{}", onto())
        }
        Maneuver::Continue => match along() {
            s if s.is_empty() => "Продолжайте движение прямо".to_owned(),
            s => format!("Продолжайте движение{s}"),
        },
        Maneuver::Roundabout => match p.exit {
            Some(n) => format!("На кольце — {n}-й съезд{}", onto()),
            None => "Двигайтесь по кольцу".to_owned(),
        },
        Maneuver::Ramp => {
            let side = match left(p.modifier) {
                Some(true) => "Сверните на съезд слева",
                Some(false) => "Сверните на съезд справа",
                None => "Сверните на съезд",
            };
            named(side)
        }
        Maneuver::Merge => match onto() {
            s if s.is_empty() => "Выезжайте на основную дорогу".to_owned(),
            s => format!("Выезжайте{s}"),
        },
        Maneuver::Uturn => match along() {
            s if s.is_empty() => "Развернитесь".to_owned(),
            s => format!("Развернитесь и двигайтесь{s}"),
        },
    }
}

fn english(p: &Phrase) -> String {
    let with = |word: &str| match label(p) {
        "" => String::new(),
        name => format!(" {word} {name}"),
    };
    match (p.kind, left(p.modifier)) {
        (Kind::Ferry, _) => {
            return match label(p) {
                "" => "Take the ferry".to_owned(),
                name => format!("Take the ferry: {name}"),
            };
        }
        (Kind::Fork, Some(true)) => return format!("Keep left{}", with("onto")),
        (Kind::Fork, Some(false)) => return format!("Keep right{}", with("onto")),
        _ => {}
    }
    match p.maneuver {
        Maneuver::Depart => {
            let to = [
                "north",
                "northeast",
                "east",
                "southeast",
                "south",
                "southwest",
                "west",
                "northwest",
            ][compass(p.bearing)];
            format!("Head {to}{}", with("on"))
        }
        Maneuver::Arrive => {
            let what = if p.last {
                "your destination"
            } else {
                "your stop"
            };
            match left(p.modifier) {
                Some(true) => format!("You have arrived, {what} is on the left"),
                Some(false) => format!("You have arrived, {what} is on the right"),
                None => format!("You have arrived at {what}"),
            }
        }
        Maneuver::Turn => {
            let turn = match p.modifier {
                Some(Modifier::Left) => "Turn left",
                Some(Modifier::Right) => "Turn right",
                Some(Modifier::SlightLeft) => "Bear left",
                Some(Modifier::SlightRight) => "Bear right",
                Some(Modifier::SharpLeft) => "Turn sharp left",
                Some(Modifier::SharpRight) => "Turn sharp right",
                Some(Modifier::Straight) | None => "Go straight",
            };
            format!("{turn}{}", with("onto"))
        }
        Maneuver::Continue => match label(p) {
            "" => "Continue straight".to_owned(),
            name => format!("Continue on {name}"),
        },
        Maneuver::Roundabout => match p.exit {
            Some(n) => {
                let suffix = match (n % 10, n % 100) {
                    (1, h) if h != 11 => "st",
                    (2, h) if h != 12 => "nd",
                    (3, h) if h != 13 => "rd",
                    _ => "th",
                };
                format!(
                    "At the roundabout, take the {n}{suffix} exit{}",
                    with("onto")
                )
            }
            None => "Enter the roundabout".to_owned(),
        },
        Maneuver::Ramp => {
            let side = match left(p.modifier) {
                Some(true) => "Take the ramp on the left",
                Some(false) => "Take the ramp on the right",
                None => "Take the ramp",
            };
            format!("{side}{}", with("onto"))
        }
        Maneuver::Merge => match label(p) {
            "" => "Merge onto the main road".to_owned(),
            name => format!("Merge onto {name}"),
        },
        Maneuver::Uturn => format!("Make a U-turn{}", with("onto")),
    }
}

/// Street names follow a colon: a case ending would depend on the harmony of
/// the last word, foreign names included.
fn kazakh(p: &Phrase) -> String {
    let say = match p.maneuver {
        Maneuver::Depart => {
            let to = [
                "Солтүстікке",
                "Солтүстік-шығысқа",
                "Шығысқа",
                "Оңтүстік-шығысқа",
                "Оңтүстікке",
                "Оңтүстік-батысқа",
                "Батысқа",
                "Солтүстік-батысқа",
            ][compass(p.bearing)];
            format!("{to} қарай жүріңіз")
        }
        Maneuver::Arrive => {
            let what = if p.last {
                "Сіз межелі жерге жеттіңіз"
            } else {
                "Сіз аралық нүктеге жеттіңіз"
            };
            return match left(p.modifier) {
                Some(true) => format!("{what}, ол сол жақта"),
                Some(false) => format!("{what}, ол оң жақта"),
                None => what.to_owned(),
            };
        }
        _ if p.kind == Kind::Ferry => "Паромға отырыңыз".to_owned(),
        Maneuver::Turn if p.kind == Kind::Fork => match left(p.modifier) {
            Some(true) => "Сол жақпен жүріңіз",
            Some(false) => "Оң жақпен жүріңіз",
            None => "Тура жүріңіз",
        }
        .to_owned(),
        Maneuver::Turn => match p.modifier {
            Some(Modifier::Left) => "Солға бұрылыңыз",
            Some(Modifier::Right) => "Оңға бұрылыңыз",
            Some(Modifier::SlightLeft) => "Сәл солға бұрылыңыз",
            Some(Modifier::SlightRight) => "Сәл оңға бұрылыңыз",
            Some(Modifier::SharpLeft) => "Солға күрт бұрылыңыз",
            Some(Modifier::SharpRight) => "Оңға күрт бұрылыңыз",
            Some(Modifier::Straight) | None => "Тура жүріңіз",
        }
        .to_owned(),
        Maneuver::Continue => "Тура жүре беріңіз".to_owned(),
        Maneuver::Roundabout => match p.exit {
            Some(n) => {
                let suffix = match n % 10 {
                    6 | 9 => "шы",
                    0 if matches!(n % 100, 10 | 20 | 30 | 40 | 60 | 90) => "шы",
                    _ => "ші",
                };
                format!("Айналма жолдағы {n}-{suffix} шығу жолына бұрылыңыз")
            }
            None => "Айналма жолмен жүріңіз".to_owned(),
        },
        Maneuver::Ramp => match left(p.modifier) {
            Some(true) => "Сол жақтағы түсу жолына бұрылыңыз",
            Some(false) => "Оң жақтағы түсу жолына бұрылыңыз",
            None => "Түсу жолына бұрылыңыз",
        }
        .to_owned(),
        Maneuver::Merge => "Негізгі жолға шығыңыз".to_owned(),
        Maneuver::Uturn => "Кері бұрылыңыз".to_owned(),
    };
    match label(p) {
        "" => say,
        name => format!("{say}: {name}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn russian_street_names() {
        for (name, acc, dat) in [
            ("улица Абая", "улицу Абая", "улице Абая"),
            (
                "проспект Аль-Фараби",
                "проспект Аль-Фараби",
                "проспекту Аль-Фараби",
            ),
            ("Садовая улица", "Садовую улицу", "Садовой улице"),
            (
                "улица Ленинградская",
                "улицу Ленинградскую",
                "улице Ленинградской",
            ),
            (
                "Парковый переулок",
                "Парковый переулок",
                "Парковому переулку",
            ),
            ("Нижний проезд", "Нижний проезд", "Нижнему проезду"),
            (
                "2-я Кирпичная улица",
                "2-ю Кирпичную улицу",
                "2-й Кирпичной улице",
            ),
            ("3-й проезд", "3-й проезд", "3-му проезду"),
            (
                "Есентайская набережная",
                "Есентайскую набережную",
                "Есентайской набережной",
            ),
            (
                "Кульджинский тракт",
                "Кульджинский тракт",
                "Кульджинскому тракту",
            ),
            ("Абай даңғылы", "Абай даңғылы", "Абай даңғылы"),
        ] {
            assert_eq!(decline(name, Case::Accusative), acc);
            assert_eq!(decline(name, Case::Dative), dat);
        }
    }

    #[test]
    fn every_manoeuvre_has_words_in_every_language() {
        use Maneuver::*;
        for lang in [Lang::Kk, Lang::Ru, Lang::En] {
            for maneuver in [
                Depart, Arrive, Turn, Continue, Roundabout, Merge, Ramp, Uturn,
            ] {
                for modifier in [None, Some(Modifier::Left), Some(Modifier::SharpRight)] {
                    let names = [("", ""), ("", "A-2"), ("улица Абая", "")];
                    let kinds = [Kind::Plain, Kind::Fork, Kind::Ferry];
                    for ((name, reference), kind) in
                        names.into_iter().flat_map(|n| kinds.map(|k| (n, k)))
                    {
                        let s = instruction(
                            lang,
                            &Phrase {
                                maneuver,
                                modifier,
                                exit: Some(2),
                                name,
                                reference,
                                bearing: 359.0,
                                last: true,
                                kind,
                            },
                        );
                        assert!(!s.is_empty() && !s.contains("  ") && s.trim() == s, "{s:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn examples() {
        let p = |maneuver, modifier, exit, name, reference| Phrase {
            maneuver,
            modifier,
            exit,
            name,
            reference,
            bearing: 90.0,
            last: true,
            kind: Kind::Plain,
        };
        let turn = p(
            Maneuver::Turn,
            Some(Modifier::Right),
            None,
            "улица Абая",
            "",
        );
        assert_eq!(russian(&turn), "Поверните направо на улицу Абая");
        let turn = p(Maneuver::Turn, Some(Modifier::Left), None, "", "A-2");
        assert_eq!(russian(&turn), "Поверните налево на трассу A-2");
        assert_eq!(english(&turn), "Turn left onto A-2");
        assert_eq!(kazakh(&turn), "Солға бұрылыңыз: A-2");
        let fork = Phrase {
            kind: Kind::Fork,
            ..p(Maneuver::Turn, Some(Modifier::SlightLeft), None, "", "A-2")
        };
        assert_eq!(russian(&fork), "Держитесь левее: A-2");
        assert_eq!(english(&fork), "Keep left onto A-2");
        assert_eq!(kazakh(&fork), "Сол жақпен жүріңіз: A-2");
        let ferry = Phrase {
            kind: Kind::Ferry,
            ..p(Maneuver::Continue, Some(Modifier::Straight), None, "", "")
        };
        assert_eq!(russian(&ferry), "Переправьтесь на пароме");
        assert_eq!(english(&ferry), "Take the ferry");
        assert_eq!(kazakh(&ferry), "Паромға отырыңыз");
        let round = p(Maneuver::Roundabout, None, Some(6), "Абай даңғылы", "");
        assert_eq!(
            kazakh(&round),
            "Айналма жолдағы 6-шы шығу жолына бұрылыңыз: Абай даңғылы"
        );
        let go = p(Maneuver::Depart, None, None, "проспект Абая", "");
        assert_eq!(russian(&go), "Двигайтесь на восток по проспекту Абая");
    }
}
