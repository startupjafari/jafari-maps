//! Channels and the messages that wait in them.

use crate::events::store::Alert;
use crate::store::{AuditEvent, Result};
use dataengine::definition::Level;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use zeroize::Zeroizing;

#[derive(Clone, Debug)]
pub struct Channel {
    pub id: String,
    pub enabled: bool,
    pub created: i64,
    pub updated: i64,
    pub data: ChannelData,
}

/// Encrypted as a whole: keys, addresses, and what somebody watches.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChannelData {
    pub name: String,
    /// `kk`, `ru` or `en`.
    pub lang: String,
    /// East of UTC, for the times in the texts.
    pub offset_minutes: i32,
    /// Whether it tells of alerts: of this level and above, of these rules or
    /// of all when there are none.
    pub alerts: bool,
    pub severity: Level,
    pub watches: Vec<String>,
    /// Whether drills are told of, always marked as such.
    pub drills: bool,
    pub to: Target,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Target {
    Telegram(TelegramTo),
    Email(EmailTo),
    Webhook(WebhookTo),
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct TelegramTo {
    pub token: Zeroizing<String>,
    pub chats: Vec<i64>,
    /// An own server of the Bot API; `None`: that of Telegram.
    pub api: Option<String>,
    pub internal: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Security {
    Tls,
    Starttls,
    /// Only inside, and never with a password.
    None,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct EmailTo {
    pub host: String,
    pub port: u16,
    pub security: Security,
    pub login: Option<String>,
    pub password: Option<Zeroizing<String>>,
    pub from: String,
    pub to: Vec<String>,
    /// Domains whose people may have personal mail. Empty: nobody.
    pub people: Vec<String>,
    pub internal: bool,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct WebhookTo {
    /// May have a key in it, as those of chats do.
    pub url: String,
    /// Signs the body.
    pub secret: Option<Zeroizing<String>>,
    pub internal: bool,
}

/// Nothing secret gets into a log by accident.
macro_rules! silent {
    ($($t:ident),*) => {$(
        impl std::fmt::Debug for $t {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_struct(stringify!($t)).finish_non_exhaustive()
            }
        }
    )*};
}
silent!(TelegramTo, EmailTo, WebhookTo);

impl Target {
    pub fn people(&self) -> &[String] {
        match self {
            Self::Email(e) => &e.people,
            _ => &[],
        }
    }

    /// One message for every receiver: when one of them is wrong, the others
    /// do not get it twice.
    pub fn fan(&self, m: &Message) -> Vec<Message> {
        let to: Vec<String> = match self {
            Self::Telegram(t) => t.chats.iter().map(i64::to_string).collect(),
            Self::Email(e) => e.to.clone(),
            Self::Webhook(_) => vec![String::new()],
        };
        let one = |to| Message { to, ..m.clone() };
        to.into_iter().map(one).collect()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Message {
    /// `alerts`, `drill`, `letter` or `test`.
    pub kind: String,
    pub drill: bool,
    pub title: String,
    pub text: String,
    /// A chat or an address; nothing for a webhook.
    pub to: String,
    /// The same for a program.
    pub data: Value,
}

impl Message {
    pub fn whole(&self) -> String {
        format!("{}\n\n{}", self.title, self.text)
    }
}

#[derive(Clone, Debug)]
pub struct Parcel {
    pub seq: i64,
    pub id: String,
    pub channel: String,
    pub tries: u32,
    pub message: Message,
}

pub enum Fate {
    Sent,
    Again { next: i64, error: String },
    Failed { error: String },
}

/// How a channel is doing.
#[derive(Clone, Debug, Default)]
pub struct Health {
    pub waiting: u64,
    pub sent: Option<i64>,
    /// The last try that did not succeed since then.
    pub failed: Option<(i64, String)>,
}

/// An alert that is new or more serious, not told yet.
#[derive(Clone, Debug)]
pub struct News {
    pub seq: i64,
    pub org: String,
    pub raised: bool,
    pub alert: Alert,
}

/// The rules of [`crate::store::Store`] hold here too.
pub trait OutboxStore {
    fn channels(&self, org: &str) -> Result<Vec<Channel>>;
    /// Those that are on, of all organizations.
    fn channels_on(&self) -> Result<Vec<(String, Channel)>>;
    fn channel_create(&self, org: &str, c: &Channel, quota: u32, e: AuditEvent) -> Result<()>;
    fn channel_update(&self, org: &str, c: &Channel, e: AuditEvent) -> Result<()>;
    /// What waits in it goes with it.
    fn channel_delete(&self, org: &str, id: &str, e: AuditEvent) -> Result<()>;
    fn channel_health(&self, org: &str, id: &str) -> Result<Health>;

    /// What is more than `most` waiting messages of the channel is left out.
    fn outbox_add(
        &self,
        org: &str,
        channel: &str,
        all: &[Message],
        most: u32,
        now: i64,
    ) -> Result<()>;
    /// Of channels that are on, the oldest first.
    fn outbox_due(&self, now: i64, limit: u32) -> Result<Vec<Parcel>>;
    fn outbox_done(&self, seq: i64, fate: &Fate, now: i64) -> Result<()>;
    /// Nothing of the channel is tried before.
    fn outbox_hold(&self, channel: &str, next: i64) -> Result<()>;
    fn outbox_forget(&self, before: i64) -> Result<()>;

    fn news(&self) -> Result<Vec<News>>;
    /// Forgets the news up to `last` and queues what tells of them, both or
    /// neither.
    fn news_told(&self, last: i64, all: &[(String, Message)], most: u32, now: i64) -> Result<()>;

    /// Where personal mail of the user goes.
    fn mail_address(&self, org: &str, user: &str) -> Result<Option<String>>;
    fn mail_address_set(
        &self,
        org: &str,
        user: &str,
        address: Option<&str>,
        e: AuditEvent,
    ) -> Result<()>;
}
