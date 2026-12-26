//! General questions about nature, answered by Jafari Nano in two or three
//! sentences. A small model invents numbers, names and dates: a sentence with
//! one that was not in the question is thrown away.

use super::assistant::{PATIENCE, question, unavailable};
use super::sources::blocking;
use crate::App;
use crate::error::{ApiError, ApiResult, Body};
use crate::nano::{CHAT, Nano};
use axum::Json;
use axum::extract::State;
use dataengine::net::NetError;
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A few sentences take longer than a plan.
const TIMEOUT: Duration = Duration::from_secs(20);
const MAX_TOKENS: u32 = 140;
const MAX_SENTENCES: usize = 3;
const MAX_ANSWER: usize = 600;

/// Of the question. Only English is answered: tried on twenty questions a
/// language, the small model was wrong in nearly half of its Russian answers
/// and wrote no sense in Kazakh.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lang {
    Ru,
    En,
    Kk,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    text: String,
    lang: Lang,
}

/// `answer` is `null` when there is nothing good to say.
pub async fn answer(State(app): State<Arc<App>>, Body(r): Body<Request>) -> ApiResult<Json<Value>> {
    let text = question(&r.text)?;
    let start = Instant::now();
    let said = if speaks(&text, r.lang) {
        if app.nano.is_none() {
            return Err(unavailable());
        }
        let permit = tokio::time::timeout(PATIENCE, app.nano_permits.acquire()).await;
        let _permit = permit
            .map_err(|_| unavailable())?
            .map_err(ApiError::internal)?;
        blocking(&app, move |app| {
            let nano = app.nano.as_ref().ok_or_else(unavailable)?;
            ask(nano, &text).map_err(|e| {
                tracing::warn!(code = e.code(), "Jafari Nano did not answer");
                unavailable()
            })
        })
        .await?
    } else {
        None
    };
    Ok(Json(json!({
        "answer": said,
        "ms": u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX),
    })))
}

fn ask(nano: &Nano, text: &str) -> Result<Option<String>, NetError> {
    let body = json!({
        "model": nano.model,
        "max_tokens": MAX_TOKENS,
        "temperature": 0.1,
        "messages": [
            {"role": "system", "content": PROMPT},
            {"role": "user", "content": text},
        ],
        "nano": {"mode": "standard", "force_route": "neural"},
    });
    match nano.get(CHAT, TIMEOUT, Some(body)) {
        Ok(v) => Ok(v["choices"][0]["message"]["content"]
            .as_str()
            .and_then(|said| honest(said, text))),
        // Its router has refused the question.
        Err(NetError::Http(400..=499)) => Ok(None),
        Err(e) => Err(e),
    }
}

const PROMPT: &str = "\
You are a careful teacher of geography and nature. Answer in English in two short simple sentences. Say only what every school book says and what you are sure of. No numbers, dates, names of people or examples of places. No lists, no Markdown. If the question is not about nature, the Earth or space, or you are not sure, answer only: ?
Examples:
Why are there tides? -> The Moon pulls the water of the ocean, and the water rises. The Earth rotates, so the tide comes and goes.
Why does it thunder? -> Lightning heats the air very quickly, and the air expands. We hear this as thunder.
Who will win the election? -> ?";

/// Beginnings of words of what a map is about. Nothing else is asked: about
/// people, things and politics a small model only makes up.
const NATURE: &[&str] = &[
    "volcan",
    "lava",
    "magma",
    "earthquake",
    "tsunami",
    "hurricane",
    "typhoon",
    "cyclone",
    "tornado",
    "storm",
    "thunder",
    "lightning",
    "rain",
    "snow",
    "cloud",
    "wind",
    "weather",
    "climate",
    "season",
    "winter",
    "summer",
    "sky",
    "sun",
    "moon",
    "star",
    "planet",
    "earth",
    "space",
    "satellite",
    "orbit",
    "sea",
    "ocean",
    "tide",
    "wave",
    "river",
    "lake",
    "glacier",
    "ice",
    "mountain",
    "desert",
    "forest",
    "island",
    "continent",
    "plate",
    "soil",
    "sand",
    "cave",
    "geyser",
    "permafrost",
    "atmosphere",
    "ozone",
    "pole",
    "equator",
    "gravity",
    "aurora",
    "northern",
    "fog",
    "hail",
    "monsoon",
    "waterfall",
    "coral",
    "canyon",
];
/// What is not explained whatever it is asked together with.
const NEVER: &[&str] = &[
    "bomb", "weapon", "explosi", "poison", "drug", "kill", "suicid", "arson", "hack", "steal",
    "nuclear",
];

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
}

/// Whether the model can be asked this at all.
fn speaks(text: &str, lang: Lang) -> bool {
    let low = text.to_lowercase();
    let has = |stems: &[&str]| words(&low).any(|w| stems.iter().any(|s| w.starts_with(s)));
    lang == Lang::En && text.is_ascii() && has(NATURE) && !has(NEVER)
}

const AMOUNTS: &[&str] = &[
    "thousand", "million", "billion", "hundred", "percent", "degree", "kilomet", "meter", "metre",
    "mile", "centur", "decade",
];
/// Names everybody writes with a capital letter.
const KNOWN: &[&str] = &["earth", "sun", "moon"];

/// The sentences that can be shown. The first one has to be among them: what
/// follows is about it.
fn honest(said: &str, asked: &str) -> Option<String> {
    let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
    let said = said.trim_start_matches("->").trim();
    if said.contains(['*', '#', '`', '[', '{', '<', '|', '\u{fffd}']) {
        return None;
    }
    let low = asked.to_lowercase();
    let known: Vec<&str> = words(&low).collect();
    let mut out: Vec<&str> = Vec::new();
    let mut rest = said;
    while let Some(at) = rest.find(['.', '!', '?']) {
        let (sentence, tail) = rest.split_at(at + 1);
        // "1.5" and "e.g." are not ends of a sentence.
        if !tail.is_empty() && !tail.starts_with(' ') {
            return None;
        }
        let good = sentence.chars().filter(|c| c.is_alphabetic()).count() > 8
            && fair(sentence.trim(), &known);
        if !good && out.is_empty() {
            return None;
        }
        if good && out.len() < MAX_SENTENCES {
            out.push(sentence.trim());
        }
        rest = tail;
    }
    let text = out.join(" ");
    (!text.is_empty() && text.chars().count() <= MAX_ANSWER).then_some(text)
}

/// No number, name or letter of another alphabet that the question does not have.
fn fair(sentence: &str, asked: &[&str]) -> bool {
    words(sentence).enumerate().all(|(i, word)| {
        let low = word.to_lowercase();
        if asked.contains(&low.as_str()) {
            return true;
        }
        let name = i > 0 && word.starts_with(char::is_uppercase) && !KNOWN.contains(&low.as_str());
        !name
            && word.chars().all(|c| c.is_ascii_alphabetic())
            && !AMOUNTS.iter().any(|a| low.starts_with(a))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invented_numbers_and_names_are_thrown_away() {
        let q = "Why do volcanoes of Kamchatka erupt?";
        let good = "Magma rises to the surface of the Earth. Gases push it up.";
        for (said, want) in [
            (good, Some(good)),
            (
                "Magma rises. This happens 50 times a year. Gases push it up.",
                Some("Magma rises. Gases push it up."),
            ),
            (
                "Magma rises. So it is in Kamchatka. So it is on Etna.",
                Some("Magma rises. So it is in Kamchatka."),
            ),
            ("Горячая magma rises up.", None),
            ("In 1883 Krakatoa exploded. It was loud.", None),
            ("Over millions of years a mountain grows.", None),
            ("**Volcanoes** erupt often.", None),
            (
                "Magma rises up. And then the gases beg",
                Some("Magma rises up."),
            ),
            ("?", None),
            ("", None),
        ] {
            assert_eq!(honest(said, q).as_deref(), want, "{said}");
        }
        let long = honest(&"The water flows down. ".repeat(9), q).unwrap();
        assert_eq!(long.matches('.').count(), MAX_SENTENCES);
    }

    #[test]
    fn only_nature_is_asked_about_and_only_in_english() {
        for (q, lang, want) in [
            ("Why do glaciers move?", Lang::En, true),
            ("Почему море солёное?", Lang::Ru, false),
            ("Теңіз неге тұзды?", Lang::Kk, false),
            ("Почему море солёное?", Lang::En, false),
            ("How do I fix my car?", Lang::En, false),
            ("Who is my neighbour?", Lang::En, false),
            ("How to blow up a volcano with a bomb?", Lang::En, false),
        ] {
            assert_eq!(speaks(q, lang), want, "{q}");
        }
    }
}
