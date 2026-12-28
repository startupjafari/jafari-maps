//! Sources that send by themselves: MQTT 3.1.1 over WebSocket, only as much
//! of it as listening to one topic takes. The connection is made like that of
//! any request: the same addresses, certificates, gateway and limits.

use super::address::Url;
use super::transport::{Checked, Zone};
use super::*;
use serde_json::value::RawValue;
use std::io;
use tungstenite::handshake::client::{Request, generate_key};
use tungstenite::protocol::{Message, WebSocket, WebSocketConfig};
use tungstenite::{Error as Ws, HandshakeError};
use ureq::Timeout;
use ureq::unversioned::resolver::Resolver;
use ureq::unversioned::transport::time::{Duration as Span, Instant as Moment};
use ureq::unversioned::transport::{ConnectionDetails, NextTimeout, Transport};

/// A message of a source is a record, not a file.
const LARGEST: usize = 1 << 20;
/// Topics whose last message is kept.
const TOPICS: usize = 100_000;

const CONNACK: u8 = 2;
const PUBLISH: u8 = 3;
const SUBACK: u8 = 9;

/// A connection of the client as a stream that ends at a time.
struct Wire {
    inner: Box<dyn Transport>,
    end: Instant,
    /// Everything that came.
    count: u64,
}

fn next(end: Instant) -> NextTimeout {
    NextTimeout {
        after: Span::Exact(end.saturating_duration_since(Instant::now())),
        reason: Timeout::RecvBody,
        per_read: None,
        per_write: None,
    }
}

/// So that the reason is found again by `failure`.
fn wrapped(e: ureq::Error) -> io::Error {
    match e {
        ureq::Error::Timeout(_) => io::ErrorKind::TimedOut.into(),
        e => io::Error::other(e),
    }
}

impl Read for Wire {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.inner.buffers().input().is_empty() {
            self.inner.await_input(next(self.end)).map_err(wrapped)?;
        }
        let input = self.inner.buffers().input();
        let n = input.len().min(out.len());
        out[..n].copy_from_slice(&input[..n]);
        self.inner.buffers().input_consume(n);
        self.count += n as u64;
        Ok(n)
    }
}

impl Write for Wire {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let room = self.inner.buffers().output();
        let n = data.len().min(room.len());
        room[..n].copy_from_slice(&data[..n]);
        let timeout = next(self.end);
        self.inner.transmit_output(n, timeout).map_err(wrapped)?;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A packet: its first byte, the length of the rest, the rest.
fn packet(first: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![first];
    let mut n = body.len();
    loop {
        let more = n > 127;
        out.push((n % 128) as u8 | u8::from(more) << 7);
        n /= 128;
        if !more {
            break;
        }
    }
    out.extend(body);
    out
}

fn text(s: &str) -> Vec<u8> {
    let mut out = (s.len() as u16).to_be_bytes().to_vec();
    out.extend(s.as_bytes());
    out
}

/// Takes a whole packet from the front, if it is there.
fn take(data: &mut Vec<u8>) -> Result<Option<(u8, Vec<u8>)>, NetError> {
    let mut length = 0;
    for i in 0..4 {
        let Some(b) = data.get(1 + i) else {
            return Ok(None);
        };
        length |= usize::from(b & 127) << (7 * i);
        if b & 128 == 0 {
            if length > LARGEST {
                return Err(NetError::TooLarge);
            }
            let end = 2 + i + length;
            if data.len() < end {
                return Ok(None);
            }
            let first = data[0];
            let body = data[2 + i..end].to_vec();
            data.drain(..end);
            return Ok(Some((first, body)));
        }
    }
    Err(NetError::Damaged)
}

/// Topic and message of a PUBLISH.
fn message(first: u8, body: &[u8]) -> Option<(&str, &str)> {
    let (n, rest) = body.split_first_chunk::<2>()?;
    let (topic, rest) = rest.split_at_checked(u16::from_be_bytes(*n).into())?;
    // We ask for quality 0, which has no number.
    let rest = if first & 6 == 0 { rest } else { rest.get(2..)? };
    Some((str::from_utf8(topic).ok()?, str::from_utf8(rest).ok()?))
}

fn told(e: Ws) -> NetError {
    match e {
        Ws::Io(e) => io_failure(&e).error,
        Ws::Http(r) => NetError::Http(r.status().as_u16()),
        Ws::Capacity(_) => NetError::TooLarge,
        _ if cancelled() => NetError::Cancelled,
        _ => NetError::Damaged,
    }
}

impl Client {
    /// The last message of every topic, as a JSON list.
    pub(super) fn listen(
        &self,
        get: &Get,
        l: &Listen,
        max: u64,
        end: Instant,
    ) -> Result<Reply, NetError> {
        let url = Url::parse(&get.url)?;
        self.permit(&url, get.internal)?;
        let _slot = self.enter(&url, get.internal, Some(end))?;
        let connected = end.min(Instant::now() + 2 * self.inner.pace.connect);
        let wire = Wire {
            inner: self.connect(&url, get.internal, connected)?,
            end: connected,
            count: 0,
        };
        let mut ws = self.greet(&url, get.contact, wire)?;
        let id: String = generate_key()
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .take(12)
            .collect();
        // A clean session that is over before it has to be kept alive.
        let mut hello = [&text("MQTT")[..], &[4, 2]].concat();
        hello.extend((l.time.as_secs() as u16 * 2 + 60).to_be_bytes());
        hello.extend(text(&format!("jafari{id}")));
        send(&mut ws, packet(1 << 4, &hello))?;

        let mut newest: HashMap<String, Box<RawValue>> = HashMap::new();
        let mut data = Vec::new();
        let mut agreed = false;
        loop {
            while let Some((first, body)) = take(&mut data)? {
                match (first >> 4, &body[..]) {
                    (CONNACK, [_, 0]) => {
                        let ask = [&[0, 1], &text(&l.topic)[..], &[0]].concat();
                        send(&mut ws, packet(8 << 4 | 2, &ask))?;
                    }
                    (SUBACK, [_, _, 0..=2]) => {
                        agreed = true;
                        ws.get_mut().end = end.min(Instant::now() + l.time);
                    }
                    (CONNACK | SUBACK, _) => return Err(NetError::Damaged),
                    (PUBLISH, _) => {
                        let Some((topic, text)) = message(first, &body) else {
                            continue;
                        };
                        let known = newest.contains_key(topic) || newest.len() < TOPICS;
                        if let (true, Ok(v)) = (known, RawValue::from_string(text.to_owned())) {
                            newest.insert(topic.to_owned(), v);
                        }
                    }
                    _ => {}
                }
            }
            // Enough of it: what comes later says the same of a later second.
            if ws.get_ref().count >= max {
                break;
            }
            match ws.read() {
                Ok(Message::Binary(b)) => data.extend_from_slice(&b),
                Ok(_) => {}
                // The time is over, or there is nothing to say: a gateway of
                // the source hangs up a silent line.
                Err(e) if agreed && !cancelled() && ended(&e) => break,
                Err(e) => return Err(told(e)),
            }
        }
        ws.get_mut().end = Instant::now() + Duration::from_secs(2);
        // It hears it or not: nothing is waited for.
        let _ = send(&mut ws, packet(14 << 4, &[]));
        let _ = ws.close(None);
        let count = ws.get_ref().count;
        let list: Vec<_> = newest.into_values().collect();
        Ok(Reply {
            status: 200,
            bytes: serde_json::to_vec(&list).map_err(|_| NetError::Damaged)?,
            transferred: count,
            ..Reply::default()
        })
    }

    fn greet(&self, url: &Url, contact: bool, wire: Wire) -> Result<WebSocket<Wire>, NetError> {
        let address = url.text().replacen("http", "ws", 1);
        let request = Request::builder()
            .uri(&address)
            .header("host", host(url))
            .header("connection", "Upgrade")
            .header("upgrade", "websocket")
            .header("sec-websocket-version", "13")
            .header("sec-websocket-key", generate_key())
            .header("sec-websocket-protocol", "mqtt")
            .header("user-agent", self.user_agent(contact))
            .body(())
            .map_err(|_| NetError::BadAddress)?;
        let config = WebSocketConfig::default()
            .max_message_size(Some(2 * LARGEST))
            .max_frame_size(Some(2 * LARGEST));
        match tungstenite::client::client_with_config(request, wire, Some(config)) {
            Ok((ws, _)) => Ok(ws),
            Err(HandshakeError::Failure(e)) => Err(told(e)),
            Err(HandshakeError::Interrupted(_)) => Err(NetError::Timeout),
        }
    }

    /// As ureq does it for its own requests.
    fn connect(
        &self,
        url: &Url,
        internal: bool,
        end: Instant,
    ) -> Result<Box<dyn Transport>, NetError> {
        let agent = self.permit(url, internal)?;
        let config = agent.config();
        let proxied = config.proxy().is_some();
        let resolver = Checked {
            zone: match (internal, proxied) {
                (true, _) => Zone::Internal,
                (_, true) => Zone::Gateway,
                _ => Zone::Public,
            },
            nets: self.inner.policy.internal.clone(),
            lookup: self.inner.lookup.clone(),
        };
        let uri = url.text().parse().map_err(|_| NetError::BadAddress)?;
        let told = |e: ureq::Error| failure(&e).error;
        let timeout = NextTimeout {
            reason: Timeout::Connect,
            ..next(end)
        };
        // The gateway finds the address by itself.
        let addrs = if proxied {
            resolver.empty()
        } else {
            resolver.resolve(&uri, config, timeout).map_err(told)?
        };
        let pace = self.inner.pace;
        let run = move |d: &ConnectionDetails| match connector(pace).connect(d, None)? {
            Some(t) => Ok(Box::new(t) as Box<dyn Transport>),
            None => Err(ureq::Error::ConnectionFailed),
        };
        let details = ConnectionDetails {
            uri: &uri,
            addrs,
            config,
            request_level: false,
            resolver: &resolver,
            now: Moment::now(),
            timeout,
            current_time: Arc::new(Moment::now),
            run_connector: Arc::new(run),
            register_shutdown: Arc::new(|_| Ok(())),
        };
        let t = run(&details).map_err(told)?;
        if url.https && !t.is_tls() {
            return Err(NetError::Tls);
        }
        Ok(t)
    }
}

fn host(url: &Url) -> String {
    if url.port == if url.https { 443 } else { 80 } {
        url.host_text()
    } else {
        format!("{}:{}", url.host_text(), url.port)
    }
}

fn send(ws: &mut WebSocket<Wire>, packet: Vec<u8>) -> Result<(), NetError> {
    ws.send(Message::binary(packet)).map_err(told)
}

fn ended(e: &Ws) -> bool {
    match e {
        Ws::ConnectionClosed | Ws::AlreadyClosed => true,
        // It went away without a word.
        Ws::Protocol(p) => *p == tungstenite::error::ProtocolError::ResetWithoutClosingHandshake,
        Ws::Io(e) => matches!(io_failure(e).error, NetError::Timeout | NetError::Damaged),
        _ => false,
    }
}
