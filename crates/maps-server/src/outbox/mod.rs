//! What leaves the server by itself: warnings and briefs to Telegram, by mail
//! and to an address of another program. Nothing is sent until an
//! administrator has made a channel and switched it on.
//!
//! Every message waits in the database until it was handed over, so neither a
//! restart nor a server that is away for an hour loses it. One that broke off
//! at the very end may come twice: a webhook has an id to tell by.

pub mod post;
pub mod store;
pub mod telegram;
pub mod words;

use crate::App;
use crate::config::Config;
use dataengine::net::{Client, Get, NetError};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use store::{Channel, Fate, Message, Parcel, Target};
use telegram::Telegram;

/// For one message.
const TIMEOUT: Duration = Duration::from_secs(20);
/// Seconds before each further try; then the message is given up.
const WAITS: [i64; 8] = [30, 120, 600, 1800, 3600, 10_800, 21_600, 43_200];
/// Messages taken in a round, and channels served at a time.
const ROUND: u32 = 200;
const HANDS: usize = 4;
/// Messages of one channel that may wait. More of them is not news.
pub const MOST: u32 = 1000;
/// What was sent or given up is kept so long for the administrator to see.
const FORGET: i64 = 30 * 86_400;

pub struct Outbox {
    pub client: Client,
    pub wake: tokio::sync::Notify,
    /// Only one round at a time: a message must not be taken twice.
    busy: Mutex<()>,
    stop: Arc<AtomicBool>,
}

impl Outbox {
    pub fn new(c: &Config) -> Self {
        Self {
            client: Client::new(c.net_policy()),
            wake: Default::default(),
            busy: Mutex::default(),
            stop: Arc::default(),
        }
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// Hands one message over. Blocking.
    pub fn send(&self, c: &Channel, id: &str, m: &Message) -> Result<(), NetError> {
        match &c.data.to {
            Target::Telegram(t) => {
                let chat = m.to.parse().map_err(|_| NetError::BadAddress)?;
                Telegram::new(&self.client, t).send(chat, &m.whole())
            }
            Target::Email(s) => post::send(&self.client, s, id, m, TIMEOUT),
            Target::Webhook(w) => {
                let time = crate::store::now().to_string();
                let body = json!({
                    "id": id, "kind": m.kind, "drill": m.drill, "title": m.title, "text": m.text,
                    "data": m.data, "sent": time.parse::<i64>().ok().map(crate::api::time),
                })
                .to_string();
                let mut headers = vec![("x-jafari-time".to_owned(), time.clone())];
                if let Some(secret) = &w.secret {
                    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, secret.as_bytes());
                    let tag = ring::hmac::sign(&key, format!("{time}.{body}").as_bytes());
                    let tag = format!("sha256={}", crate::crypto::hex(tag.as_ref()));
                    headers.push(("x-jafari-signature".into(), tag));
                }
                let get = Get {
                    url: w.url.clone(),
                    headers,
                    internal: w.internal,
                    json: Some(body.into_bytes()),
                    once: true,
                    max_bytes: 1 << 20,
                    timeout: Some(TIMEOUT),
                    cancel: Some(self.stop.clone()),
                    ..Get::default()
                };
                self.client.get(&get).map(|_| ())
            }
        }
    }
}

/// Whether another try makes sense: the server is away or busy, not "no".
fn passing(e: &NetError) -> bool {
    match e {
        NetError::Http(s) => *s >= 500 || matches!(s, 408 | 425 | 429),
        NetError::RetryLater { .. }
        | NetError::NameNotFound
        | NetError::Timeout
        | NetError::Connect
        | NetError::Tls
        | NetError::Damaged
        | NetError::Cancelled => true,
        // Certificates are renewed, and an administrator is looking for one now.
        NetError::CertificateExpired | NetError::CertificateUntrusted => true,
        _ => false,
    }
}

/// What becomes of a message after a try that did not succeed.
fn fate(e: &NetError, tries: u32, now: i64) -> Fate {
    let error = e.code();
    match WAITS.get(tries as usize) {
        Some(wait) if passing(e) => {
            let asked = match e {
                NetError::RetryLater { after, .. } => after.as_secs() as i64,
                _ => 0,
            };
            Fate::Again {
                next: now + asked.clamp(*wait, 86_400),
                error,
            }
        }
        _ => Fate::Failed { error },
    }
}

impl App {
    /// Puts a message to everybody a channel tells. It is on its way when this
    /// returns, not at its place.
    #[allow(dead_code, reason = "for drills")]
    pub fn tell(&self, org: &str, c: &Channel, m: &Message) -> crate::store::Result<()> {
        self.store
            .outbox_add(org, &c.id, &c.data.to.fan(m), MOST, crate::store::now())?;
        self.outbox.wake.notify_one();
        Ok(())
    }

    /// One round: tells of new alerts and sends what is due. Blocking.
    /// Returns how many messages were handed over.
    pub fn send_messages(&self) -> anyhow::Result<usize> {
        let _busy = self.outbox.busy.lock().unwrap_or_else(|e| e.into_inner());
        let now = crate::store::now();
        self.tell_of_alerts(now)?;
        self.store.outbox_forget(now - FORGET)?;
        let due = self.store.outbox_due(now, ROUND)?;
        if due.is_empty() {
            return Ok(0);
        }
        let channels: BTreeMap<String, Channel> = self
            .store
            .channels_on()?
            .into_iter()
            .map(|(_, c)| (c.id.clone(), c))
            .collect();
        let mut queues: BTreeMap<&str, Vec<&Parcel>> = BTreeMap::new();
        for p in &due {
            queues.entry(&p.channel).or_default().push(p);
        }
        // Whatever is slow or away holds up only its own channel.
        let queues = Mutex::new(queues.into_iter());
        let done = std::thread::scope(|s| {
            let hand = || -> anyhow::Result<usize> {
                let mut sent = 0;
                loop {
                    let next = queues.lock().unwrap_or_else(|e| e.into_inner()).next();
                    let Some((id, list)) = next else {
                        return Ok(sent);
                    };
                    if let Some(c) = channels.get(id) {
                        sent += self.serve(c, &list, now)?;
                    }
                }
            };
            let hands: Vec<_> = (0..HANDS.min(due.len())).map(|_| s.spawn(hand)).collect();
            hands
                .into_iter()
                .map(|h| {
                    h.join()
                        .unwrap_or_else(|_| Err(anyhow::anyhow!("a sender panicked")))
                })
                .collect::<Vec<_>>()
        });
        done.into_iter().sum()
    }

    fn serve(&self, c: &Channel, list: &[&Parcel], now: i64) -> anyhow::Result<usize> {
        let mut sent = 0;
        for p in list {
            if self.outbox.stop.load(Ordering::Relaxed) {
                break;
            }
            let result = self.outbox.send(c, &p.id, &p.message);
            let fate = match &result {
                Ok(()) => Fate::Sent,
                Err(NetError::Cancelled) => break,
                Err(e) => fate(e, p.tries, now),
            };
            self.store.outbox_done(p.seq, &fate, now)?;
            match (&result, &fate) {
                (Ok(()), _) => sent += 1,
                (Err(e), Fate::Again { next, .. }) => {
                    tracing::warn!(channel = c.id, error = %e, "a message waits");
                    // The others would meet the same: they wait as well.
                    self.store.outbox_hold(&c.id, *next)?;
                    break;
                }
                (Err(e), _) => {
                    tracing::error!(channel = c.id, error = %e, "a message is given up");
                }
            }
        }
        Ok(sent)
    }

    /// Alerts since the last round, one message for each rule and channel: a
    /// hundred fires at once are one piece of news.
    fn tell_of_alerts(&self, now: i64) -> anyhow::Result<()> {
        let news = self.store.news()?;
        let Some(last) = news.iter().map(|n| n.seq).max() else {
            return Ok(());
        };
        let mut groups: BTreeMap<(&str, &str), Vec<&store::News>> = BTreeMap::new();
        for n in &news {
            groups.entry((&n.org, &n.alert.watch)).or_default().push(n);
        }
        let channels = self.store.channels_on()?;
        let mut parcels = Vec::new();
        for ((org, watch), list) in groups {
            let all = self.store.watches(org)?;
            let Some(rule) = all.iter().find(|w| w.id == watch) else {
                continue;
            };
            for (_, c) in channels.iter().filter(|(o, c)| o == org && c.data.alerts) {
                let d = &c.data;
                if !d.watches.is_empty() && !d.watches.iter().any(|w| w == watch) {
                    continue;
                }
                let list: Vec<_> = list
                    .iter()
                    .filter(|n| n.alert.level >= d.severity)
                    .copied()
                    .collect();
                if list.is_empty() {
                    continue;
                }
                let url = self.config.public_url.as_deref();
                let m = words::alerts(d, &rule.rule.name, &list, url);
                parcels.extend(d.to.fan(&m).into_iter().map(|m| (c.id.clone(), m)));
            }
        }
        Ok(self.store.news_told(last, &parcels, MOST, now)?)
    }
}

/// Personal mail: what somebody has asked for goes to their own address.
pub mod mail {
    use super::*;

    /// The channel personal mail of an organization goes through.
    fn channel(app: &App, org: &str) -> crate::store::Result<Option<Channel>> {
        let all = app.store.channels(org)?;
        Ok(all
            .into_iter()
            .find(|c| c.enabled && !c.data.to.people().is_empty()))
    }

    /// Whether an administrator lets people have personal mail.
    pub fn ready(app: &App, org: &str) -> crate::store::Result<bool> {
        Ok(channel(app, org)?.is_some())
    }

    /// Queues a letter to the address the user has given. `false`: there is no
    /// personal mail here, or no address. Blocking.
    #[allow(dead_code, reason = "for briefs and answers by mail")]
    pub fn enqueue(
        app: &App,
        org: &str,
        user: &str,
        subject: &str,
        text: &str,
    ) -> crate::store::Result<bool> {
        let Some(c) = channel(app, org)? else {
            return Ok(false);
        };
        let Some(to) = app.store.mail_address(org, user)? else {
            return Ok(false);
        };
        // The administrator may have changed the list of domains since.
        if !allowed(&c, &to) {
            return Ok(false);
        }
        let m = Message {
            kind: "letter".into(),
            title: subject.into(),
            text: text.into(),
            to,
            ..Message::default()
        };
        app.store
            .outbox_add(org, &c.id, &[m], MOST, crate::store::now())?;
        app.outbox.wake.notify_one();
        Ok(true)
    }

    fn allowed(c: &Channel, address: &str) -> bool {
        let domain = address.rsplit('@').next().unwrap_or_default();
        let all = c.data.to.people();
        all.iter().any(|d| d.eq_ignore_ascii_case(domain))
    }

    /// Whether personal mail may go to this address.
    pub fn may(app: &App, org: &str, address: &str) -> crate::store::Result<bool> {
        Ok(channel(app, org)?.is_some_and(|c| allowed(&c, address)))
    }
}

/// What the administrator reads when they try a channel.
pub fn probe(c: &Channel) -> Message {
    let (title, text) = words::probe(&c.data.lang);
    Message {
        kind: "test".into(),
        title,
        text,
        data: Value::Null,
        ..Message::default()
    }
}
