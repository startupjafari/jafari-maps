//! Airport weather reports: values out of the text and codes in words.
//! FM 15 of the WMO Manual on Codes (WMO-No. 306) and its American form.
//! What is not known here stays as the code it is.

use crate::definition::{Code, Names};
use serde_json::{Value, json};

const FOOT: f64 = 0.3048;
const MILE: f64 = 1609.344;

/// Groups of the observation: a forecast and remarks follow it.
fn groups(report: &str) -> impl Iterator<Item = &str> {
    let ends = ["TEMPO", "BECMG", "NOSIG", "INTER", "RMK"];
    let time = |g: &&str| {
        g.len() == 7 && g.ends_with('Z') && g.bytes().take(6).all(|b| b.is_ascii_digit())
    };
    report
        .split_whitespace()
        .map(|g| g.trim_end_matches('='))
        .skip_while(move |g| !time(g))
        .skip(1)
        .take_while(move |g| !ends.contains(g))
}

struct Wind<'a> {
    from: &'a str,
    speed: f64,
    gust: Option<f64>,
}

fn wind(report: &str) -> Option<Wind<'_>> {
    groups(report).find_map(|g| {
        let units = [("MPS", 1.0), ("KT", 1852.0 / 3600.0), ("KMH", 1.0 / 3.6)];
        let (rest, unit) = units
            .iter()
            .find_map(|(u, by)| Some((g.strip_suffix(u)?, *by)))?;
        let (from, speed) = rest.split_at_checked(3)?;
        if from != "VRB" && !from.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let number = |s: &str| {
            let s = s.strip_prefix('P').unwrap_or(s);
            let ok = (2..=3).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
            // Not 7.202220000000001.
            ok.then(|| {
                s.parse::<f64>()
                    .ok()
                    .map(|v| (v * unit * 10.0).round() / 10.0)
            })?
        };
        let (speed, gust) = match speed.split_once('G') {
            Some((s, g)) => (s, Some(number(g)?)),
            None => (speed, None),
        };
        Some(Wind {
            from,
            speed: number(speed)?,
            gust,
        })
    })
}

/// Metres; with `+` it is more than that or as much, with `-` less.
fn visibility(report: &str) -> Option<Value> {
    let mut whole = None;
    for g in groups(report) {
        if g == "CAVOK" {
            return Some("10000+".into());
        }
        if let Some(miles) = g.strip_suffix("SM") {
            let (sign, miles) = match miles.as_bytes().first()? {
                b'P' => ("+", &miles[1..]),
                b'M' => ("-", &miles[1..]),
                _ => ("", miles),
            };
            let part = match miles.split_once('/') {
                Some((a, b)) => {
                    a.parse::<u8>().ok().map(f64::from)? / f64::from(b.parse::<u8>().ok()?)
                }
                None => f64::from(miles.parse::<u8>().ok()?),
            };
            let metres = ((whole.unwrap_or(0.0) + part) * MILE).round();
            if !metres.is_finite() {
                return None;
            }
            return Some(match sign {
                "" => json!(metres as u32),
                s => format!("{metres}{s}").into(),
            });
        }
        // `1 1/2SM`.
        whole = (g.len() == 1)
            .then(|| g.parse::<u8>().ok().map(f64::from))
            .flatten();
        let digits = g.strip_suffix("NDV").unwrap_or(g);
        if digits.len() == 4 && digits.bytes().all(|b| b.is_ascii_digit()) {
            return Some(match digits.parse::<u32>().ok()? {
                9999 => "10000+".into(),
                0 => "50-".into(),
                n => json!(n),
            });
        }
    }
    None
}

fn clouds(report: &str) -> Option<String> {
    let one = |g: &&str| {
        let whole = ["CAVOK", "NSC", "SKC", "CLR", "NCD"].contains(g);
        whole || layer(g).is_some()
    };
    let all: Vec<&str> = groups(report).filter(one).collect();
    (!all.is_empty()).then(|| all.join(" "))
}

/// `SCT040CB`: amount, hundreds of feet, kind.
fn layer(g: &str) -> Option<(&str, Option<u32>, &str)> {
    let n = if g.starts_with("VV") { 2 } else { 3 };
    let (amount, rest) = g.split_at_checked(n)?;
    if !["VV", "FEW", "SCT", "BKN", "OVC"].contains(&amount) {
        return None;
    }
    let (height, kind) = rest.split_at_checked(3)?;
    let feet = height.parse::<u32>().ok();
    let known = ["", "CB", "TCU", "///"].contains(&kind);
    (known && (feet.is_some() || height == "///")).then_some((amount, feet, kind))
}

/// The value a property gets.
pub fn value(code: Code, text: &str) -> Option<Value> {
    match code {
        Code::MetarVisibility => visibility(text),
        Code::MetarWindDirection => {
            let w = wind(text)?;
            Some(match w.from {
                "VRB" => "VRB".into(),
                _ if w.speed == 0.0 => "CALM".into(),
                d => json!(d.parse::<u32>().ok().filter(|d| *d <= 360)?),
            })
        }
        Code::MetarWindSpeed => Some(json!(wind(text)?.speed)),
        Code::MetarWindGust => Some(json!(wind(text)?.gust?)),
        Code::MetarClouds => clouds(text).map(Value::String),
        Code::MetarWeather => {
            let t = text.split_whitespace().collect::<Vec<_>>().join(" ");
            (!t.is_empty()).then(|| t.into())
        }
    }
}

type Words = [&'static str; 3];

fn names(t: [String; 3]) -> Names {
    crate::grid::texts(t)
}

fn same(w: Words) -> Names {
    names(w.map(Into::into))
}

/// 1200 → `1200 м`, 7000 → `7 км`.
fn distance(metres: f64) -> [String; 3] {
    let (n, u) = match metres {
        m if m < 5000.0 => (m.round().to_string(), ["м", "м", "m"]),
        m => (((m / 100.0).round() / 10.0).to_string(), ["км", "км", "km"]),
    };
    let n = [n.replace('.', ","), n.replace('.', ","), n];
    [0, 1, 2].map(|i| format!("{}\u{a0}{}", n[i], u[i]))
}

/// In words, in three languages; `None` if the value is best as it is.
pub fn describe(code: Code, v: &Value) -> Option<Names> {
    match code {
        Code::MetarVisibility => {
            if let Some(n) = v.as_f64() {
                return Some(names(distance(n)));
            }
            let t = v.as_str()?;
            let sign = t.chars().last()?;
            let n = distance(t.trim_end_matches(['+', '-']).parse().ok()?);
            Some(names(match sign {
                '+' => [
                    format!("{} және одан көп", n[0]),
                    format!("{} и более", n[1]),
                    format!("{} or more", n[2]),
                ],
                '-' => [
                    format!("{} аз", n[0].replace("м", "м-ден")),
                    format!("менее {}", n[1]),
                    format!("less than {}", n[2]),
                ],
                _ => return None,
            }))
        }
        Code::MetarWindDirection => match v.as_str() {
            Some("VRB") => Some(same(["бағыты өзгермелі", "переменный", "variable"])),
            Some("CALM") => Some(same(["жел жоқ", "штиль", "calm"])),
            _ => {
                let d = v.as_f64()?;
                let side = SIDES[(d / 45.0).round() as usize % 8];
                Some(names(side.map(|s| format!("{s}, {d}°"))))
            }
        },
        Code::MetarWindSpeed | Code::MetarWindGust => None,
        Code::MetarClouds => Some(all(v.as_str()?, "; ", cloud)),
        Code::MetarWeather => Some(all(v.as_str()?, "; ", phenomenon)),
    }
}

/// Every code in words; one that is not known as it is.
fn all(codes: &str, by: &str, f: impl Fn(&str) -> Option<[String; 3]>) -> Names {
    let mut out: [Vec<String>; 3] = Default::default();
    for c in codes.split_whitespace() {
        let t = f(c).unwrap_or_else(|| [c.into(), c.into(), c.into()]);
        for (o, t) in out.iter_mut().zip(t) {
            o.push(t);
        }
    }
    names(out.map(|o| o.join(by)))
}

const SIDES: [Words; 8] = [
    ["солтүстік", "север", "north"],
    ["солтүстік-шығыс", "северо-восток", "north-east"],
    ["шығыс", "восток", "east"],
    ["оңтүстік-шығыс", "юго-восток", "south-east"],
    ["оңтүстік", "юг", "south"],
    ["оңтүстік-батыс", "юго-запад", "south-west"],
    ["батыс", "запад", "west"],
    ["солтүстік-батыс", "северо-запад", "north-west"],
];

fn cloud(g: &str) -> Option<[String; 3]> {
    let whole: Option<Words> = match g {
        // Also no thunderclouds at any height.
        "CAVOK" => Some([
            "1500 м-ден төмен бұлт жоқ",
            "нет облаков ниже 1500 м",
            "no clouds below 1500 m",
        ]),
        "NSC" => Some([
            "елеулі бұлт жоқ",
            "нет существенных облаков",
            "no significant clouds",
        ]),
        "SKC" | "CLR" => Some(["бұлтсыз", "ясно", "clear"]),
        "NCD" => Some([
            "аспап бұлт байқамады",
            "прибор облаков не обнаружил",
            "no clouds detected by the instrument",
        ]),
        _ => None,
    };
    if let Some(w) = whole {
        return Some(w.map(Into::into));
    }
    let (amount, feet, kind) = layer(g)?;
    let amount: Words = match amount {
        "FEW" => [
            "аздаған бұлт (1–2/8)",
            "небольшая (1–2 из 8)",
            "few (1–2 of 8)",
        ],
        "SCT" => [
            "шашыраңқы бұлт (3–4/8)",
            "рассеянная (3–4 из 8)",
            "scattered (3–4 of 8)",
        ],
        "BKN" => [
            "көп бұлт (5–7/8)",
            "значительная (5–7 из 8)",
            "broken (5–7 of 8)",
        ],
        "OVC" => ["тұтас бұлт", "сплошная", "overcast"],
        _ => [
            "аспан көрінбейді, тік көріну",
            "неба не видно, вертикальная видимость",
            "sky obscured, vertical visibility",
        ],
    };
    let kind: Words = match kind {
        "CB" => [", будақ-жаңбырлы", ", кучево-дождевые", ", cumulonimbus"],
        "TCU" => [", қуатты будақ", ", мощные кучевые", ", towering cumulus"],
        _ => ["", "", ""],
    };
    let metres = feet.map(|f| {
        let m = f64::from(f) * 100.0 * FOOT;
        let to = if m < 300.0 { 10.0 } else { 50.0 };
        (m / to).round() * to
    });
    let at = |lang: usize| match metres {
        None => String::new(),
        Some(m) if g.starts_with("VV") => format!(" {m}\u{a0}{}", ["м", "м", "m"][lang]),
        Some(m) => match lang {
            0 => format!(", төменгі шегі {m}\u{a0}м"),
            1 => format!(", нижняя граница {m}\u{a0}м"),
            _ => format!(", base {m}\u{a0}m"),
        },
    };
    Some([0, 1, 2].map(|i| format!("{}{}{}", amount[i], at(i), kind[i])))
}

/// Kazakh, Russian with its gender (`m`, `f`, `p`), English.
type Noun = (&'static str, &'static str, char, &'static str);

fn noun(code: &str) -> Option<Noun> {
    Some(match code {
        "DZ" => ("сіркіреме жаңбыр", "морось", 'f', "drizzle"),
        "RA" => ("жаңбыр", "дождь", 'm', "rain"),
        "SN" => ("қар", "снег", 'm', "snow"),
        "SG" => ("қар түйіршіктері", "снежные зёрна", 'p', "snow grains"),
        "IC" => ("мұз инелері", "ледяные иглы", 'p', "ice crystals"),
        "PL" => ("мұз түйіршіктері", "ледяная крупа", 'f', "ice pellets"),
        "GR" => ("бұршақ", "град", 'm', "hail"),
        "GS" => ("ұсақ бұршақ", "мелкий град", 'm', "small hail"),
        "UP" => (
            "түрі анықталмаған жауын-шашын",
            "осадки неизвестного вида",
            'p',
            "unknown precipitation",
        ),
        "BR" => ("тұмандық", "дымка", 'f', "mist"),
        "FG" => ("тұман", "туман", 'm', "fog"),
        "FU" => ("түтін", "дым", 'm', "smoke"),
        "VA" => ("жанартау күлі", "вулканический пепел", 'm', "volcanic ash"),
        "DU" => ("ауадағы шаң", "пыль в воздухе", 'f', "widespread dust"),
        "SA" => ("ауадағы құм", "песок в воздухе", 'm', "sand"),
        "HZ" => ("мұнар", "мгла", 'f', "haze"),
        "PO" => ("шаңды құйындар", "пыльные вихри", 'p', "dust whirls"),
        "SQ" => ("екпінді дауыл", "шквал", 'm', "squalls"),
        "FC" => ("құйынды дауыл", "смерч", 'm', "funnel cloud"),
        "SS" => ("құмды дауыл", "песчаная буря", 'f', "sandstorm"),
        "DS" => ("шаңды дауыл", "пыльная буря", 'f', "dust storm"),
        "SH" => ("нөсер", "ливневые осадки", 'p', "showers"),
        "TS" => ("найзағай", "гроза", 'f', "thunderstorm"),
        "SHRA" => ("нөсер жаңбыр", "ливневый дождь", 'm', "rain showers"),
        "SHSN" => ("нөсер қар", "ливневый снег", 'm', "snow showers"),
        "FZRA" => ("мұздақ жаңбыр", "ледяной дождь", 'm', "freezing rain"),
        "FZDZ" => (
            "мұздақ сіркіреме жаңбыр",
            "замерзающая морось",
            'f',
            "freezing drizzle",
        ),
        "FZFG" => ("қырау тұманы", "замерзающий туман", 'm', "freezing fog"),
        "BLSN" => ("жаяу боран", "низовая метель", 'f', "blowing snow"),
        "DRSN" => ("қар сырғымасы", "позёмок", 'm', "low drifting snow"),
        "BLDU" => ("шаң көтерілуі", "пыльный позёмок", 'm', "blowing dust"),
        "BLSA" => ("құм көтерілуі", "песчаный позёмок", 'm', "blowing sand"),
        "DRDU" => (
            "шаң сырғымасы",
            "низкий пыльный позёмок",
            'm',
            "low drifting dust",
        ),
        "DRSA" => (
            "құм сырғымасы",
            "низкий песчаный позёмок",
            'm',
            "low drifting sand",
        ),
        "MIFG" => ("жер бетіндегі тұман", "приземный туман", 'm', "shallow fog"),
        "BCFG" => ("жер-жерде тұман", "туман местами", 'm', "patches of fog"),
        "PRFG" => (
            "әуеайлақтың бір бөлігінде тұман",
            "туман на части аэродрома",
            'm',
            "fog over a part of the airfield",
        ),
        _ => return None,
    })
}

/// `-SHRA`: how strong, a descriptor and what it is.
fn phenomenon(g: &str) -> Option<[String; 3]> {
    let (strong, rest) = match g.as_bytes().first()? {
        b'-' => (Some(false), &g[1..]),
        b'+' => (Some(true), &g[1..]),
        _ => (None, g),
    };
    let (near, rest) = match rest.strip_prefix("VC") {
        Some(r) => (true, r),
        None => (false, rest),
    };
    if rest.is_empty() || !rest.len().is_multiple_of(2) || !rest.is_ascii() {
        return None;
    }
    let mut parts: Vec<&str> = (0..rest.len() / 2)
        .map(|i| &rest[i * 2..i * 2 + 2])
        .collect();
    let mut nouns = Vec::new();
    let mut described = None;
    if parts.len() > 1 {
        match parts[0] {
            // Words of their own; the strength is of what falls.
            "TS" => nouns.push((noun("TS")?, false)),
            "SH" | "FZ" | "BL" | "DR" | "MI" | "BC" | "PR" => described = Some(parts[0]),
            _ => {}
        }
        if described.is_some() || !nouns.is_empty() {
            parts.remove(0);
        }
    }
    for (i, p) in parts.iter().enumerate() {
        let whole = described.filter(|_| i == 0).map(|d| format!("{d}{p}"));
        let n = match (whole.as_deref().map(noun), described) {
            (Some(Some(n)), _) => n,
            // Showers of something else.
            (Some(None), Some("SH")) => {
                nouns.push((noun("SH")?, false));
                noun(p)?
            }
            (Some(None), _) => return None,
            _ => noun(p)?,
        };
        nouns.push((n, i == 0));
    }
    let mut out = [0, 1, 2].map(|lang| {
        let one = |((kk, ru, gender, en), first): &(Noun, bool)| {
            let word = [*kk, *ru, *en][lang];
            let how = match (strong.filter(|_| *first), lang, gender) {
                (None, ..) => return word.to_owned(),
                (Some(false), 0, _) => "әлсіз",
                (Some(true), 0, _) => "қатты",
                (Some(false), 1, 'm') => "слабый",
                (Some(false), 1, 'f') => "слабая",
                (Some(false), 1, _) => "слабые",
                (Some(true), 1, 'm') => "сильный",
                (Some(true), 1, 'f') => "сильная",
                (Some(true), 1, _) => "сильные",
                (Some(false), ..) => "light",
                (Some(true), ..) => "heavy",
            };
            format!("{how} {word}")
        };
        nouns.iter().map(one).collect::<Vec<_>>().join(", ")
    });
    if near {
        let beside = [
            "әуеайлақ маңында",
            "рядом с аэродромом",
            "near the airfield",
        ];
        out = [0, 1, 2].map(|i| format!("{}: {}", beside[i], out[i]));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(code: Code, v: &Value) -> [String; 3] {
        let n = describe(code, v).unwrap();
        ["kk", "ru", "en"].map(|l| n[l].replace('\u{a0}', " "))
    }

    fn ru(code: Code, report: &str) -> String {
        words(code, &value(code, report).unwrap())[1].clone()
    }

    #[test]
    fn visibility_is_metric() {
        use Code::MetarVisibility as V;
        // Reports of 2026-12-23 from aviationweather.gov.
        assert_eq!(
            ru(V, "METAR ZWWW 231230Z VRB01MPS CAVOK M13/M15 Q1045 NOSIG"),
            "10 км и более"
        );
        assert_eq!(
            ru(V, "METAR UWWW 231230Z 20005MPS 9999 M06/M10 Q1042"),
            "10 км и более"
        );
        assert_eq!(
            ru(V, "METAR URML 231230Z 14010MPS 4100 BR OVC004 05/04 Q1033"),
            "4100 м"
        );
        assert_eq!(
            ru(V, "METAR UADD 231230Z 22003MPS 7000 SCT010 M19/M21 Q1040"),
            "7 км"
        );
        // The forecast and the runway are not the visibility.
        let v = "SPECI UWOR 231214Z 29010MPS 1200 R25/1400D SN OVC005 M10/M13 Q1043 TEMPO 0200 FG";
        assert_eq!(value(V, v), Some(json!(1200)));
        assert_eq!(
            value(V, "METAR UAAA 231230Z 25002MPS //// NSC TEMPO 9999"),
            None
        );
        assert_eq!(
            value(V, "METAR KJFK 231251Z 25005KT 1 1/2SM BR"),
            Some(json!(2414))
        );
        assert_eq!(
            ru(V, "METAR KJFK 231251Z 25005KT P6SM SKC"),
            "9,7 км и более"
        );
        assert_eq!(ru(V, "METAR KJFK 231251Z 25005KT M1/4SM FG"), "менее 402 м");
        assert_eq!(
            ru(V, "METAR UASK 231230Z 00000MPS 0000 FG VV001"),
            "менее 50 м"
        );
        assert_eq!(value(V, ""), None);
        assert_eq!(value(V, "METAR KJFK 231251Z 1/0SM"), None);
    }

    #[test]
    fn wind_in_words() {
        use Code::*;
        assert_eq!(
            ru(MetarWindDirection, "METAR ZWWW 231230Z VRB01MPS CAVOK"),
            "переменный"
        );
        assert_eq!(
            ru(MetarWindDirection, "METAR UZFN 231230Z 00000KT 6000"),
            "штиль"
        );
        assert_eq!(
            ru(MetarWindDirection, "METAR UAKK 231230Z 22008MPS 9000"),
            "юго-запад, 220°"
        );
        assert_eq!(
            ru(MetarWindDirection, "METAR UAKK 231230Z 36008MPS 9000"),
            "север, 360°"
        );
        let gusts = "METAR UAKK 231230Z 22008G15MPS 9000";
        assert_eq!(value(MetarWindGust, gusts), Some(json!(15.0)));
        assert_eq!(value(MetarWindSpeed, gusts), Some(json!(8.0)));
        assert_eq!(
            value(MetarWindSpeed, "METAR X 231230Z 07014KT"),
            Some(json!(7.2))
        );
        assert_eq!(value(MetarWindGust, "METAR X 231230Z 07014KT"), None);
        for bad in [
            "METAR X 231230Z /////MPS",
            "METAR X 231230Z жKT",
            "231230Z KT",
            "MPS",
        ] {
            assert_eq!(value(MetarWindSpeed, bad), None, "{bad}");
        }
    }

    #[test]
    fn weather_in_words() {
        let w = |s: &str| words(Code::MetarWeather, &json!(s));
        assert_eq!(w("-SN DRSN")[1], "слабый снег; позёмок");
        assert_eq!(w("-FZRA BR")[1], "слабый ледяной дождь; дымка");
        assert_eq!(w("+TSRA")[1], "гроза, сильный дождь");
        assert_eq!(
            w("-SHSN"),
            [
                "әлсіз нөсер қар",
                "слабый ливневый снег",
                "light snow showers"
            ]
        );
        assert_eq!(w("-SHRASN")[1], "слабый ливневый дождь, снег");
        assert_eq!(w("VCSH")[1], "рядом с аэродромом: ливневые осадки");
        assert_eq!(w("BLSN SN")[2], "blowing snow; snow");
        // Not known: the code, not a guess.
        for s in ["XX", "-", "+FZXX", "ЖЖ", "//", "RAX", "MIRA"] {
            assert_eq!(w(s)[1], s);
        }
    }

    #[test]
    fn clouds_in_words() {
        let c = |s: &str| ru(Code::MetarClouds, s);
        assert_eq!(
            c("METAR UACC 231230Z 24007MPS 5000 SCT008 OVC028CB M16/M19 TEMPO BKN001"),
            "рассеянная (3–4 из 8), нижняя граница 240 м; сплошная, нижняя граница 850 м, кучево-дождевые"
        );
        assert_eq!(
            c("METAR UASS 231230Z 11005MPS CAVOK M27/M30"),
            "нет облаков ниже 1500 м"
        );
        assert_eq!(
            c("METAR UASK 231230Z 0200 FG VV001"),
            "неба не видно, вертикальная видимость 30 м"
        );
        assert_eq!(value(Code::MetarClouds, "METAR UASK 231230Z 0200 FG"), None);
    }
}
