//! The Bot API of Telegram, or of an own server with the same methods.

use super::TIMEOUT;
use super::store::TelegramTo;
use dataengine::net::{Client, Get, NetError};
use serde_json::{Value, json};
use std::time::Duration;

pub const API: &str = "https://api.telegram.org";
/// Longest message, in UTF-16 units as Telegram counts.
const LONGEST: usize = 4096;

pub struct Telegram<'a> {
    client: &'a Client,
    to: &'a TelegramTo,
}

impl<'a> Telegram<'a> {
    pub fn new(client: &'a Client, to: &'a TelegramTo) -> Self {
        Self { client, to }
    }

    /// Whether the administrator lets this chat talk with the bot.
    pub fn allows(&self, chat: i64) -> bool {
        self.to.chats.contains(&chat)
    }

    pub fn call(&self, method: &str, args: &Value) -> Result<Value, NetError> {
        self.call_for(method, args, TIMEOUT)
    }

    /// `result` of the answer. Blocking; `getUpdates` waits long. After a 429
    /// the client keeps the pause that was asked for by itself.
    pub fn call_for(&self, method: &str, args: &Value, time: Duration) -> Result<Value, NetError> {
        let api = self.to.api.as_deref().unwrap_or(API).trim_end_matches('/');
        let reply = self.client.get(&Get {
            // The key is in the address: errors never carry one.
            url: format!("{api}/bot{}/{method}", self.to.token.as_str()),
            internal: self.to.internal,
            json: Some(args.to_string().into_bytes()),
            once: true,
            max_bytes: 4 << 20,
            timeout: Some(time),
            ..Get::default()
        })?;
        let mut v: Value = serde_json::from_slice(&reply.bytes).map_err(|_| NetError::Damaged)?;
        match v["ok"].as_bool() {
            Some(true) => Ok(v["result"].take()),
            Some(false) => Err(NetError::Http(
                v["error_code"]
                    .as_u64()
                    .and_then(|c| c.try_into().ok())
                    .unwrap_or(400),
            )),
            None => Err(NetError::Damaged),
        }
    }

    /// Only to chats of the administrator: whoever finds the bot gets nothing.
    pub fn send(&self, chat: i64, text: &str) -> Result<(), NetError> {
        if !self.allows(chat) {
            return Err(NetError::AddressForbidden);
        }
        let args = json!({
            "chat_id": chat, "text": cut(text), "link_preview_options": {"is_disabled": true},
        });
        self.call("sendMessage", &args).map(|_| ())
    }
}

fn cut(text: &str) -> String {
    let mut n = 0;
    let fits = |c: &char| {
        n += c.len_utf16();
        n < LONGEST
    };
    let short: String = text.chars().take_while(fits).collect();
    match short.len() == text.len() {
        true => short,
        false => short + "…",
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn long_messages_are_cut() {
        assert_eq!(super::cut("Өрт"), "Өрт");
        for c in ["я", "🔥"] {
            let s = super::cut(&c.repeat(5000));
            assert!(s.ends_with('…') && s.encode_utf16().count() <= 4096);
        }
    }
}
