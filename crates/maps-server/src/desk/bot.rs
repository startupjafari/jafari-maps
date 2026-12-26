//! Jafari Nano in Telegram: answers in the chats of a channel for which the
//! administrator has turned it on. It asks for new messages itself, so the
//! server need not be reached from outside.

use super::Skill;
use super::reply::{Asker, reply};
use super::words::Lang;
use crate::App;
use crate::nano::plain;
use crate::outbox::store::{Channel, Target};
use crate::outbox::telegram::Telegram;
use crate::serve;
use crate::store::{Reader, Role, now};
use dataengine::net::NetError;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;

/// Telegram holds the question for messages open for so long, seconds. A stop
/// of the server waits for it.
const HOLD: u64 = 5;
/// Between looks at the settings, and after a failure.
const PAUSE: Duration = Duration::from_secs(5);
const AFTER_FAILURE: Duration = Duration::from_secs(30);
/// Nobody waits for an answer to an older message any more, seconds.
const OLD: i64 = 600;
/// Answers to one chat in a minute.
const PER_MIN: u32 = 20;

#[derive(Debug, PartialEq, Eq)]
struct Letter {
    chat: i64,
    text: String,
}

/// The next offset and the messages to answer. In a group only what is
/// written to the bot comes here, unless its owner has decided otherwise.
fn letters(updates: &Value, t: i64) -> (Option<i64>, Vec<Letter>) {
    let all = updates.as_array().map(Vec::as_slice).unwrap_or_default();
    let next = all.iter().filter_map(|u| u["update_id"].as_i64()).max();
    let read = |u: &Value| {
        let m = &u["message"];
        let fresh = m["date"].as_i64().is_some_and(|d| t - d < OLD);
        // Another bot must not start a talk without an end.
        if !fresh || m["from"]["is_bot"] == true {
            return None;
        }
        let words = m["text"].as_str()?.split_whitespace();
        // "@our_bot weather in Astana", "/ask@our_bot weather in Astana".
        let words = words.filter(|w| !w.starts_with('@'));
        let mut words = words.peekable();
        if words.peek().is_some_and(|w| w.starts_with('/')) {
            let command = words.next().unwrap_or_default();
            if words.peek().is_none() {
                // "/start" and "/help": what can be asked is told.
                return Some(Letter {
                    chat: m["chat"]["id"].as_i64()?,
                    text: command.to_owned(),
                });
            }
        }
        Some(Letter {
            chat: m["chat"]["id"].as_i64()?,
            text: plain(&words.collect::<Vec<_>>().join(" "))?,
        })
    };
    (next.map(|n| n + 1), all.iter().filter_map(read).collect())
}

type Answered = HashMap<i64, (i64, u32)>;

/// Not more than [`PER_MIN`] answers to a chat.
fn may(answered: &mut Answered, chat: i64, t: i64) -> bool {
    let minute = t / 60;
    let e = answered.entry(chat).or_insert((minute, 0));
    if e.0 != minute {
        *e = (minute, 0);
    }
    e.1 += 1;
    e.1 <= PER_MIN
}

/// A question to Telegram off the async threads.
async fn call(
    app: &Arc<App>,
    c: &Arc<Channel>,
    work: impl FnOnce(&Telegram) -> Result<Value, NetError> + Send + 'static,
) -> Result<Value, NetError> {
    let (app, c) = (app.clone(), c.clone());
    let done = tokio::task::spawn_blocking(move || match &c.data.to {
        Target::Telegram(to) => work(&Telegram::new(&app.outbox.client, to)),
        _ => Err(NetError::Damaged),
    });
    done.await.unwrap_or(Err(NetError::Damaged))
}

/// One look for messages, and the answers to them; the next offset.
async fn round(
    app: &Arc<App>,
    org: &str,
    c: &Arc<Channel>,
    offset: Option<i64>,
    answered: &mut Answered,
) -> Result<Option<i64>, NetError> {
    let ask = json!({"timeout": HOLD, "offset": offset, "allowed_updates": ["message"]});
    let hold = Duration::from_secs(HOLD + 10);
    let updates = call(app, c, move |t| t.call_for("getUpdates", &ask, hold)).await?;
    let (next, letters) = letters(&updates, now());
    for l in letters {
        let allowed = matches!(&c.data.to, Target::Telegram(to) if to.chats.contains(&l.chat));
        // Whoever else finds the bot gets nothing, not even a refusal.
        if !allowed || !may(answered, l.chat, now()) {
            continue;
        }
        let command = l.text.starts_with('/');
        let lang = if command {
            Lang::from_code(&c.data.lang).unwrap_or(Lang::En)
        } else {
            Lang::of(&l.text)
        };
        let who = Asker {
            org: org.to_owned(),
            // A chat stands for the lowest role: nobody knows who reads it.
            reader: Reader {
                role: Role::Viewer,
                user: None,
            },
            closed: match app.rules_of(Some(org)).await {
                Ok(r) => Skill::ALL
                    .into_iter()
                    .filter(|s| !r.allows(*s, Some(Role::Viewer)))
                    .collect(),
                Err(_) => Skill::ALL.to_vec(),
            },
        };
        let text = if command { "?" } else { &l.text };
        let said = match reply(app, &who, text, lang).await {
            Ok(r) if app.config.public_url.is_some() && r.topic.is_some() => {
                format!("{}\n{}", r.text, r.link(app, text))
            }
            Ok(r) => r.text,
            Err(e) => {
                tracing::warn!(code = e.code, "cannot answer in Telegram");
                continue;
            }
        };
        let chat = l.chat;
        call(app, c, move |t| t.send(chat, &said).map(|()| Value::Null)).await?;
    }
    // Without new messages the offset stays.
    Ok(next.or(offset))
}

/// Talks in one channel until it is turned off or changed.
async fn talk(app: Arc<App>, org: String, c: Arc<Channel>, mut stop: watch::Receiver<bool>) {
    let (mut offset, mut answered) = (None, Answered::new());
    loop {
        let done = tokio::select! {
            r = round(&app, &org, &c, offset, &mut answered) => r,
            () = serve::stopped(&mut stop) => return,
        };
        match done {
            Ok(next) => offset = next,
            Err(e) => {
                tracing::warn!(channel = %c.id, code = %e.code(), "Telegram does not answer");
                tokio::select! {
                    () = tokio::time::sleep(AFTER_FAILURE) => {}
                    () = serve::stopped(&mut stop) => return,
                }
            }
        }
    }
}

/// Keeps a talk for every channel that has one.
pub async fn run(app: Arc<App>, mut stop: watch::Receiver<bool>) {
    let mut talks: HashMap<String, (i64, tokio::task::JoinHandle<()>)> = HashMap::new();
    loop {
        match app.bots().await {
            Ok(on) => {
                talks.retain(|id, (version, task)| {
                    let same = on.iter().any(|(_, c)| c.id == *id && c.updated == *version);
                    if !same || task.is_finished() {
                        task.abort();
                        return false;
                    }
                    true
                });
                for (org, c) in on {
                    let (id, version) = (c.id.clone(), c.updated);
                    talks.entry(id).or_insert_with(|| {
                        let work = talk(app.clone(), org, Arc::new(c), stop.clone());
                        (version, tokio::spawn(work))
                    });
                }
            }
            Err(e) => tracing::error!(code = e.code, "cannot read the channels"),
        }
        tokio::select! {
            () = tokio::time::sleep(PAUSE.min(app.config.reload_interval)) => {}
            () = serve::stopped(&mut stop) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_read_and_old_ones_and_bots_are_not() {
        let m = |id: i64, date: i64, bot: bool, text: &str| {
            json!({"update_id": id, "message": {"date": date, "text": text,
                "from": {"is_bot": bot}, "chat": {"id": 7}}})
        };
        let all = json!([
            m(5, 1000, false, "@nano_bot погода  в Астане"),
            m(6, 1000, true, "погода в Астане"),
            m(7, 100, false, "погода в Астане"),
            m(8, 1000, false, "/start"),
            m(9, 1000, false, "/ask@nano_bot высота Алматы"),
            {"update_id": 10, "message": {"date": 1000, "chat": {"id": 7}}},
        ]);
        let (next, read) = letters(&all, 1100);
        assert_eq!(next, Some(11));
        let texts: Vec<_> = read.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, ["погода в Астане", "/start", "высота Алматы"]);
        assert_eq!(letters(&json!([]), 0), (None, vec![]));
    }

    #[test]
    fn a_chat_gets_so_many_answers_in_a_minute() {
        let mut a = Answered::new();
        assert_eq!((0..30).filter(|_| may(&mut a, 1, 60)).count(), 20);
        assert!(may(&mut a, 2, 60) && may(&mut a, 1, 120));
    }
}
