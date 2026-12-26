//! The texts that are sent, in the language of the channel.

use super::store::{ChannelData, Message, News};
use dataengine::definition::{EventKind, Level};
use serde_json::json;

/// Alerts named in one message; the rest is counted.
const NAMED: usize = 10;

/// By the language: Kazakh, Russian, English.
pub fn say<'a>(lang: &str, all: [&'a str; 3]) -> &'a str {
    match lang {
        "kk" => all[0],
        "en" => all[2],
        _ => all[1],
    }
}

pub fn kind(k: EventKind, lang: &str) -> &'static str {
    say(
        lang,
        match k {
            EventKind::Earthquake => ["Жер сілкінісі", "Землетрясение", "Earthquake"],
            EventKind::Fire => ["Өрт", "Пожар", "Fire"],
            EventKind::Flood => ["Су тасқыны", "Наводнение", "Flood"],
            EventKind::Weather => ["Ауа райы", "Погода", "Weather"],
            EventKind::Air => ["Ауа сапасы", "Качество воздуха", "Air quality"],
            EventKind::Infrastructure => ["Инфрақұрылым", "Инфраструктура", "Infrastructure"],
            EventKind::Internal => ["Ішкі оқиға", "Внутреннее событие", "Internal event"],
            EventKind::Storm => ["Дауыл", "Ураган", "Storm"],
            EventKind::Volcano => ["Жанартау", "Вулкан", "Volcano"],
        },
    )
}

pub fn level(l: Level, lang: &str) -> &'static str {
    say(
        lang,
        match l {
            Level::Info => ["мәлімет", "сведения", "information"],
            Level::Warning => ["назар аударыңыз", "внимание", "warning"],
            Level::Critical => ["қауіпті", "опасно", "critical"],
        },
    )
}

/// By the clock of the channel, `27.12 14:05 (UTC+5)`.
pub fn clock(t: i64, offset: i32) -> String {
    let local = jiff::Timestamp::from_second(t + i64::from(offset) * 60).unwrap_or_default();
    let (sign, h, m) = (
        if offset < 0 { '−' } else { '+' },
        offset.abs() / 60,
        offset.abs() % 60,
    );
    let zone = match m {
        0 => format!("UTC{sign}{h}"),
        m => format!("UTC{sign}{h}:{m:02}"),
    };
    format!("{} ({zone})", local.strftime("%d.%m %H:%M"))
}

fn name<'a>(n: &'a dataengine::definition::Names, lang: &str) -> &'a str {
    crate::api::sources::in_language(n, lang)
}

pub fn alerts(d: &ChannelData, rule: &str, list: &[&News], url: Option<&str>) -> Message {
    let lang = &d.lang[..];
    let mut all = list.to_vec();
    all.sort_by_key(|n| std::cmp::Reverse((n.alert.level, n.alert.event.at)));
    let line = |n: &&News| {
        let (a, e) = (&n.alert, &n.alert.event);
        let mut parts = vec![format!("{} — {}", kind(e.kind, lang), level(a.level, lang))];
        if n.raised {
            parts.push(say(lang, ["күшейді", "усилилось", "has grown"]).into());
        }
        let value = e.value.map(|v| (v * 10.0).round() / 10.0);
        match (e.kind, value) {
            (EventKind::Earthquake, Some(v)) => parts.push(format!("M {v}")),
            (EventKind::Fire, Some(v)) => {
                parts.push(format!("{v} {}", say(lang, ["МВт", "МВт", "MW"])));
            }
            _ => {}
        }
        let name = name(&e.names, lang);
        if !name.is_empty() {
            parts.push(name.to_owned());
        }
        parts.push(clock(e.at, d.offset_minutes));
        let [lon, lat] = e.position;
        parts.push(format!("{lat:.4}, {lon:.4}"));
        format!("• {}", parts.join(" · "))
    };
    let mut text: Vec<String> = all.iter().take(NAMED).map(line).collect();
    if let Some(more) = all.len().checked_sub(NAMED).filter(|n| *n > 0) {
        let word = say(lang, ["тағы", "и ещё", "and more:"]);
        text.push(format!("{word} {more}"));
    }
    if let Some(u) = url {
        text.push(format!("\n{}", u.trim_end_matches('/')));
    }
    text.push(format!(
        "\n{}",
        say(
            lang,
            [
                "Деңгейді бағдарлама ереже бойынша қояды, бұл ресми ескерту емес.",
                "Уровень назначен программой по правилу, это не официальное предупреждение.",
                "The level is set by a rule of the program, it is not an official warning.",
            ],
        )
    ));
    let data: Vec<_> = all
        .iter()
        .map(|n| {
            let (a, e) = (&n.alert, &n.alert.event);
            json!({
                "id": a.id, "source": a.source, "object": a.object, "kind": e.kind,
                "severity": a.level, "value": e.value, "names": e.names, "position": e.position,
                "at": crate::api::time(e.at), "raised": n.raised,
            })
        })
        .collect();
    Message {
        kind: "alerts".into(),
        title: format!("{rule}: {}", all.len()),
        text: text.join("\n"),
        data: json!({ "rule": rule, "alerts": data }),
        ..Message::default()
    }
}

pub fn probe(lang: &str) -> (String, String) {
    let title = ["Тексеру хаты", "Проверка связи", "A test message"];
    let text = [
        "Jafari Maps осы арна арқылы хабарлама жібере алады. Ешқандай оқиға болған жоқ.",
        "Jafari Maps может присылать сообщения этим путём. Никакого события нет.",
        "Jafari Maps can send messages this way. Nothing has happened.",
    ];
    (say(lang, title).into(), say(lang, text).into())
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_clock_of_the_channel() {
        assert_eq!(super::clock(1_798_362_300, 300), "27.12 14:05 (UTC+5)");
        assert_eq!(super::clock(1_798_362_300, -210), "27.12 05:35 (UTC−3:30)");
    }
}
