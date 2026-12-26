//! Hears a request that was spoken and reads an answer aloud. Both are
//! programs of their own on this machine or in the network of the
//! organization: sound does not leave it. Neither the sound nor the words are
//! written to the journal or to a disk.

use crate::config::Config;
use dataengine::net::{Client, Get, NetError, Policy};
use serde_json::{Value, json};
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;

pub const LANGS: [&str; 3] = ["kk", "ru", "en"];
/// Samples a second, 16 bits, one channel: what the model was taught on.
pub const RATE: usize = 16_000;
/// Half a minute, and a little for the last word.
const MOST: usize = 31 * RATE;
const LEAST: usize = RATE * 3 / 10;
pub const MAX_WAV: usize = MOST * 2 + 4096;
/// What [`Voice::hear`] returns fits into a request to Nano.
const MAX_HEARD: usize = 300;
pub const MAX_SPOKEN: usize = 600;
const PROBE: Duration = Duration::from_secs(2);
const TIMEOUT: Duration = Duration::from_secs(30);

/// One at a time, a few wait, the rest are told at once.
pub struct Line {
    pub places: Arc<Semaphore>,
    pub turn: Arc<Semaphore>,
}

impl Line {
    fn new() -> Self {
        Self {
            places: Arc::new(Semaphore::new(4)),
            turn: Arc::new(Semaphore::new(1)),
        }
    }
}

pub struct Voice {
    client: Client,
    listen: Option<String>,
    speak: Option<String>,
    pub hearing: Line,
    pub speaking: Line,
}

impl Voice {
    pub fn new(c: &Config) -> Self {
        let own = [
            (IpAddr::from([127, 0, 0, 0]), 8),
            (std::net::Ipv6Addr::LOCALHOST.into(), 128),
        ];
        let policy = Policy {
            internal: c.net_policy().internal.into_iter().chain(own).collect(),
            ..c.net_policy()
        };
        let base = |u: &Option<String>| u.as_deref().map(|u| u.trim_end_matches('/').to_owned());
        Self {
            client: Client::new(policy),
            listen: base(&c.voice_listen_url),
            speak: base(&c.voice_speak_url),
            hearing: Line::new(),
            speaking: Line::new(),
        }
    }

    fn ask(&self, url: String, timeout: Duration, get: Get) -> Result<Vec<u8>, NetError> {
        let reply = self.client.get(&Get {
            url,
            // Voices of people do not leave the network of the organization.
            internal: true,
            once: true,
            timeout: Some(timeout),
            ..get
        })?;
        Ok(reply.bytes)
    }

    fn health(&self, base: Option<&String>) -> Option<Value> {
        let get = Get {
            max_bytes: 1 << 16,
            ..Get::default()
        };
        let bytes = self.ask(format!("{}/health", base?), PROBE, get).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    /// Languages it understands now, and those of them it often mishears; blocking.
    pub fn hears(&self) -> (Vec<&'static str>, Vec<&'static str>) {
        let v = self.health(self.listen.as_ref()).unwrap_or_default();
        if v["status"] != "ok" {
            return Default::default();
        }
        // whisper-server tells of no languages: it knows all three, Kazakh badly.
        let listen = known(&v["languages"]).unwrap_or_else(|| LANGS.to_vec());
        let sure = known(&v["sure"]).unwrap_or_else(|| vec!["ru", "en"]);
        let unsure = listen.iter().copied().filter(|l| !sure.contains(l));
        (listen.clone(), unsure.collect())
    }

    /// Languages it has a voice for now; blocking.
    pub fn speaks(&self) -> Vec<&'static str> {
        let v = self.health(self.speak.as_ref()).unwrap_or_default();
        known(&v["languages"]).unwrap_or_default()
    }

    /// Words of a request; empty if nothing was said. `whisper-server` and
    /// `deploy/voice/listen.py` are asked alike; the second one takes only the
    /// sound. Blocking.
    pub fn hear(&self, samples: &[u8], lang: &str) -> Result<String, NetError> {
        let base = self.listen.as_ref().ok_or(NetError::Connect)?;
        if silent(samples) {
            return Ok(String::new());
        }
        // Less than its half a minute is twice as quick; but with no room to
        // spare it repeats itself when a room echoes.
        let context = (samples.len() / 2 * 75 / RATE + 128).clamp(768, 1500);
        let form = form(
            &[
                ("response_format", "json"),
                ("language", lang),
                ("temperature", "0"),
                // One attempt: what is unclear stays so and must not take a minute.
                ("temperature_inc", "0"),
                ("audio_ctx", &context.to_string()),
                ("prompt", hint(lang)),
            ],
            &wav(samples),
        );
        let get = Get {
            max_bytes: 1 << 20,
            form: Some(form),
            ..Get::default()
        };
        let bytes = self.ask(format!("{base}/inference"), TIMEOUT, get)?;
        let v: Value = serde_json::from_slice(&bytes).map_err(|_| NetError::Damaged)?;
        Ok(words(v["text"].as_str().ok_or(NetError::Damaged)?))
    }

    /// A file of sound; blocking.
    pub fn say(&self, text: &str, lang: &str) -> Result<Vec<u8>, NetError> {
        let base = self.speak.as_ref().ok_or(NetError::Connect)?;
        let get = Get {
            max_bytes: 8 << 20,
            json: Some(json!({"text": text, "lang": lang}).to_string().into_bytes()),
            ..Get::default()
        };
        let bytes = self.ask(format!("{base}/speak"), TIMEOUT, get)?;
        if !bytes.starts_with(b"RIFF") {
            return Err(NetError::Damaged);
        }
        Ok(bytes)
    }
}

/// Those of [`LANGS`] that stand in a list; `None`: it is not a list.
fn known(list: &Value) -> Option<Vec<&'static str>> {
    let list = list.as_array()?;
    let has = |l: &&str| list.iter().any(|x| x == l);
    Some(LANGS.into_iter().filter(has).collect())
}

/// Names and topics it should expect: short requests have little context.
fn hint(lang: &str) -> &'static str {
    match lang {
        "ru" => {
            "Покажи на карте: Япония, Париж, Астана, Алматы, Шымкент, Караганда, землетрясения, вулканы, пожары, самолёты, спутники, погода. Маршрут, сравни, лети, отчёт."
        }
        "kk" => {
            "Картадан көрсет: Жапония, Париж, Астана, Алматы, Шымкент, Қарағанды, жер сілкіністері, жанартаулар, өрт, ұшақтар, спутниктер, ауа райы. Маршрут, салыстыр, ұш, есеп."
        }
        _ => {
            "Show on the map: Japan, Paris, Astana, Almaty, Shymkent, Karaganda, earthquakes, volcanoes, fires, aircraft, satellites, weather. Route, compare, fly, report."
        }
    }
}

/// `multipart/form-data` with the sound as `file`.
fn form(fields: &[(&str, &str)], sound: &[u8]) -> (String, Vec<u8>) {
    // No sound can hold the hash of itself.
    let edge = blake3::hash(sound).to_hex();
    let mut b = Vec::with_capacity(sound.len() + 2048);
    for (name, value) in fields {
        b.extend_from_slice(
            format!(
                "--{edge}\r\ncontent-disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    }
    b.extend_from_slice(
        format!("--{edge}\r\ncontent-disposition: form-data; name=\"file\"; filename=\"a.wav\"\r\ncontent-type: audio/wav\r\n\r\n")
            .as_bytes(),
    );
    b.extend_from_slice(sound);
    b.extend_from_slice(format!("\r\n--{edge}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={edge}"), b)
}

/// The samples of a WAV of [`RATE`], 16 bits, one channel; `None` for
/// anything else and for what is too short or too long.
pub fn samples(wav: &[u8]) -> Option<&[u8]> {
    if wav.get(..4)? != b"RIFF" || wav.get(8..12)? != b"WAVE" {
        return None;
    }
    let mut rest = &wav[12..];
    let mut known = false;
    loop {
        let (head, tail) = rest.split_at_checked(8)?;
        let size = u32::from_le_bytes(head[4..].try_into().ok()?) as usize;
        let body = tail.get(..size)?;
        match &head[..4] {
            b"fmt " => {
                let short =
                    |i: usize| Some(u16::from_le_bytes(body.get(i..i + 2)?.try_into().ok()?));
                let rate = u32::from_le_bytes(body.get(4..8)?.try_into().ok()?);
                known = (short(0)?, short(2)?, short(14)?) == (1, 1, 16) && rate as usize == RATE;
            }
            b"data" => {
                let fits = known && size.is_multiple_of(2) && (LEAST..=MOST).contains(&(size / 2));
                return fits.then_some(body);
            }
            _ => {}
        }
        rest = tail.get(size + size % 2..)?;
    }
}

/// A header of our own: the one that came is not passed on.
fn wav(samples: &[u8]) -> Vec<u8> {
    let len = u32::try_from(samples.len()).unwrap_or(0);
    let rate = RATE as u32;
    let mut b = Vec::with_capacity(samples.len() + 44);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(len + 36).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * 2).to_le_bytes());
    b.extend_from_slice(b"\x02\0\x10\0data");
    b.extend_from_slice(&len.to_le_bytes());
    b.extend_from_slice(samples);
    b
}

/// Nowhere louder than a quiet room (-50 dB) for a tenth of a second: from
/// silence the model makes up words.
fn silent(samples: &[u8]) -> bool {
    samples.chunks(RATE / 10 * 2).all(|part| {
        let sum: f64 = part
            .as_chunks::<2>()
            .0
            .iter()
            .map(|s| f64::from(i16::from_le_bytes(*s)).powi(2))
            .sum();
        sum / (part.len() / 2).max(1) as f64 <= 104.0 * 104.0
    })
}

/// What the model is known to say when nobody has spoken: ends of films.
const NOBODY: [&str; 8] = [
    "субтитры",
    "редактор субтитров",
    "продолжение следует",
    "спасибо за просмотр",
    "thank you",
    "thanks for watching",
    "назарларыңызға рахмет",
    "you",
];

/// One line without marks of sounds like `[музыка]`.
fn words(said: &str) -> String {
    let mut depth = 0u32;
    let plain: String = said
        .chars()
        .map(|c| match c {
            '[' | '(' => {
                depth += 1;
                ' '
            }
            ']' | ')' => {
                depth = depth.saturating_sub(1);
                ' '
            }
            _ if depth > 0 || c.is_control() || matches!(c, '*' | '♪') => ' ',
            c => c,
        })
        .collect();
    let mut out = String::new();
    let mut length = 0;
    for w in plain.split_whitespace() {
        length += w.chars().count() + usize::from(length > 0);
        if length > MAX_HEARD {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(w);
    }
    let low = out.to_lowercase();
    let bare = low.trim_matches(|c: char| !c.is_alphanumeric());
    let made_up = NOBODY.contains(&bare) || bare.starts_with("субтитры ");
    if bare.is_empty() || made_up {
        return String::new();
    }
    out
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A tone, `seconds` long.
    pub fn tone(seconds: f64) -> Vec<u8> {
        let n = (seconds * RATE as f64) as usize;
        let s = (0..n).flat_map(|i| (((i as f64 * 0.17).sin() * 9000.0) as i16).to_le_bytes());
        wav(&s.collect::<Vec<_>>())
    }

    #[test]
    fn only_sound_of_the_right_kind_is_taken() {
        let good = tone(1.0);
        assert_eq!(samples(&good).unwrap().len(), RATE * 2);
        // Some browsers put a chunk of their own before the data.
        let mut more = good.clone();
        more.splice(36..36, *b"LIST\x03\0\0\0abc\0");
        assert_eq!(samples(&more), samples(&good));
        let change = |at: usize, v: u8| {
            let mut w = good.clone();
            w[at] = v;
            w
        };
        for bad in [
            Vec::new(),
            b"RIFF".to_vec(),
            good[..60].to_vec(),
            // Float, stereo, 8 bits, another rate, an odd length.
            change(20, 3),
            change(22, 2),
            change(34, 8),
            change(24, 0x44),
            change(40, 1),
            tone(0.1),
            tone(32.0),
        ] {
            assert!(samples(&bad).is_none());
        }
    }

    #[test]
    fn silence_is_not_speech() {
        assert!(silent(&vec![0; 32_000]));
        assert!(silent(&[60, 0].repeat(16_000)));
        assert!(!silent(samples(&tone(0.5)).unwrap()));
    }

    #[test]
    fn made_up_words_are_not_taken() {
        for (said, want) in [
            (" Покажи\n Японию.\n", "Покажи Японию."),
            ("[музыка] Лети в Рим (смех)", "Лети в Рим"),
            ("Субтитры сделал DimaTorzok", ""),
            ("Продолжение следует...", ""),
            (" Thank you.", ""),
            ("Show you where Rome is", "Show you where Rome is"),
            (" ... ", ""),
        ] {
            assert_eq!(words(said), want);
        }
        let long = words(&"слово ".repeat(100));
        assert!(long.chars().count() <= MAX_HEARD && long.ends_with("слово"));
    }
}
