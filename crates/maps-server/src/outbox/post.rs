//! Hands a letter in at a mail server (RFC 5321, 6409). Only what that takes:
//! no other program sees the letter or the password.

use super::store::{EmailTo, Message, Security};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use dataengine::net::{Client, NetError};
use std::io::{BufRead, BufReader, Read, Write};
use std::time::{Duration, Instant};

/// Lines of one answer of the server.
const LINES: usize = 100;

trait Wire: Read + Write {}
impl<T: Read + Write> Wire for T {}

struct Talk {
    wire: BufReader<Box<dyn Wire>>,
    end: Instant,
}

impl Talk {
    fn answer(&mut self) -> Result<(u16, Vec<String>), NetError> {
        let mut lines = Vec::new();
        while lines.len() < LINES {
            if Instant::now() > self.end {
                return Err(NetError::Timeout);
            }
            let mut raw = Vec::new();
            let mut one = (&mut self.wire).take(1000);
            one.read_until(b'\n', &mut raw).map_err(|e| broken(&e))?;
            let line = String::from_utf8_lossy(&raw).trim_end().to_owned();
            let code = line.get(..3).and_then(|c| c.parse().ok());
            let code: u16 = code.ok_or(NetError::Damaged)?;
            let more = line.as_bytes().get(3) == Some(&b'-');
            lines.push(line.get(4..).unwrap_or_default().to_owned());
            if !more {
                return Ok((code, lines));
            }
        }
        Err(NetError::Damaged)
    }

    fn write(&mut self, data: &[u8]) -> Result<(), NetError> {
        let w = self.wire.get_mut();
        w.write_all(data)
            .and_then(|()| w.flush())
            .map_err(|e| broken(&e))
    }

    fn ask(&mut self, line: &str, want: u16) -> Result<Vec<String>, NetError> {
        self.write(format!("{line}\r\n").as_bytes())?;
        self.expect(want)
    }

    /// Codes of the same first digit are as good: 251 beside 250.
    fn expect(&mut self, want: u16) -> Result<Vec<String>, NetError> {
        match self.answer()? {
            (c, lines) if c / 100 == want / 100 => Ok(lines),
            // "Not now", as 503 is in HTTP; 5xx is "no", as 4xx there.
            (c, _) if c / 100 == 4 => Err(NetError::Http(503)),
            (530 | 534 | 535, _) => Err(NetError::Http(401)),
            _ => Err(NetError::Http(422)),
        }
    }
}

fn broken(e: &std::io::Error) -> NetError {
    use std::io::ErrorKind::{TimedOut, WouldBlock};
    match e.kind() {
        TimedOut | WouldBlock => NetError::Timeout,
        _ => NetError::Connect,
    }
}

/// `name@domain` that can go into a command as it is.
pub fn address_ok(a: &str) -> bool {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"!#$%&'*+-/=?^_`{|}~.".contains(&b);
    let Some((name, domain)) = a.split_once('@') else {
        return false;
    };
    let label = |l: &str| {
        !l.is_empty() && l.len() < 64 && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    a.len() <= 254
        && (1..=64).contains(&name.len())
        && name.bytes().all(plain)
        && !name.starts_with('.')
        && !name.ends_with('.')
        && !name.contains("..")
        && domain.contains('.')
        && domain.split('.').all(label)
}

pub fn send(
    client: &Client,
    s: &EmailTo,
    id: &str,
    m: &Message,
    timeout: Duration,
) -> Result<(), NetError> {
    if !address_ok(&m.to) || !address_ok(&s.from) {
        return Err(NetError::BadAddress);
    }
    let tcp = client.dial(&s.host, s.port, s.internal, timeout)?;
    let end = Instant::now() + 3 * timeout;
    let ours = s.from.rsplit('@').next().unwrap_or("localhost");
    let hello = format!("EHLO {ours}");
    let mut talk = match s.security {
        Security::Tls => Talk {
            wire: BufReader::new(Box::new(client.secure(tcp, &s.host, s.internal)?)),
            end,
        },
        Security::None | Security::Starttls => {
            let again = tcp.try_clone().map_err(|_| NetError::Connect)?;
            let mut open = Talk {
                wire: BufReader::new(Box::new(tcp)),
                end,
            };
            if s.security == Security::None {
                open
            } else {
                open.expect(220)?;
                open.ask(&hello, 250)?;
                // Not offered is an error too: whoever stands in between could
                // have taken the offer out.
                open.ask("STARTTLS", 220).map_err(|e| match e {
                    NetError::Http(422) => NetError::Tls,
                    e => e,
                })?;
                // Words that came before the encryption are not of the server.
                if !open.wire.buffer().is_empty() {
                    return Err(NetError::Tls);
                }
                drop(open);
                Talk {
                    wire: BufReader::new(Box::new(client.secure(again, &s.host, s.internal)?)),
                    end,
                }
            }
        }
    };
    if s.security != Security::Starttls {
        talk.expect(220)?;
    }
    let offers = talk.ask(&hello, 250)?;
    if let (Some(login), Some(password)) = (&s.login, &s.password) {
        // The settings do not allow it, and neither does this.
        if s.security == Security::None {
            return Err(NetError::Tls);
        }
        let ways = offers.iter().find_map(|o| {
            let o = o.to_ascii_uppercase();
            o.strip_prefix("AUTH ").map(str::to_owned)
        });
        let ways = ways.unwrap_or_default();
        if ways.split(' ').any(|w| w == "PLAIN") || !ways.contains("LOGIN") {
            let both = STANDARD.encode(format!("\0{login}\0{}", password.as_str()));
            talk.ask(&format!("AUTH PLAIN {both}"), 235)?;
        } else {
            talk.ask("AUTH LOGIN", 334)?;
            talk.ask(&STANDARD.encode(login), 334)?;
            talk.ask(&STANDARD.encode(password.as_bytes()), 235)?;
        }
    }
    talk.ask(&format!("MAIL FROM:<{}>", s.from), 250)?;
    talk.ask(&format!("RCPT TO:<{}>", m.to), 250)?;
    talk.ask("DATA", 354)?;
    talk.write(letter(s, id, m, ours).as_bytes())?;
    talk.ask(".", 250)?;
    // It is accepted; how the parting goes does not matter.
    let _ = talk.ask("QUIT", 221);
    Ok(())
}

/// Base64 in lines of 76: nothing in it can be a command or a header.
fn folded(s: &str) -> String {
    let all = STANDARD.encode(s);
    let mut out = String::with_capacity(all.len() + all.len() / 38 + 2);
    for part in all.as_bytes().chunks(76) {
        out.push_str(&String::from_utf8_lossy(part));
        out.push_str("\r\n");
    }
    out
}

/// A header in words of at most 75 characters (RFC 2047).
fn header(s: &str) -> String {
    let mut words = vec![String::new()];
    for c in s.chars() {
        let c = if c.is_control() { ' ' } else { c };
        if words.last().is_some_and(|w| w.len() + c.len_utf8() > 45) {
            words.push(String::new());
        }
        if let Some(w) = words.last_mut() {
            w.push(c);
        }
    }
    let word = |w: &String| format!("=?UTF-8?B?{}?=", STANDARD.encode(w));
    words.iter().map(word).collect::<Vec<_>>().join("\r\n ")
}

fn letter(s: &EmailTo, id: &str, m: &Message, ours: &str) -> String {
    let date = jiff::Timestamp::now().strftime("%a, %d %b %Y %H:%M:%S +0000");
    format!(
        "From: {} <{}>\r\nTo: <{}>\r\nSubject: {}\r\nDate: {date}\r\nMessage-ID: <{id}@{ours}>\r\n\
         Auto-Submitted: auto-generated\r\nMIME-Version: 1.0\r\n\
         Content-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: base64\r\n\r\n{}",
        header("Jafari Maps"),
        s.from,
        m.to,
        header(&m.title),
        folded(&m.text.replace("\r\n", "\n").replace('\n', "\r\n")),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_cannot_carry_commands() {
        for ok in ["a@b.kz", "duty.desk+maps@example.com"] {
            assert!(address_ok(ok), "{ok}");
        }
        for bad in [
            "",
            "a",
            "a@b",
            "@b.kz",
            "a@b.kz>\r\nRCPT TO:<x@y.kz",
            "a b@c.kz",
            "a@b..kz",
            "a@b@c.kz",
            "өрт@b.kz",
            ".a@b.kz",
        ] {
            assert!(!address_ok(bad), "{bad:?}");
        }
    }

    #[test]
    fn a_subject_stays_one_header() {
        let long = "Ескерту: өрт\r\nBcc: x@y.kz ".repeat(5);
        let h = header(&long);
        assert!(
            h.split("\r\n ")
                .all(|w| w.len() <= 75 && w.starts_with("=?UTF-8?B?"))
        );
        assert!(!h.contains("Bcc"));
        assert!(folded(&"я".repeat(500)).lines().all(|l| l.len() <= 76));
    }
}
