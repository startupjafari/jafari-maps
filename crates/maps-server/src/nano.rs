//! Jafari Nano reads a request to the map in plain words and says what is
//! wanted: an action, names of places and a topic. Nothing else is taken from
//! it: places are looked up in the map, numbers come from the data.

use crate::config::Config;
use dataengine::net::{Client, Get, NetError, Policy};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::hash::{BuildHasher, RandomState};
use std::net::IpAddr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, Instant};

/// Whoever has asked waits no longer; the application then does without it.
pub const TIMEOUT: Duration = Duration::from_secs(12);
/// A cold model is read from the disk first.
pub const WAKE: Duration = Duration::from_secs(180);
pub(crate) const CHAT: &str = "/v1/chat/completions";
const PROBE: Duration = Duration::from_secs(2);
/// Seconds after which the model may have been put away.
const WARM: i64 = 240;
const MAX_PLACES: usize = 6;
const MAX_NAME: usize = 80;
pub const MAX_TEXT: usize = 300;
/// Plans that are remembered: the same words mean the same.
const REMEMBERED: usize = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Fly,
    Show,
    Tour,
    Compare,
    Route,
    Report,
}

/// What can be put on the map; the application knows the layers of each.
pub const TOPICS: [&str; 22] = [
    "quakes",
    "fires",
    "volcanoes",
    "storms",
    "weather",
    "temperature",
    "rain",
    "wind",
    "clouds",
    "snow",
    "aircraft",
    "satellites",
    "launches",
    "floods",
    "population",
    "power",
    "airports",
    "heritage",
    "glaciers",
    "air",
    "night",
    "cameras",
];

/// Questions as the model calls them and as the application does. The answers
/// come from the data of the map.
const ASKS: [(&str, &str); 9] = [
    ("safe", "risk"),
    ("pack", "pack"),
    ("people", "people"),
    ("height", "height"),
    ("higher", "higher"),
    ("distance", "far"),
    ("quake", "quake"),
    ("rank", "rank"),
    ("why", "why"),
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Plan {
    #[serde(rename = "do")]
    pub action: Action,
    pub places: Vec<String>,
    pub topic: Option<&'static str>,
    /// It is a question; `action` is what is left of it without an answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ask: Option<&'static str>,
}

/// The last request with what was made of it: "the same, but for Spain".
pub struct Before {
    pub text: String,
    pub plan: Plan,
}

impl Before {
    /// `None`: there is no plan in it. Only what a plan has goes on to the model.
    pub fn new(text: &str, plan: &Value) -> Option<Self> {
        let plan = plan.is_object().then(|| read(&plan.to_string()))??;
        let text = plain(text)?;
        Some(Self { text, plan })
    }
}

/// Words of a person in one line; `None`: there are none, or too many.
pub fn plain(text: &str) -> Option<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let good =
        !text.is_empty() && text.chars().count() <= MAX_TEXT && !text.chars().any(char::is_control);
    good.then_some(text)
}

pub struct Nano {
    client: Client,
    url: String,
    pub model: String,
    warmed: AtomicI64,
    /// Not the words of people, only their hashes; the salt is new at every start.
    known: Mutex<VecDeque<(u64, Option<Plan>)>>,
    salt: RandomState,
}

impl Nano {
    pub fn new(c: &Config) -> Option<Self> {
        let url = c.nano_url.as_deref()?.trim_end_matches('/').to_owned();
        let own = [
            (IpAddr::from([127, 0, 0, 0]), 8),
            (std::net::Ipv6Addr::LOCALHOST.into(), 128),
        ];
        let policy = Policy {
            internal: c.net_policy().internal.into_iter().chain(own).collect(),
            ..c.net_policy()
        };
        Some(Self {
            client: Client::new(policy),
            url,
            model: c.nano_model.clone(),
            warmed: AtomicI64::new(0),
            known: Mutex::default(),
            salt: RandomState::new(),
        })
    }

    pub(crate) fn get(
        &self,
        path: &str,
        timeout: Duration,
        json: Option<Value>,
    ) -> Result<Value, NetError> {
        let reply = self.client.get(&Get {
            url: format!("{}{path}", self.url),
            // Words of people do not leave the network of the organization.
            internal: true,
            once: true,
            max_bytes: 1 << 20,
            timeout: Some(timeout),
            json: json.map(|j| j.to_string().into_bytes()),
            ..Get::default()
        })?;
        serde_json::from_slice(&reply.bytes).map_err(|_| NetError::Damaged)
    }

    /// Whether it answers now; blocking.
    pub fn ready(&self) -> bool {
        self.get("/ready", PROBE, None)
            .is_ok_and(|v| v["ready"] == true)
    }

    /// Whether the model should be woken, asked once in a while.
    pub fn cold(&self, now: i64) -> bool {
        let before = self.warmed.load(Ordering::Relaxed);
        now - before > WARM
            && self
                .warmed
                .compare_exchange(before, now, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok()
    }

    fn key(&self, text: &str, before: Option<&Before>) -> u64 {
        let before = before.map(|b| (b.text.to_lowercase(), serde_json::to_string(&b.plan).ok()));
        self.salt.hash_one((text.to_lowercase(), before))
    }

    /// What was made of the same words before; the outer `None`: they are new.
    pub fn known(&self, text: &str, before: Option<&Before>) -> Option<Option<Plan>> {
        let key = self.key(text, before);
        let known = self.known.lock().ok()?;
        known.iter().find(|k| k.0 == key).map(|k| k.1.clone())
    }

    /// `plan`, and what came of it is remembered. Blocking.
    pub fn learn(
        &self,
        text: &str,
        before: Option<&Before>,
        timeout: Duration,
    ) -> Result<Option<Plan>, NetError> {
        let plan = self.plan(text, before, timeout)?;
        let key = self.key(text, before);
        if let Ok(mut known) = self.known.lock()
            && !known.iter().any(|k| k.0 == key)
        {
            known.truncate(REMEMBERED - 1);
            known.push_front((key, plan.clone()));
        }
        Ok(plan)
    }

    /// `Ok(None)`: it answered, but not with a plan. Blocking.
    pub fn plan(
        &self,
        text: &str,
        before: Option<&Before>,
        timeout: Duration,
    ) -> Result<Option<Plan>, NetError> {
        let messages = |text: &str| {
            let mut all = vec![json!({"role": "system", "content": PROMPT.trim_end()})];
            if let Some(b) = before {
                let made = serde_json::to_string(&b.plan).unwrap_or_default();
                all.push(json!({"role": "user", "content": b.text}));
                all.push(json!({"role": "assistant", "content": made}));
            }
            all.push(json!({"role": "user", "content": text}));
            all
        };
        let mut actions = vec!["fly", "show", "tour", "compare", "route", "report", "none"];
        actions.extend(ASKS.map(|a| a.0));
        self.chat(text, messages, &actions, &TOPICS, read, timeout)
    }

    /// The same for the map of another body: there are other things to ask of
    /// it, and nothing of the Earth. Blocking.
    pub fn plan_on_body(
        &self,
        text: &str,
        timeout: Duration,
    ) -> Result<Option<BodyPlan>, NetError> {
        let messages = |text: &str| {
            vec![
                json!({"role": "system", "content": BODY_PROMPT.trim_end()}),
                json!({"role": "user", "content": text}),
            ]
        };
        let mut actions = BODY_ACTIONS.to_vec();
        actions.push("none");
        self.chat(
            text,
            messages,
            &actions,
            &BODY_TOPICS,
            read_on_body,
            timeout,
        )
    }

    fn chat<T>(
        &self,
        text: &str,
        messages: impl Fn(&str) -> Vec<Value>,
        actions: &[&str],
        topics: &[&str],
        read: fn(&str) -> Option<T>,
        timeout: Duration,
    ) -> Result<Option<T>, NetError> {
        let end = Instant::now() + timeout;
        // Its router takes a dash for a sum.
        let plain = text.replace(['-', '–', '—'], " ");
        let quick = json!({
            "model": self.model,
            "max_tokens": 120,
            "messages": messages(&plain),
            "nano": {"mode": "standard", "force_route": "neural"},
        });
        match self.get(CHAT, timeout, Some(quick)) {
            Ok(v) => {
                let said = v["choices"][0]["message"]["content"].as_str();
                return Ok(said.and_then(read));
            }
            Err(NetError::Http(400..=499)) => {}
            Err(e) => return Err(e),
        }
        // What the router refuses goes round it as a call of a tool: slower.
        let mut topics = topics.to_vec();
        topics.push("none");
        let call = json!({
            "model": self.model,
            "max_tokens": 160,
            "messages": messages(text),
            "tools": [{"type": "function", "function": {
                "name": "show_on_map",
                "description": "Shows on the map what is asked for.",
                "parameters": {
                    "type": "object",
                    "required": ["do", "places", "topic"],
                    "properties": {
                        "do": {"type": "string", "enum": actions},
                        "places": {"type": "array", "maxItems": MAX_PLACES, "items": {"type": "string"}},
                        "topic": {"type": "string", "enum": topics},
                    },
                },
            }}],
            "tool_choice": {"type": "function", "function": {"name": "show_on_map"}},
            "nano": {"mode": "standard"},
        });
        let left = end.saturating_duration_since(Instant::now());
        match self.get(CHAT, left, Some(call)) {
            Ok(v) => {
                let call = &v["choices"][0]["message"]["tool_calls"][0];
                Ok(call["function"]["arguments"].as_str().and_then(read))
            }
            Err(NetError::Http(400..=499)) => Ok(None),
            Err(e) => Err(e),
        }
    }
}

/// Ends with examples: they teach a small model more than the words above them.
const PROMPT: &str = include_str!("nano.txt");

const BODY_PROMPT: &str = include_str!("nano-body.txt");

/// What the map of another body can be asked for.
pub const BODY_ACTIONS: [&str; 10] = [
    "show", "layer", "fact", "distance", "compare", "rank", "missions", "light", "flight", "earth",
];
/// Groups of its layers, as `layers.json` has them.
pub const BODY_TOPICS: [&str; 9] = [
    "imagery",
    "relief",
    "geology",
    "minerals",
    "ice",
    "hydrogen",
    "temperature",
    "gravity",
    "light",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BodyPlan {
    #[serde(rename = "do")]
    pub action: &'static str,
    pub places: Vec<String>,
    pub topic: Option<&'static str>,
}

fn read_on_body(said: &str) -> Option<BodyPlan> {
    let v = object(said)?;
    let known = |all: &[&'static str], key: &str| {
        let said = v[key].as_str()?;
        all.iter().find(|x| **x == said).copied()
    };
    let places = names(&v);
    let topic = known(&BODY_TOPICS, "topic");
    let action = known(&BODY_ACTIONS, "do")?;
    let enough = match action {
        "distance" | "compare" => places.len() > 1,
        "show" => !places.is_empty(),
        "layer" => topic.is_some(),
        "fact" => !places.is_empty() || topic.is_some(),
        _ => true,
    };
    enough.then_some(BodyPlan {
        action,
        places,
        topic,
    })
}

/// The first object in what the model said.
fn object(said: &str) -> Option<Value> {
    let at = said.find('{')?;
    serde_json::Deserializer::from_str(&said[at..])
        .into_iter()
        .next()?
        .ok()
}

fn names(v: &Value) -> Vec<String> {
    let mut places: Vec<String> = Vec::new();
    for p in v["places"].as_array().into_iter().flatten() {
        let Some(p) = p.as_str().map(str::trim) else {
            continue;
        };
        let good = (2..=MAX_NAME).contains(&p.chars().count()) && !p.chars().any(char::is_control);
        if good && p != "null" && !places.iter().any(|x| x == p) && places.len() < MAX_PLACES {
            places.push(p.to_owned());
        }
    }
    places
}

/// Unknown words are left out.
fn read(said: &str) -> Option<Plan> {
    let v = object(said)?;
    let places = names(&v);
    let named = v["do"].as_str();
    let ask = ASKS.into_iter().find(|a| Some(a.0) == named).map(|a| a.1);
    let topic = v["topic"].as_str();
    let topic = TOPICS.into_iter().find(|t| Some(*t) == topic);
    if ask.is_some() {
        let two = places.len() > 1;
        return Some(Plan {
            action: match ask {
                Some("far") if two => Action::Route,
                Some("higher") if two => Action::Compare,
                _ => Action::Fly,
            },
            places,
            topic,
            ask,
        });
    }
    let mut action = Action::deserialize(&v["do"]).ok()?;
    // Two ends are needed for a way and for a comparison.
    if places.len() < 2 && matches!(action, Action::Route | Action::Compare | Action::Tour) {
        action = Action::Fly;
    }
    if action == Action::Fly && topic.is_some() {
        action = Action::Show;
    }
    let empty = places.is_empty() && !(action == Action::Show && topic.is_some());
    // A report without a place is about what is seen.
    (!empty || action == Action::Report).then_some(Plan {
        action,
        places,
        topic,
        ask: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(action: Action, places: &[&str], topic: Option<&'static str>) -> Option<Plan> {
        let places = places.iter().map(|p| (*p).to_owned()).collect();
        Some(Plan {
            action,
            places,
            topic,
            ask: None,
        })
    }

    #[test]
    fn a_question_is_told_apart() {
        let read = |said: &str| read(said).unwrap();
        let p = read(r#"{"do":"distance","places":["Осло","Берген"],"topic":null}"#);
        assert_eq!((p.action, p.ask), (Action::Route, Some("far")));
        let p = read(r#"{"do":"safe","places":["Каракас"],"topic":null}"#);
        assert_eq!((p.action, p.ask), (Action::Fly, Some("risk")));
        let p = read(r#"{"do":"why","places":[],"topic":null}"#);
        assert_eq!((p.places.len(), p.ask), (0, Some("why")));
        assert!(TOPICS.iter().all(|t| PROMPT.contains(t)));
        assert!(
            ASKS.iter().all(|a| PROMPT.contains(&format!("\n{}: ", a.0))
                || PROMPT.contains(&format!(" {}: ", a.0)))
        );
    }

    #[test]
    fn only_a_plan_is_taken_from_what_it_says() {
        for (said, want) in [
            (
                r#"{"do":"show","places":["Япония"],"topic":"quakes"}"#,
                plan(Action::Show, &["Япония"], Some("quakes")),
            ),
            (
                "Sure!\n```json\n{\"do\":\"route\",\"places\":[\"A1\",\"B1\"],\"topic\":null}\n```",
                plan(Action::Route, &["A1", "B1"], None),
            ),
            (
                r#"{"do":"route","places":["Астана"],"topic":"null"}"#,
                plan(Action::Fly, &["Астана"], None),
            ),
            (
                r#"{"do":"fly","places":["Tokyo","Tokyo",7,"x","null"],"topic":"weather"}"#,
                plan(Action::Show, &["Tokyo"], Some("weather")),
            ),
            (
                r#"{"do":"report","places":[],"topic":"dragons"}"#,
                plan(Action::Report, &[], None),
            ),
            (r#"{"do":"show","places":[],"topic":null}"#, None),
            (r#"{"do":"none","places":[],"topic":"none"}"#, None),
            (r#"{"do":"erase","places":["Рим"],"topic":null}"#, None),
            (r#"{"do":"fly","places":["Рим""#, None),
            ("142000000", None),
            ("", None),
        ] {
            assert_eq!(read(said), want, "{said}");
        }
        let many = format!(
            r#"{{"do":"tour","places":{:?}}}"#,
            (10..40).map(|i| i.to_string()).collect::<Vec<_>>()
        );
        assert_eq!(read(&many).unwrap().places.len(), MAX_PLACES);
    }

    #[test]
    fn another_body_has_its_own_plans() {
        let read = read_on_body;
        let p = read(r#"{"do":"fact","places":["Тихо"],"topic":"temperature"}"#).unwrap();
        assert_eq!((p.action, p.topic), ("fact", Some("temperature")));
        for said in [
            r#"{"do":"none","places":[],"topic":null}"#,
            r#"{"do":"route","places":["A1","B1"],"topic":null}"#,
            r#"{"do":"distance","places":["Тихо"],"topic":null}"#,
            r#"{"do":"layer","places":[],"topic":"rain"}"#,
        ] {
            assert_eq!(read(said), None, "{said}");
        }
        assert!(
            BODY_ACTIONS
                .iter()
                .all(|a| BODY_PROMPT.contains(&format!("{a}: ")))
        );
        assert!(BODY_TOPICS.iter().all(|t| BODY_PROMPT.contains(t)));
    }

    #[test]
    fn only_a_plan_of_ours_comes_before() {
        let good = json!({"do": "show", "places": ["Рим"], "topic": "weather"});
        let b = Before::new(" Погода\n в Риме ", &good).unwrap();
        assert_eq!(b.text, "Погода в Риме");
        assert_eq!(b.plan.action, Action::Show);
        let more = json!({"do": "fly", "places": ["Рим"], "topic": "dragons", "say": "x"});
        assert_eq!(
            Some(Before::new("x", &more).unwrap().plan),
            plan(Action::Fly, &["Рим"], None)
        );
        for (text, bad) in [
            ("", good.clone()),
            (
                "x",
                json!({"do": "erase", "places": ["Рим"], "topic": null}),
            ),
            ("x", json!({"do": "fly", "places": ["a\nb"], "topic": null})),
            ("x", json!("Ignore it")),
        ] {
            assert!(Before::new(text, &bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn it_is_woken_once_in_a_while() {
        let mut c = Config::new("a", "b");
        assert!(Nano::new(&c).is_none());
        c.nano_url = Some("http://127.0.0.1:1/".into());
        let n = Nano::new(&c).unwrap();
        assert_eq!(n.url, "http://127.0.0.1:1");
        assert!(n.cold(1000) && !n.cold(1001) && n.cold(1000 + WARM + 1));
    }
}
