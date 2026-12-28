//! Changes of OpenStreetMap (osmChange, `.osc.gz`): reading them, and bringing
//! the extract of a region up to date with them.
//!
//! Files come from other machines, so everything about them has a limit: the
//! unpacked size, the size of one piece of XML, the number of objects and of
//! their parts. A file that breaks one is refused as a whole.

mod apply;
mod ids;
mod spool;
pub mod stream;

pub use apply::{Applied, Apply, Tally, apply, is_whole_area};

use crate::pbf::{MemberKind, PbfError};
use flate2::bufread::MultiGzDecoder;
use geocore::Coord;
use quick_xml::XmlVersion;
use quick_xml::events::{BytesStart, Event};
use std::borrow::Cow;
use std::io::{self, BufRead, BufReader, Read};

#[derive(Debug, thiserror::Error)]
pub enum OscError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Pbf(#[from] PbfError),
    #[error("broken changes: {0}")]
    Broken(&'static str),
    #[error("too large: {0}")]
    TooLarge(&'static str),
}

type Result<T> = std::result::Result<T, OscError>;
use OscError::{Broken, TooLarge};

// ------------------------------------------------------------------- state --

/// Which change file it is and up to when it has everything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    pub sequence: i64,
    /// Seconds since 1970.
    pub timestamp: i64,
}

impl State {
    /// Reads a `state.txt`, which is a Java properties file.
    pub fn parse(text: &str) -> Option<Self> {
        let value = |key: &str| {
            text.lines()
                .filter(|l| !l.starts_with('#'))
                .find_map(|l| l.trim().strip_prefix(key)?.strip_prefix('='))
        };
        let sequence = value("sequenceNumber")?.trim().parse().ok()?;
        let timestamp = seconds(&value("timestamp")?.trim().replace('\\', ""))?;
        (0..=MAX_SEQUENCE).contains(&sequence).then_some(Self {
            sequence,
            timestamp,
        })
    }
}

const MAX_SEQUENCE: i64 = 999_999_999;

/// Where a file is in a directory of changes: `000/005/217`.
pub fn place(sequence: i64) -> Option<String> {
    (0..=MAX_SEQUENCE).contains(&sequence).then(|| {
        let (a, b, c) = (
            sequence / 1_000_000,
            sequence / 1000 % 1000,
            sequence % 1000,
        );
        format!("{a:03}/{b:03}/{c:03}")
    })
}

/// `2026-12-25T00:00:00Z` as seconds since 1970.
fn seconds(t: &str) -> Option<i64> {
    let b = t.as_bytes();
    let marks = [(4, b'-'), (7, b'-'), (10, b'T'), (13, b':'), (16, b':')];
    if b.len() != 20 || b[19] != b'Z' || marks.iter().any(|(i, c)| b[*i] != *c) {
        return None;
    }
    let part = |from: usize, len: usize| -> Option<i64> {
        let digits = &b[from..from + len];
        digits
            .iter()
            .all(u8::is_ascii_digit)
            .then(|| digits.iter().fold(0, |n, d| n * 10 + i64::from(d - b'0')))
    };
    let (y, m, d) = (part(0, 4)?, part(5, 2)?, part(8, 2)?);
    let (h, min, s) = (part(11, 2)?, part(14, 2)?, part(17, 2)?);
    let fine = (1970..=9999).contains(&y)
        && (1..=12).contains(&m)
        && (1..=31).contains(&d)
        && h < 24
        && min < 60
        && s < 61;
    // Hinnant, "chrono-compatible low-level date algorithms".
    let y = if m <= 2 { y - 1 } else { y };
    let (era, yoe) = (y / 400, y % 400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    fine.then_some(days * 86_400 + h * 3600 + min * 60 + s)
}

/// The date of a moment as versions are named here, YYMMDD.
pub fn day(timestamp: i64) -> String {
    let z = timestamp.div_euclid(86_400) + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let day = doy - (153 * mp + 2) / 5 + 1;
    format!("{:02}{month:02}{day:02}", year.rem_euclid(100))
}

// ------------------------------------------------------------------ limits --

/// What a file of changes may be. A day of the whole world has about 1.6 GB of
/// XML and 5 million objects.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub unpacked: u64,
    pub objects: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            unpacked: 16 << 30,
            objects: 40_000_000,
        }
    }
}

/// One tag of XML with its attributes, or the text between two.
const MAX_PIECE: usize = 256 << 10;
/// OpenStreetMap allows 2000 nodes in a way, 32 000 members and 255
/// characters in a text; older objects have more nodes.
const MAX_REFS: usize = 100_000;
const MAX_MEMBERS: usize = 100_000;
const MAX_TAGS: usize = 10_000;
/// Bytes in all texts of an object.
const MAX_TEXT: usize = 1 << 20;

/// Counts what is read, so that a small file cannot fill the memory.
struct Metered<R> {
    inner: R,
    left: u64,
    piece: usize,
    over: bool,
}

impl<R: BufRead> Read for Metered<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let from = self.fill_buf()?;
        let n = from.len().min(buf.len());
        buf[..n].copy_from_slice(&from[..n]);
        self.consume(n);
        Ok(n)
    }
}

impl<R: BufRead> BufRead for Metered<R> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        if self.left == 0 || self.piece == 0 {
            // A file may end exactly at the limit.
            if self.left == 0 && self.inner.fill_buf()?.is_empty() {
                return Ok(&[]);
            }
            self.over = true;
            return Err(io::Error::other("over a limit"));
        }
        let most = self
            .piece
            .min(usize::try_from(self.left).unwrap_or(usize::MAX));
        let b = self.inner.fill_buf()?;
        Ok(&b[..b.len().min(most)])
    }

    fn consume(&mut self, n: usize) {
        self.left = self.left.saturating_sub(n as u64);
        self.piece = self.piece.saturating_sub(n);
        self.inner.consume(n);
    }
}

// ----------------------------------------------------------------- reading --

/// A new state of one object, or its end.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub kind: MemberKind,
    pub id: i64,
    pub version: u32,
    pub deleted: bool,
    /// Of a node that is not deleted.
    pub coord: Coord,
    pub tags: Vec<(String, String)>,
    pub refs: Vec<i64>,
    pub members: Vec<(MemberKind, i64, String)>,
}

fn attribute<'a>(e: &'a BytesStart, name: &str) -> Result<Option<Cow<'a, str>>> {
    // The check for repeated names compares each with each.
    for a in e.attributes().with_checks(false) {
        let a = a.map_err(|_| Broken("an attribute"))?;
        if a.key.as_ref() != name {
            continue;
        }
        let v = a.normalized_value(XmlVersion::Implicit1_0);
        return Ok(Some(v.map_err(|_| Broken("a text"))?));
    }
    Ok(None)
}

fn needed<'a>(e: &'a BytesStart, name: &str) -> Result<Cow<'a, str>> {
    attribute(e, name)?.ok_or(Broken("an attribute is missing"))
}

fn id(e: &BytesStart, name: &str) -> Result<i64> {
    let v = needed(e, name)?.parse().ok();
    v.filter(|v| (1..=1 << 48).contains(v))
        .ok_or(Broken("the id of an object"))
}

fn degrees(e: &BytesStart, name: &str, most: f64) -> Result<i32> {
    let v: Option<f64> = needed(e, name)?.parse().ok();
    // Not a number is in no range.
    let v = v.filter(|v| (-most..=most).contains(v));
    Ok((v.ok_or(Broken("a coordinate"))? * 1e7).round() as i32)
}

fn object(e: &BytesStart, kind: MemberKind, deleted: bool) -> Result<Change> {
    let version = match attribute(e, "version")? {
        Some(v) => v.parse().map_err(|_| Broken("the version of an object"))?,
        None => 0,
    };
    let coord = if kind == MemberKind::Node && !deleted {
        Coord::new(degrees(e, "lon", 180.0)?, degrees(e, "lat", 90.0)?)
    } else {
        Coord::new(0, 0)
    };
    Ok(Change {
        kind,
        id: id(e, "id")?,
        version,
        deleted,
        coord,
        tags: Vec::new(),
        refs: Vec::new(),
        members: Vec::new(),
    })
}

/// A tag, a node of a way or a member of a relation. `text`: bytes that the
/// object has already.
fn part(c: &mut Change, e: &BytesStart, text: &mut usize) -> Result<()> {
    let name = e.name();
    let (len, most) = match name.as_ref() {
        "tag" => {
            let pair = (needed(e, "k")?.into_owned(), needed(e, "v")?.into_owned());
            *text += pair.0.len() + pair.1.len();
            c.tags.push(pair);
            (c.tags.len(), MAX_TAGS)
        }
        "nd" if c.kind == MemberKind::Way => {
            c.refs.push(id(e, "ref")?);
            (c.refs.len(), MAX_REFS)
        }
        "member" if c.kind == MemberKind::Relation => {
            let kind = match &*needed(e, "type")? {
                "node" => MemberKind::Node,
                "way" => MemberKind::Way,
                "relation" => MemberKind::Relation,
                _ => return Err(Broken("the kind of a member")),
            };
            let role = attribute(e, "role")?.unwrap_or_default().into_owned();
            *text += role.len();
            c.members.push((kind, id(e, "ref")?, role));
            (c.members.len(), MAX_MEMBERS)
        }
        _ => return Err(Broken("an unknown element")),
    };
    if len > most || *text > MAX_TEXT {
        return Err(TooLarge("an object"));
    }
    Ok(())
}

/// Reads an `.osc.gz` and gives its changes in the order of the file.
pub fn read(
    packed: impl Read,
    limits: &Limits,
    mut each: impl FnMut(Change) -> Result<()>,
) -> Result<()> {
    let raw = MultiGzDecoder::new(BufReader::with_capacity(1 << 17, packed));
    let mut r = quick_xml::Reader::from_reader(Metered {
        inner: BufReader::with_capacity(1 << 17, raw),
        left: limits.unpacked,
        piece: MAX_PIECE,
        over: false,
    });
    let (mut buf, mut depth, mut objects, mut text) = (Vec::new(), 0, 0, 0);
    let (mut deleted, mut open, mut done) = (false, None::<Change>, false);
    loop {
        buf.clear();
        r.get_mut().piece = MAX_PIECE;
        let event = match r.read_event_into(&mut buf) {
            Ok(e) => e,
            Err(_) if r.get_ref().over => return Err(TooLarge("the unpacked changes")),
            Err(quick_xml::Error::Io(e)) => {
                return Err(io::Error::new(e.kind(), e.to_string()).into());
            }
            Err(_) => return Err(Broken("not XML")),
        };
        let empty = matches!(event, Event::Empty(_));
        match event {
            Event::Start(ref e) | Event::Empty(ref e) => {
                let name = e.name();
                match (depth, name.as_ref()) {
                    (0, "osmChange") if !done => {
                        if attribute(e, "version")?.is_some_and(|v| v != "0.6") {
                            return Err(Broken("another version of the format"));
                        }
                        done = empty;
                    }
                    (1, "create" | "modify") => deleted = false,
                    (1, "delete") => deleted = true,
                    (2, name) => {
                        let kind = match name {
                            "node" => MemberKind::Node,
                            "way" => MemberKind::Way,
                            "relation" => MemberKind::Relation,
                            _ => return Err(Broken("an unknown element")),
                        };
                        objects += 1;
                        if objects > limits.objects {
                            return Err(TooLarge("the number of changes"));
                        }
                        let c = object(e, kind, deleted)?;
                        if empty {
                            each(c)?;
                        } else {
                            open = Some(c);
                            text = 0;
                        }
                    }
                    (3, _) => match &mut open {
                        Some(c) => part(c, e, &mut text)?,
                        None => return Err(Broken("an element out of place")),
                    },
                    _ => return Err(Broken("an element out of place")),
                }
                depth += usize::from(!empty);
            }
            Event::End(_) => {
                depth -= 1; // The reader checks that ends match their starts.
                match depth {
                    0 => done = true,
                    2 => {
                        if let Some(c) = open.take() {
                            each(c)?;
                        }
                    }
                    _ => {}
                }
            }
            Event::Text(t) if !t.trim().is_empty() => return Err(Broken("text")),
            Event::DocType(_) | Event::CData(_) | Event::GeneralRef(_) => {
                return Err(Broken("an element out of place"));
            }
            Event::Eof if done && depth == 0 => return Ok(()),
            // Cut short, or nothing at all.
            Event::Eof => return Err(Broken("the end is missing")),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
