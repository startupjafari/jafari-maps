//! Puts the base together from lines of JSON, one subject each.

use crate::text::{clean, fold, key, stem, words};
use crate::zim::Entry;
use anyhow::{Context, Result};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::BufRead;
use std::path::{Path, PathBuf};

const LANGS: [&str; 3] = ["ru", "kk", "en"];

#[derive(Deserialize)]
struct Subject {
    q: i64,
    n: i64,
    #[serde(default)]
    label: BTreeMap<String, String>,
    #[serde(default)]
    desc: BTreeMap<String, String>,
    #[serde(default)]
    names: BTreeMap<String, Vec<String>>,
    /// Titles of the articles.
    #[serde(default)]
    title: BTreeMap<String, String>,
    #[serde(default)]
    facts: BTreeMap<String, Vec<Fact>>,
    #[serde(default)]
    kind: Vec<String>,
    at: Option<[f64; 2]>,
}
#[derive(Deserialize)]
struct Fact {
    q: Option<i64>,
    v: Option<Value>,
}

/// `detail=full`: without the places of words nothing is ranked, and there is no error.
const TABLES: &str = "
PRAGMA journal_mode = OFF; PRAGMA synchronous = OFF; PRAGMA page_size = 8192;
CREATE TABLE item(id INTEGER PRIMARY KEY, n INTEGER NOT NULL, lon REAL, lat REAL, kind TEXT NOT NULL);
CREATE TABLE word(id INTEGER, lang TEXT, label TEXT, about TEXT, PRIMARY KEY(id, lang)) WITHOUT ROWID;
CREATE TABLE art(id INTEGER, lang TEXT, title TEXT, size INTEGER, body BLOB, PRIMARY KEY(id, lang));
CREATE TABLE fact(id INTEGER, p TEXT, k INTEGER, q INTEGER, v, PRIMARY KEY(id, p, k)) WITHOUT ROWID;
CREATE TABLE name(key TEXT, id INTEGER, said TEXT, main INTEGER, PRIMARY KEY(key, id, said)) WITHOUT ROWID;
CREATE TABLE df(stem TEXT PRIMARY KEY, n INTEGER) WITHOUT ROWID;
CREATE VIRTUAL TABLE doc USING fts5(title, body, content='', columnsize=1, detail=full, tokenize=\"unicode61 remove_diacritics 0\");
CREATE TABLE of(row INTEGER PRIMARY KEY, id INTEGER, lang TEXT);
";

/// "Каинды (озеро)" is called "Каинды".
fn bare(title: &str) -> &str {
    title.split(" (").next().unwrap_or(title).trim()
}

/// Longer articles are cut: the main thing is said before.
const LONGEST: usize = 200_000;
/// How known an article is that nobody has counted.
const COMMON: i64 = 12;

struct Build<'a> {
    tx: rusqlite::Transaction<'a>,
    /// Subjects by the titles of their articles.
    titles: HashMap<(&'static str, String), i64>,
    df: HashMap<String, i64>,
    row: i64,
    strange: i64,
}

impl Build<'_> {
    fn name(&self, id: i64, name: &str, main: bool) -> Result<()> {
        let k = key(name);
        if !k.is_empty() && k.split(' ').count() <= 6 {
            self.tx
                .prepare_cached("INSERT OR IGNORE INTO name VALUES(?,?,?,?)")?
                .execute(params![k, id, fold(name), main])?;
        }
        Ok(())
    }

    fn subject(&mut self, s: &Subject) -> Result<()> {
        self.tx
            .prepare_cached("INSERT INTO item VALUES(?,?,?,?,?)")?
            .execute(params![
                s.q,
                s.n,
                s.at.map(|a| a[0]),
                s.at.map(|a| a[1]),
                s.kind.join(" ")
            ])?;
        for lang in LANGS {
            let title = s.title.get(lang);
            let label = s
                .label
                .get(lang)
                .map(String::as_str)
                .or(title.map(|t| bare(t)));
            if let Some(label) = label {
                self.tx
                    .prepare_cached("INSERT INTO word VALUES(?,?,?,?)")?
                    .execute(params![s.q, lang, label, s.desc.get(lang)])?;
            }
            // What only a fact speaks of is not a subject of its own.
            if s.n == 0 {
                continue;
            }
            if let Some(t) = title {
                self.titles.insert((lang, t.clone()), s.q);
            }
            for (name, main) in label.map(|l| (l, true)).into_iter().chain(
                s.names
                    .get(lang)
                    .into_iter()
                    .flatten()
                    .map(|n| (bare(n), false)),
            ) {
                self.name(s.q, name, main)?;
            }
        }
        for (p, list) in &s.facts {
            for (k, f) in list.iter().enumerate() {
                let v = match &f.v {
                    Some(Value::Number(n)) => {
                        rusqlite::types::Value::Real(n.as_f64().unwrap_or(0.0))
                    }
                    Some(Value::String(s)) => rusqlite::types::Value::Text(s.clone()),
                    _ => rusqlite::types::Value::Null,
                };
                self.tx
                    .prepare_cached("INSERT INTO fact VALUES(?,?,?,?,?)")?
                    .execute(params![s.q, p, k as i64, f.q, v])?;
            }
        }
        Ok(())
    }

    fn article(&mut self, lang: &'static str, title: String, body: &str) -> Result<()> {
        let mut body = clean(body);
        if body.chars().count() < 60 || title.contains("(значения)") {
            return Ok(());
        }
        if let Some((cut, _)) = body.char_indices().nth(LONGEST) {
            let cut = body[..cut].rfind('\n').unwrap_or(cut);
            body.truncate(cut);
        }
        let id = if let Some(id) = self.titles.get(&(lang, title.clone())) {
            *id
        } else {
            self.strange -= 1;
            let id = self.strange;
            self.tx
                .prepare_cached("INSERT INTO item VALUES(?,?,NULL,NULL,'')")?
                .execute([id, COMMON])?;
            self.tx
                .prepare_cached("INSERT INTO word VALUES(?,?,?,NULL)")?
                .execute(params![id, lang, bare(&title)])?;
            self.name(id, bare(&title), true)?;
            self.titles.insert((lang, title.clone()), id);
            id
        };
        let packed = zstd::bulk::compress(body.as_bytes(), 12)?;
        let new = self
            .tx
            .prepare_cached("INSERT OR IGNORE INTO art VALUES(?,?,?,?,?)")?
            .execute(params![id, lang, title, body.len() as i64, packed])?;
        // The first file that has it is the fullest.
        if new == 0 {
            return Ok(());
        }
        let stems = |s: &str| words(s).iter().map(|w| stem(w.1)).collect::<Vec<_>>();
        let (title, said) = (stems(&title), stems(&body));
        for w in title.iter().chain(&said).collect::<HashSet<_>>() {
            *self.df.entry(w.clone()).or_default() += 1;
        }
        self.row += 1;
        self.tx
            .prepare_cached("INSERT INTO doc(rowid, title, body) VALUES(?,?,?)")?
            .execute(params![self.row, title.join(" "), said.join(" ")])?;
        self.tx
            .prepare_cached("INSERT INTO of VALUES(?,?,?)")?
            .execute(params![self.row, id, lang])?;
        Ok(())
    }
}

/// `from`: subjects with facts, a line of JSON each. `articles`: ZIM files by
/// languages, the fullest first. How many articles there are in it.
pub fn build(from: &Path, articles: &[(String, PathBuf)], to: &Path) -> Result<i64> {
    let part = to.with_extension("part");
    if part.exists() {
        std::fs::remove_file(&part)?;
    }
    let mut db = Connection::open(&part)?;
    db.execute_batch(TABLES)?;
    let row = {
        let mut b = Build {
            tx: db.transaction()?,
            titles: HashMap::new(),
            df: HashMap::new(),
            row: 0,
            strange: 0,
        };
        let file = std::fs::File::open(from).with_context(|| from.display().to_string())?;
        for line in std::io::BufReader::new(file).lines() {
            b.subject(&serde_json::from_str(&line?)?)?;
        }
        for (lang, zim) in articles {
            let lang = LANGS
                .into_iter()
                .find(|l| l == lang)
                .context("a language is ru, kk or en")?;
            let mut names = Vec::new();
            crate::zim::read(zim, |e| {
                match e {
                    Entry::Article(title, body) => b.article(lang, title, &body)?,
                    Entry::Name(name, title) => names.push((name, title)),
                }
                Ok(())
            })?;
            for (name, title) in names {
                if let Some(id) = b.titles.get(&(lang, title)) {
                    b.name(*id, bare(&name), false)?;
                }
            }
        }
        let Build { tx, df, row, .. } = b;
        for (w, n) in df.iter().filter(|x| *x.1 > 1) {
            tx.prepare_cached("INSERT INTO df VALUES(?,?)")?
                .execute(params![w, n])?;
        }
        tx.execute("INSERT INTO df VALUES('', ?)", [row])?;
        tx.commit()?;
        row
    };
    db.execute_batch(
        "CREATE INDEX fact_of ON fact(p, q); CREATE INDEX item_at ON item(lat, lon); INSERT INTO doc(doc) VALUES('optimize'); ANALYZE;",
    )?;
    db.close().map_err(|e| e.1)?;
    std::fs::rename(&part, to)?;
    Ok(row)
}
