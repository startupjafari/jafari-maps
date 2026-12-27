//! Reads articles from ZIM files, in which Kiwix gives Wikipedia away.

use anyhow::{Context, Result, bail, ensure};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read as _;
use std::os::unix::fs::FileExt;
use std::path::Path;

pub enum Entry {
    /// Title and the words of the article.
    Article(String, String),
    /// Another name, and the title it leads to.
    Name(String, String),
}

struct Zim {
    file: File,
}
impl Zim {
    fn bytes(&self, at: u64, n: usize) -> Result<Vec<u8>> {
        let mut b = vec![0; n];
        self.file.read_exact_at(&mut b, at)?;
        Ok(b)
    }
    fn u64s(&self, at: u64, n: usize) -> Result<Vec<u64>> {
        Ok(self
            .bytes(at, n * 8)?
            .as_chunks::<8>()
            .0
            .iter()
            .map(|b| u64_of(b))
            .collect())
    }
}
fn u64_of(b: &[u8]) -> u64 {
    b.iter()
        .take(8)
        .rev()
        .fold(0, |a, x| a << 8 | u64::from(*x))
}
fn u32_of(b: &[u8]) -> u32 {
    b.iter()
        .take(4)
        .rev()
        .fold(0, |a, x| a << 8 | u32::from(*x))
}

struct Dirent {
    title: String,
    /// Cluster and blob, or the number of the entry it leads to.
    to: Result<(u32, u32), u32>,
    html: bool,
}

/// Everything of the file, one cluster after another.
pub fn read(path: &Path, mut each: impl FnMut(Entry) -> Result<()>) -> Result<()> {
    let zim = Zim {
        file: File::open(path).with_context(|| path.display().to_string())?,
    };
    let size = zim.file.metadata()?.len();
    let h = zim.bytes(0, 80)?;
    ensure!(
        u32_of(&h) == 0x044D_495A,
        "{} is not a ZIM file",
        path.display()
    );
    let (entries, clusters) = (u32_of(&h[24..]) as usize, u32_of(&h[28..]) as usize);
    let urls = zim.u64s(u64_of(&h[32..]), entries)?;
    let mut places = zim.u64s(u64_of(&h[48..]), clusters)?;
    places.push(size - 16);
    let mimes = zim.bytes(u64_of(&h[56..]), 4096.min(size as usize - 80))?;
    let html = mimes
        .split(|b| *b == 0)
        .take_while(|m| !m.is_empty())
        .position(|m| m.starts_with(b"text/html"))
        .context("no pages in the file")?;
    let mut all: Vec<Option<Dirent>> = Vec::with_capacity(entries);
    for at in urls {
        let n = usize::try_from(2048.min(size - at))?;
        all.push(dirent(&zim.bytes(at, n)?, html));
    }
    let mut of: BTreeMap<u32, Vec<(u32, usize)>> = BTreeMap::new();
    for (i, d) in all.iter().enumerate() {
        match d {
            Some(Dirent {
                to: Ok((c, b)),
                html: true,
                ..
            }) => of.entry(*c).or_default().push((*b, i)),
            Some(Dirent {
                to: Err(to), title, ..
            }) => {
                if let Some(Some(t)) = all.get(*to as usize)
                    && t.html
                {
                    each(Entry::Name(title.clone(), t.title.clone()))?;
                }
            }
            _ => {}
        }
    }
    for (c, list) in of {
        let (from, to) = (places[c as usize], places[c as usize + 1]);
        // The clusters need not lie in order.
        let n = if to > from {
            to - from
        } else {
            (size - from).min(64 << 20)
        };
        let data = cluster(&zim.bytes(from, usize::try_from(n)?)?)?;
        for (b, i) in list {
            let Some(d) = &all[i] else { continue };
            let Some(page) = blob(&data, b as usize) else {
                continue;
            };
            each(Entry::Article(
                d.title.clone(),
                words_of(&String::from_utf8_lossy(page)),
            ))?;
        }
    }
    Ok(())
}

fn dirent(b: &[u8], html: usize) -> Option<Dirent> {
    let mime = usize::from(u16::from_le_bytes([b[0], b[1]]));
    let space = b[3];
    if space != b'C' && space != b'A' {
        return None;
    }
    let (to, rest) = match mime {
        0xffff => (Err(u32_of(&b[8..])), &b[12..]),
        0xfffe | 0xfffd => return None,
        _ => (Ok((u32_of(&b[8..]), u32_of(&b[12..]))), &b[16..]),
    };
    let mut parts = rest.split(|x| *x == 0).map(|p| String::from_utf8_lossy(p));
    let url = parts.next()?;
    let title = parts.next().filter(|t| !t.is_empty());
    let title = title.unwrap_or_else(|| url.replace('_', " ").into());
    Some(Dirent {
        title: title.into_owned(),
        to,
        html: mime == html,
    })
}

/// With one byte of its kind before it.
fn cluster(b: &[u8]) -> Result<Vec<u8>> {
    let mut out = vec![b[0]];
    match b[0] & 15 {
        0 | 1 => out.extend_from_slice(&b[1..]),
        5 => {
            let mut z = ruzstd::decoding::StreamingDecoder::new(&b[1..])
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            z.read_to_end(&mut out)?;
        }
        k => bail!("clusters of kind {k} are not read"),
    }
    Ok(out)
}
fn blob(cluster: &[u8], i: usize) -> Option<&[u8]> {
    let wide = if cluster[0] & 16 == 0 { 4 } else { 8 };
    let data = &cluster[1..];
    let at = |i: usize| {
        let b = data.get(i * wide..(i + 1) * wide)?;
        usize::try_from(if wide == 4 {
            u64::from(u32_of(b))
        } else {
            u64_of(b)
        })
        .ok()
    };
    data.get(at(i)?..at(i + 1)?)
}

/// Sections in which nothing is told.
const LISTS: &[&str] = &[
    "примечани",
    "литератур",
    "ссылки",
    "см. также",
    "источники",
    "галере",
    "комментари",
    "дереккөз",
    "сілтеме",
    "әдебиет",
    "тағы қараңыз",
    "references",
    "external links",
    "see also",
    "notes",
    "further reading",
    "sources",
    "bibliography",
    "gallery",
    "библиография",
    "топографические карты",
];
const SKIP: &[&str] = &[
    "style",
    "script",
    "table",
    "figure",
    "math",
    "audio",
    "video",
    "noscript",
    "head",
    "footer",
    "svg",
    "ul-gallery",
];
const BOX: &[&str] = &[
    "hatnote",
    "dablink",
    "navbox",
    "infobox",
    "thumb",
    "reflist",
    "references",
    "mw-references",
    "metadata",
    "ambox",
    "gallery",
    "toc",
    "noprint",
    "geo-",
    "coordinates",
    "mw-editsection",
    "zim-footer",
    "refbegin",
    "ts-",
];

/// Text of a page: paragraphs and lists, a line each.
fn words_of(page: &str) -> String {
    let mut out = String::new();
    let mut rest = page;
    // The tag that is skipped and how deep it lies in itself.
    let mut skip: Option<(String, u32)> = None;
    let mut list = false;
    let mut head: Option<(usize, bool)> = None;
    while let Some(i) = rest.find('<') {
        let text = &rest[..i];
        if skip.is_none() && (!list || head.is_some()) {
            unescape(text, &mut out);
        }
        rest = &rest[i..];
        if let Some(r) = rest.strip_prefix("<!--") {
            rest = r.find("-->").map_or("", |e| &r[e + 3..]);
            continue;
        }
        let Some(end) = rest.find('>') else { break };
        let tag = &rest[1..end];
        rest = &rest[end + 1..];
        let close = tag.starts_with('/');
        let name: String = tag
            .trim_start_matches('/')
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase();
        if let Some((s, deep)) = &mut skip {
            if *s == name && !tag.ends_with('/') {
                *deep = if close { *deep - 1 } else { *deep + 1 };
                if *deep == 0 {
                    skip = None;
                }
            }
            continue;
        }
        if !close && !tag.ends_with('/') {
            let class = tag
                .split("class=\"")
                .nth(1)
                .and_then(|c| c.split('"').next())
                .unwrap_or("");
            let boxed = matches!(name.as_str(), "div" | "span" | "ol" | "ul" | "aside" | "p")
                && class
                    .split(' ')
                    .any(|c| BOX.iter().any(|b| c.starts_with(b)));
            if name == "sup" {
                // "км²", and not the number of a note.
                let e = rest.find("</sup>").unwrap_or(0);
                match rest[..e].trim() {
                    "2" => out.push('²'),
                    "3" => out.push('³'),
                    _ => {}
                }
                rest = rest.get(e + 6..).unwrap_or("");
                continue;
            }
            if SKIP.contains(&name.as_str()) || boxed {
                skip = Some((name, 1));
                continue;
            }
        }
        match name.as_str() {
            "h2" | "h3" | "h4" | "h1" if !close => {
                out.push('\n');
                head = Some((out.len(), name == "h2" || name == "h1"));
            }
            "h2" | "h3" | "h4" | "h1" => {
                if let Some((from, great)) = head.take() {
                    let title = out[from..].trim().to_lowercase();
                    let of_lists = LISTS.iter().any(|l| title.starts_with(l));
                    if great || of_lists {
                        list = of_lists;
                    }
                    let said = out[from..].trim().to_owned();
                    out.truncate(from);
                    if !of_lists && !list && name != "h1" && !said.is_empty() {
                        out.push(crate::text::HEAD);
                        out += &said;
                        out.push('\n');
                    }
                }
            }
            "p" | "div" | "li" | "br" | "dd" | "dt" | "section" | "details" | "summary" => {
                out.push('\n')
            }
            _ => {}
        }
    }
    out
}

fn unescape(s: &str, out: &mut String) {
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.find(';').filter(|e| *e < 10) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let code = &rest[1..end];
        let c = match code {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "nbsp" => Some(' '),
            _ => code
                .strip_prefix("#x")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| code.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        out.extend(c);
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
}

#[cfg(test)]
mod tests {
    use super::words_of;

    #[test]
    fn a_page_gives_its_paragraphs_without_boxes_notes_and_lists_of_books() {
        let page = "<html><head><title>x</title></head><body><h1>Озеро</h1><table><tr><td>box<table></table></td></tr></table><p>Площадь&nbsp;— 5&#160;км<sup>2</sup><sup class=\"reference\">[1]</sup>.</p><h2>История</h2><p>Давно.</p><h2>Примечания</h2><p>книга</p></body></html>";
        let said: Vec<String> = words_of(page)
            .lines()
            .map(|l| l.replace('\u{a0}', " ").trim().to_owned())
            .filter(|l| !l.is_empty())
            .collect();
        assert_eq!(said, ["Площадь — 5 км².", "\u{1}История", "Давно."]);
    }
}
