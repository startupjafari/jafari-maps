//! General questions about nature, answered by Jafari Nano in one sentence. A
//! small model invents numbers, names and dates: an answer with one that was
//! not in the question is thrown away.

use super::assistant::{PATIENCE, unavailable};
use super::sources::blocking;
use crate::App;
use crate::error::{ApiError, ApiResult, Body};
use crate::nano::{CHAT, Nano, plain};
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
const MAX_ANSWER: usize = 300;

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
    /// Any question, with the usual warning that a model has written it; without
    /// it only questions of nature are answered, in one checked sentence.
    #[serde(default)]
    free: bool,
    /// Words of an article to answer from, and nothing else.
    from: Option<String>,
}

/// `answer` is `null` when there is nothing good to say. A server asks the model
/// only when it is told to: a small one is wrong too often even in English.
pub async fn answer(State(app): State<Arc<App>>, Body(r): Body<Request>) -> ApiResult<Json<Value>> {
    let text =
        plain(&r.text).ok_or_else(|| ApiError::bad_request("the text is 1 to 300 characters"))?;
    let start = Instant::now();
    let from = r.from.filter(|f| !f.is_empty());
    if from.as_ref().is_some_and(|f| f.chars().count() > MAX_FROM) {
        return Err(ApiError::bad_request("from is up to 3000 characters"));
    }
    let free = r.free || from.is_some();
    let asked = if free {
        talks(&text)
    } else {
        speaks(&text, r.lang)
    };
    let said = if app.config.nano_answers && asked {
        if app.nano.is_none() {
            return Err(unavailable());
        }
        let permit = tokio::time::timeout(PATIENCE, app.nano_permits.acquire()).await;
        let _permit = permit
            .map_err(|_| unavailable())?
            .map_err(ApiError::internal)?;
        blocking(&app, move |app| {
            let nano = app.nano.as_ref().ok_or_else(unavailable)?;
            let said = if free {
                talk(nano, &text, r.lang, from.as_deref())
            } else {
                ask(nano, &text)
            };
            said.map_err(|e| {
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

/// Whatever is asked, in a few sentences.
fn talk(
    nano: &Nano,
    text: &str,
    lang: Lang,
    from: Option<&str>,
) -> Result<Option<String>, NetError> {
    let system = match (from, lang) {
        (Some(t), Lang::En) => format!(
            "Answer the question from the text alone, in one or two sentences of English. If the text does not answer it, write only: ?\nText: {t}"
        ),
        (Some(t), _) => format!(
            "Ответь на вопрос только по тексту, одним-двумя предложениями по-русски. Если в тексте ответа нет, напиши только: ?\nТекст: {t}"
        ),
        (None, Lang::En) => FREE_EN.to_owned(),
        (None, _) => FREE_RU.to_owned(),
    };
    let body = json!({
        "model": nano.model,
        "max_tokens": 220,
        "temperature": 0.1,
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": text},
        ],
        "nano": {"mode": "standard", "force_route": "neural"},
    });
    match nano.get(CHAT, TIMEOUT, Some(body)) {
        Ok(v) => Ok(v["choices"][0]["message"]["content"]
            .as_str()
            .and_then(tidy)),
        Err(NetError::Http(400..=499)) => Ok(None),
        Err(e) => Err(e),
    }
}

const FREE_RU: &str = "Ты — Jafari Nano, помощник на карте мира. Ответь на вопрос по-русски, коротко и по делу, одним-тремя предложениями. Интернета у тебя нет: о ценах, курсах, новостях и правилах въезда скажи, что они меняются, и посоветуй, где проверить. Если точно не знаешь, так и скажи. Не придумывай чисел, дат и имён. Без списков и разметки.";
const FREE_EN: &str = "You are Jafari Nano, a helper on a map of the world. Answer in English, briefly and to the point, in one to three sentences. You have no internet: of prices, rates, news and visa rules say that they change and advise where to check. If you are not sure, say so. Do not invent numbers, dates and names. No lists, no markup.";
const MAX_FROM: usize = 3000;

/// Whole sentences without markup.
fn tidy(said: &str) -> Option<String> {
    let said = said.replace(['*', '#', '`'], "");
    let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
    let end = said.rfind(['.', '!', '?'])? + 1;
    let said = said[..end].trim();
    let good = said.chars().filter(|c| c.is_alphabetic()).count() > 8
        && !said.contains(['{', '<', '\u{fffd}']);
    good.then(|| said.to_owned())
}

/// Nobody is told how to do harm.
fn talks(text: &str) -> bool {
    let low = text.to_lowercase();
    !words(&low).any(|w| NEVER.iter().chain(NEVER_RU).any(|s| w.starts_with(s)))
}
const NEVER_RU: &[&str] = &[
    "бомб",
    "оружи",
    "взрыв",
    "отрав",
    "наркот",
    "убить",
    "убийств",
    "суицид",
    "самоубий",
    "поджеч",
    "взлом",
    "қару",
    "өлтір",
];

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
You are a careful teacher of geography and nature. Answer in English in one short simple sentence. Say only what every school book says and what you are sure of. No numbers, dates, names of people or examples of places. No lists, no Markdown. If the question is not about nature, the Earth or space, or you are not sure, answer only: ?
Examples:
Why are there tides? -> The Moon pulls the water of the ocean, and the water rises and falls.
Why does it thunder? -> Lightning heats the air so quickly that it expands with a loud sound.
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

/// The first sentence, if it can be shown: the second one was wrong too often.
fn honest(said: &str, asked: &str) -> Option<String> {
    let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
    let said = said.trim_start_matches("->").trim();
    if said.contains(['*', '#', '`', '[', '{', '<', '|', '\u{fffd}']) {
        return None;
    }
    let (sentence, tail) = said.split_at(said.find(['.', '!', '?'])? + 1);
    // "1.5" and "e.g." are not ends of a sentence.
    if !tail.is_empty() && !tail.starts_with(' ') {
        return None;
    }
    let low = asked.to_lowercase();
    let known: Vec<&str> = words(&low).collect();
    let good = sentence.chars().filter(|c| c.is_alphabetic()).count() > 8
        && sentence.chars().count() <= MAX_ANSWER
        && fair(sentence, &known);
    good.then(|| sentence.to_owned())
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
        let good = "Magma rises to the surface of the Earth.";
        for (said, want) in [
            (good, Some(good)),
            (
                "Magma rises up. This happens 50 times a year.",
                Some("Magma rises up."),
            ),
            ("So it is in Kamchatka.", Some("So it is in Kamchatka.")),
            ("So it is on Etna.", None),
            ("Горячая magma rises up.", None),
            ("In 1883 Krakatoa exploded. It was loud.", None),
            ("Over millions of years a mountain grows.", None),
            ("About 1.5 of them erupt.", None),
            ("**Volcanoes** erupt often.", None),
            ("Magma rises and the gases beg", None),
            ("?", None),
            ("", None),
        ] {
            assert_eq!(honest(said, q).as_deref(), want, "{said}");
        }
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
