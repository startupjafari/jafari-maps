//! The brief of the morning as a letter, for somebody who has asked for it.
//! The words are short: the map shows the rest.

use crate::outbox::words::{clock, kind, say};
use dataengine::definition::EventKind;
use serde::Deserialize;
use serde_json::Value;

/// Objects named under one kind of event, and cells of the weather.
const NAMED: usize = 8;

fn number(v: f64) -> String {
    let v = (v * 10.0).round() / 10.0;
    // No "-0".
    format!("{}", v + 0.0).replace('-', "−")
}

/// The subject and the text of `body`, which is what the page gets as well.
pub fn letter(
    body: &Value,
    day: &str,
    lang: &str,
    made: i64,
    offset: i32,
    url: Option<&str>,
) -> (String, String) {
    let word = |all: [&'static str; 3]| say(lang, all);
    let date: Vec<&str> = day.split('-').rev().collect();
    let subject = format!(
        "{} {}",
        word(["Таңғы шолу,", "Сводка на", "Brief for"]),
        date.join(".")
    );
    let objects = body["objects"].as_u64().unwrap_or(0);
    let mut out = vec![format!(
        "{}: {objects}",
        word(["Тексерілген орын", "Проверено мест", "Places checked"])
    )];
    let empty = Vec::new();
    for e in body["events"].as_array().unwrap_or(&empty) {
        let Ok(of) = EventKind::deserialize(&e["kind"]) else {
            continue;
        };
        let km = number(e["radius_km"].as_f64().unwrap_or(0.0));
        let hits = e["hits"].as_array().unwrap_or(&empty);
        let count = e["objects"].as_u64().unwrap_or(0);
        // An old source says nothing of today.
        let fresh = e["sources"].as_array().unwrap_or(&empty).iter();
        let fresh = fresh
            .filter_map(|s| s["status"].as_str())
            .any(|s| s == "current" || s == "local");
        let what = kind(of, lang);
        out.push(String::new());
        if hits.is_empty() {
            out.push(if fresh {
                let none = word(["жоқ", "нет", "none"]);
                format!("{what}, ≤ {km} km: {none}")
            } else {
                let old = word(["дерек ескірген", "данные устарели", "the data are old"]);
                format!("{what}: {old}")
            });
            continue;
        }
        let near = word(["жақын орын", "мест рядом", "places near"]);
        out.push(format!("{what}, ≤ {km} km. {near}: {count}"));
        for h in hits.iter().take(NAMED) {
            let far = number(h["km"].as_f64().unwrap_or(0.0));
            let mut line = format!("• {}: {far} km", h["name"].as_str().unwrap_or("—"));
            if let (EventKind::Earthquake, Some(v)) = (of, h["event"]["value"].as_f64()) {
                line += &format!(", M {}", number(v));
            }
            out.push(line);
        }
        if count > NAMED as u64 {
            let more = word(["тағы", "и ещё", "and more:"]);
            out.push(format!("{more} {}", count - NAMED as u64));
        }
    }
    out.push(String::new());
    match body["weather"]["cells"].as_array() {
        Some(cells) => {
            out.push(
                word([
                    "Бір тәулікке ауа райы",
                    "Погода на сутки",
                    "Weather for a day",
                ])
                .into(),
            );
            for c in cells.iter().take(NAMED) {
                let o = |k: &str| number(c["outlook"][k].as_f64().unwrap_or(0.0));
                out.push(format!(
                    "• {}: {}…{} °C, {} {} m/s, {} {} mm",
                    c["name"].as_str().unwrap_or("—"),
                    o("min"),
                    o("max"),
                    word(["екпіні", "порывы", "gusts"]),
                    o("gusts"),
                    word(["жауын", "осадки", "precipitation"]),
                    o("rain"),
                ));
            }
            if cells.len() > NAMED {
                let more = word(["тағы", "и ещё", "and more:"]);
                out.push(format!("{more} {}", cells.len() - NAMED));
            }
        }
        None => out.push(
            word([
                "Ауа райы болжамы жоқ.",
                "Прогноза погоды нет.",
                "There is no weather forecast.",
            ])
            .into(),
        ),
    }
    let mut who: Vec<&str> = Vec::new();
    let sources = body["events"].as_array().unwrap_or(&empty).iter();
    let sources = sources.flat_map(|e| e["sources"].as_array().into_iter().flatten());
    for s in sources.chain([&body["weather"]]) {
        if let Some(a) = s["attribution"].as_str().filter(|a| !a.is_empty())
            && !who.contains(&a)
        {
            who.push(a);
        }
    }
    out.push(String::new());
    out.push(format!(
        "{}: {}. {}",
        word(["Дереккөздер", "Источники", "Sources"]),
        who.join("; "),
        clock(made, offset)
    ));
    if let Some(u) = url {
        out.push(u.trim_end_matches('/').into());
    }
    out.push(
        word([
            "Бұл хат сіз сұрағандықтан келді. Оны картадағы таңғы шолуда өшіруге болады.",
            "Письмо пришло, потому что вы его включили. Выключить можно в утренней сводке на карте.",
            "You get this letter because you have asked for it. Turn it off in the brief on the map.",
        ])
        .into(),
    );
    (subject, out.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_letter_says_what_is_known_and_what_is_not() {
        let hits: Vec<_> = (0..500)
            .map(|i| json!({"name": format!("Ф{i}"), "km": 12.34, "event": {"value": 5.0}}))
            .collect();
        let body = json!({"objects": 700, "weather": null, "events": [
            {"kind": "earthquake", "radius_km": 300.0, "objects": 600, "hits": hits,
                "sources": [{"attribution": "USGS", "status": "current"}]},
            {"kind": "fire", "radius_km": 50.0, "objects": 0, "hits": [],
                "sources": [{"attribution": "NASA", "status": "current"}]},
            {"kind": "storm", "radius_km": 1000.0, "objects": 0, "hits": [],
                "sources": [{"attribution": "NOAA", "status": "stale"}]}]});
        let (subject, text) = letter(
            &body,
            "2026-12-27",
            "ru",
            1_798_362_300,
            300,
            Some("https://m.kz/"),
        );
        assert_eq!(subject, "Сводка на 27.12.2026");
        for part in [
            "Проверено мест: 700",
            "Землетрясение, ≤ 300 km. мест рядом: 600\n• Ф0: 12.3 km, M 5\n",
            "и ещё 592",
            "Пожар, ≤ 50 km: нет",
            "Ураган: данные устарели",
            "Прогноза погоды нет.",
            "Источники: USGS; NASA; NOAA. 27.12 14:05 (UTC+5)\nhttps://m.kz\n",
        ] {
            assert!(text.contains(part), "{part}\n{text}");
        }
        for lang in ["kk", "en"] {
            let (s, t) = letter(&body, "2026-12-27", lang, 0, 0, None);
            assert!(!s.contains("Сводка") && !t.contains("Источники"), "{lang}");
        }
    }
}
