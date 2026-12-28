use crate::rel::{self, CLASSES, EMPTY, LEAST, MOST, RELS, Rel, WHERE, has, is_empty, is_kind};
use crate::sense::{self, Want};
use crate::text::{fold, sentences, stem, stem_kk, told, words};
use anyhow::Result;
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde::Serialize;
use std::collections::HashSet;
use std::path::Path;
use std::sync::Mutex;

#[derive(Clone, Debug, Serialize)]
pub struct Subject {
    pub id: i64,
    pub name: String,
    pub about: Option<String>,
    pub at: Option<[f64; 2]>,
    pub kind: String,
}
#[derive(Clone, Debug, Default, Serialize)]
pub struct Value {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<[f64; 2]>,
    /// A number in units of SI, or a date.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<serde_json::Value>,
}
#[derive(Clone, Debug, Serialize)]
pub struct Source {
    pub title: String,
    pub lang: String,
}
#[derive(Clone, Debug, Serialize)]
pub struct Answer {
    /// What was asked: "capital", "greatest", "about", "found", "near".
    pub is: String,
    pub subject: Subject,
    /// The property of `values`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<&'static str>,
    pub values: Vec<Value>,
    pub said: Vec<String>,
    pub source: Option<Source>,
    /// Sentences of the article nearest to the question, to be read by the model.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub near: Vec<String>,
    /// How much of the question is answered, from 0 to 1.
    pub sure: f64,
}

pub struct Know {
    db: Mutex<Connection>,
}

struct Word {
    folded: String,
    stem: String,
    /// By a Kazakh ending, when that gives another one.
    also: Option<String>,
    great: bool,
}
struct Found {
    id: i64,
    kind: String,
    from: usize,
    to: usize,
    score: f64,
}

const LANGS: [&str; 3] = ["ru", "kk", "en"];
fn order(lang: &str) -> [&'static str; 3] {
    match lang {
        "kk" => ["kk", "ru", "en"],
        "en" => ["en", "ru", "kk"],
        _ => ["ru", "en", "kk"],
    }
}

impl Know {
    pub fn open(file: &Path) -> Result<Self> {
        let db = Connection::open_with_flags(
            file,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        db.execute_batch("PRAGMA mmap_size = 1073741824; PRAGMA cache_size = -8000;")?;
        db.query_row("SELECT count(*) FROM df WHERE stem = ''", [], |r| {
            r.get::<_, i64>(0)
        })?;
        Ok(Self { db: Mutex::new(db) })
    }

    /// `lang`: in which it is to be answered. `before`: what was spoken of, for "and what is its area?".
    pub fn ask(&self, text: &str, lang: &str, before: Option<i64>) -> Result<Option<Answer>> {
        let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        // Here the Earth is spoken of itself, not "in the world".
        let aged = fold(text).contains("сколько лет");
        let ask = Ask {
            db: &db,
            lang: LANGS.iter().find(|l| **l == lang).copied().unwrap_or("ru"),
            words: words(text)
                .iter()
                .enumerate()
                .map(|(i, w)| Word {
                    folded: match fold(w.1) {
                        f if aged && f == "земле" => "земля".into(),
                        f => f,
                    },
                    stem: stem(w.1),
                    also: (lang == "kk")
                        .then(|| stem_kk(w.1))
                        .filter(|s| *s != stem(w.1)),
                    great: i > 0 && w.1.starts_with(char::is_uppercase),
                })
                .collect(),
        };
        ask.answer(before)
    }
}

struct Ask<'a> {
    db: &'a Connection,
    lang: &'static str,
    words: Vec<Word>,
}

impl Ask<'_> {
    fn answer(&self, before: Option<i64>) -> Result<Option<Answer>> {
        if self.words.is_empty() || self.words.len() > 60 {
            return Ok(None);
        }
        let folded: Vec<String> = self.words.iter().map(|w| w.folded.clone()).collect();
        let mut found = self.names()?;
        if let Some(a) = self.greatest(&folded, &found)? {
            return Ok(Some(a));
        }
        if let Some(a) = self.millions(&folded, &found)? {
            return Ok(Some(a));
        }
        let person = folded
            .iter()
            .any(|w| matches!(w.as_str(), "кто" | "кем" | "кім" | "who"));
        // "Who built it" asks for a name and not for a year.
        let rels: Vec<&Rel> = RELS
            .iter()
            .filter(|r| {
                has(&folded, r.words) && !(person && matches!(r.id, "founded" | "born" | "died"))
            })
            .collect();
        // "Which countries are in it" is not "where is it".
        let place = has(&folded, WHERE) && !has(&folded, MEMBERS) && !has(&folded, rel::LIVES);
        for f in &mut found {
            let is = |k: &str| f.kind.split(' ').any(|x| x == k);
            if rels.iter().any(|r| r.kinds.iter().any(|k| is(k))) {
                f.score += 4.0;
            }
            if person && rels.is_empty() && is("person") {
                f.score += 5.0;
            }
            if place && !f.kind.is_empty() && !is("person") {
                f.score += 1.5;
            }
            // "The city of Turkestan" is not the land.
            if folded.iter().any(|w| rel::kind_of(w).is_some_and(is)) {
                f.score += 3.0;
            }
            // The words of the question itself name things as well: "capital", "river".
            let own = self.words[f.from..f.to].iter().all(|w| {
                rels.iter()
                    .any(|r| has(std::slice::from_ref(&w.folded), r.words))
            });
            if own {
                f.score -= 9.0;
            }
            // "Қазақ хандығы": the first word only says whose khanate it is.
            if self.lang == "kk"
                && let Some(next) = self.words.get(f.to).map(|w| w.folded.as_str())
                && next.ends_with(['ы', 'і'])
                && !is_empty(next)
                && !is_kind(next)
                && sense::like(next).is_empty()
                && !(rels.iter()).any(|r| has(&folded_one(next), r.words))
            {
                f.score -= 20.0;
            }
            // "Киіктер саны": a word of what is asked is not what is asked about.
            if self.lang == "kk"
                && f.to == f.from + 1
                && !sense::like(&self.words[f.from].folded).is_empty()
            {
                f.score -= 3.5;
            }
            if self.words[f.from..f.to].iter().all(|w| is_kind(&w.folded)) {
                f.score -= 3.5;
            }
        }
        found.sort_by(|a, b| b.score.total_cmp(&a.score));
        found.retain(|f| f.score > 2.0);
        // The first that has the fact is meant: "the capital of the country Chile".
        for f in found.iter().take(5) {
            for r in &rels {
                if (r.kinds.is_empty()
                    || r.kinds.iter().any(|k| f.kind.split(' ').any(|x| x == *k)))
                    && let Some(a) = self.fact(f, r)?
                {
                    return Ok(Some(a));
                }
            }
        }
        if let Some(a) = self.members(&folded, &found)? {
            return Ok(Some(a));
        }
        let mut main = found.into_iter().next();
        if main.is_none()
            && let Some(id) = before
        {
            main = self
                .db
                .query_row("SELECT kind FROM item WHERE id = ?", [id], |r| {
                    Ok(Found {
                        id,
                        kind: r.get(0)?,
                        from: 0,
                        to: 0,
                        score: 3.0,
                    })
                })
                .optional()?;
        }
        if let Some(f) = &main {
            let is = |k: &&str| f.kind.split(' ').any(|x| x == *k);
            for r in &rels {
                if !r.kinds.is_empty() && !r.kinds.iter().any(is) {
                    continue;
                }
                if let Some(a) = self.fact(f, r)? {
                    return Ok(Some(a));
                }
            }
            if rels.is_empty()
                && has(&folded, SIGHTS)
                && (is(&"town") || is(&"land"))
                && let Some(a) = self.sights(f)?
            {
                return Ok(Some(a));
            }
            if place && rels.is_empty() {
                return self.place(f).map(Some);
            }
            let want = sense::want(&folded);
            for r in &rels {
                if !r.kinds.is_empty() && !r.kinds.iter().any(is) {
                    continue;
                }
                if let Some(a) = self.quoted(f, r)?
                    && a.source.as_ref().is_some_and(|s| s.lang == self.lang)
                    && a.said.iter().all(|s| sense::fits(want, s))
                {
                    return Ok(Some(a));
                }
            }
        }
        self.quote(main.as_ref())
    }

    // ------------------------------------------------------------- subjects --
    fn names(&self) -> Result<Vec<Found>> {
        let mut out: Vec<Found> = Vec::new();
        let n = self.words.len();
        let mut q = self.db.prepare_cached(
            "SELECT i.id, i.n, i.kind, max(n.said = ?2), max(n.main) FROM name n JOIN item i ON i.id = n.id WHERE n.key = ?1 GROUP BY i.id ORDER BY i.n DESC LIMIT 12",
        )?;
        // Whether capital letters say anything.
        let capitals = self.words.iter().any(|w| w.great);
        for from in 0..n {
            for to in (from + 1..=n.min(from + 5)).rev() {
                let part = &self.words[from..to];
                if part.iter().all(|w| {
                    is_empty(&w.folded)
                        || w.folded.chars().count() < 2
                        || self.lang == "kk" && has(std::slice::from_ref(&w.folded), rel::LIVES)
                }) {
                    continue;
                }
                if part.len() > 1
                    && (is_empty(&part[0].folded) || is_empty(&part[part.len() - 1].folded))
                {
                    continue;
                }
                let join = |f: fn(&Word) -> &str| part.iter().map(f).collect::<Vec<_>>().join(" ");
                let (key, said) = (join(|w| &w.stem), join(|w| &w.folded));
                let great = part.iter().any(|w| w.great);
                let mut rows = Vec::new();
                // "Китая" is of "Китай", and by its ending could be of "Кито".
                let whole = ["ая", "аю", "ае", "аем"]
                    .iter()
                    .find_map(|e| said.strip_suffix(e))
                    .map(|s| format!("{s}ай"));
                let other = part.iter().any(|w| w.also.is_some()).then(|| {
                    let k = join(|w| w.also.as_ref().unwrap_or(&w.stem));
                    (k, said.clone())
                });
                for (key, said) in [(key, said)]
                    .into_iter()
                    .chain(other)
                    .chain(whole.map(|w| (crate::text::key(&w), w)))
                {
                    let got = q.query_map(params![key, said], |r| {
                        Ok((
                            r.get::<_, i64>(0)?,
                            r.get::<_, i64>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, bool>(3)?,
                            r.get::<_, bool>(4)?,
                        ))
                    })?;
                    rows.extend(got.collect::<Result<Vec<_>, _>>()?);
                }
                for (id, n, kind, same, main) in rows {
                    let score = (n.max(1) as f64).ln()
                        + 2.5 * (part.len() - 1) as f64
                        + if same { 0.8 } else { 0.0 }
                        + if main { 1.2 } else { 0.0 }
                        + if great {
                            2.0
                        } else if capitals {
                            -2.5
                        } else {
                            0.0
                        };
                    out.push(Found {
                        id,
                        kind,
                        from,
                        to,
                        score,
                    });
                }
            }
        }
        Ok(out)
    }

    fn word(&self, id: i64) -> Result<(String, Option<String>)> {
        let (name, about) = self.labelled(id)?;
        // The town is called so in its own country, in Russian too; Wikipedia keeps the old name.
        Ok((
            if id == 35493 && self.lang == "ru" {
                "Алматы".into()
            } else {
                name
            },
            about,
        ))
    }
    fn labelled(&self, id: i64) -> Result<(String, Option<String>)> {
        for lang in order(self.lang) {
            let w: Option<(Option<String>, Option<String>)> = self
                .db
                .prepare_cached("SELECT label, about FROM word WHERE id = ? AND lang = ?")?
                .query_row(params![id, lang], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()?;
            if let Some((Some(label), about)) = w {
                return Ok((label, about));
            }
        }
        Ok((format!("Q{id}"), None))
    }
    fn subject(&self, id: i64) -> Result<Subject> {
        let (name, about) = self.word(id)?;
        let (lon, lat, kind): (Option<f64>, Option<f64>, String) = self
            .db
            .prepare_cached("SELECT lon, lat, kind FROM item WHERE id = ?")?
            .query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(Subject {
            id,
            name,
            about,
            at: lon.zip(lat).map(|(a, b)| [a, b]),
            kind,
        })
    }

    // ---------------------------------------------------------------- facts --
    fn values(&self, id: i64, p: &str) -> Result<Vec<Value>> {
        let rows: Vec<(Option<i64>, rusqlite::types::Value)> = self
            .db
            .prepare_cached("SELECT q, v FROM fact WHERE id = ? AND p = ? ORDER BY k LIMIT 24")?
            .query_map(params![id, p], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        rows.into_iter()
            .map(|(q, v)| {
                Ok(match q {
                    Some(q) => {
                        let s = self.subject(q)?;
                        Value {
                            name: Some(s.name),
                            at: s.at,
                            value: None,
                        }
                    }
                    None => Value {
                        value: Some(plain(v)),
                        ..Value::default()
                    },
                })
            })
            .collect()
    }

    fn fact(&self, f: &Found, r: &Rel) -> Result<Option<Answer>> {
        for p in r.props {
            let mut values = self.values(f.id, p)?;
            if r.id == "seas" {
                let salt = |n: &str| {
                    [
                        "мор",
                        "океан",
                        "залив",
                        "теңіз",
                        "мұхит",
                        "sea",
                        "ocean",
                        "gulf",
                        "bay",
                    ]
                    .iter()
                    .any(|w| fold(n).contains(w))
                };
                values.retain(|v| v.name.as_deref().is_some_and(salt));
            }
            // Nobody looks for himself.
            let mut seen = HashSet::new();
            values.retain(|v| v.name.as_ref().is_none_or(|n| seen.insert(n.clone())));
            if values.is_empty() {
                continue;
            }
            if r.id == "born" || r.id == "died" {
                values.truncate(1);
                values.extend(self.values(f.id, r.props[1])?.into_iter().take(1));
            }
            let names: Vec<String> = values
                .iter()
                .filter_map(|v| v.name.as_deref())
                .filter_map(|n| words(n).last().map(|w| stem(w.1)))
                .collect();
            let (mut said, source) = self.with_words(f.id, r.said)?;
            // A sentence that does not name the answer is about something else.
            if !names.is_empty()
                && r.id != "language"
                && !said
                    .iter()
                    .any(|s| words(s).iter().any(|w| names.contains(&stem(w.1))))
            {
                said.clear();
            }
            return Ok(Some(Answer {
                is: r.id.into(),
                subject: self.subject(f.id)?,
                by: None,
                values,
                said,
                source,
                near: vec![],
                sure: 1.0,
            }));
        }
        Ok(None)
    }

    /// A sentence of the article with one of these words.
    fn with_words(&self, id: i64, said: &[&str]) -> Result<(Vec<String>, Option<Source>)> {
        let Some((body, source)) = self.article(id)? else {
            return Ok((Vec::new(), None));
        };
        let one = sentences(&body).into_iter().find(|s| {
            words(s)
                .iter()
                .any(|w| said.iter().any(|p| fold(w.1).starts_with(p)))
                || said.iter().any(|p| p.contains('²') && s.contains(p))
        });
        Ok((one.into_iter().collect(), Some(source)))
    }
    fn quoted(&self, f: &Found, r: &Rel) -> Result<Option<Answer>> {
        let (said, source) = self.with_words(f.id, r.said)?;
        if said.is_empty() {
            return Ok(None);
        }
        Ok(Some(Answer {
            is: "found".into(),
            subject: self.subject(f.id)?,
            by: None,
            values: vec![],
            said,
            source,
            near: vec![],
            sure: 0.8,
        }))
    }

    fn place(&self, f: &Found) -> Result<Answer> {
        let mut values = Vec::new();
        for p in ["P131", "P17"] {
            values.extend(
                self.values(f.id, p)?
                    .into_iter()
                    .take(if p == "P17" { 6 } else { 1 }),
            );
        }
        let mut seen = HashSet::new();
        values.retain(|v| v.name.as_ref().is_some_and(|n| seen.insert(n.clone())));
        let (said, source) = self.first(f.id, 2)?;
        Ok(Answer {
            is: "where".into(),
            subject: self.subject(f.id)?,
            by: None,
            values,
            said,
            source,
            near: vec![],
            sure: 1.0,
        })
    }

    // ------------------------------------------------------------- articles --
    fn article(&self, id: i64) -> Result<Option<(String, Source)>> {
        for lang in order(self.lang) {
            let got: Option<(String, i64, Vec<u8>)> = self
                .db
                .prepare_cached("SELECT title, size, body FROM art WHERE id = ? AND lang = ?")?
                .query_row(params![id, lang], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .optional()?;
            if let Some((title, size, body)) = got {
                let body =
                    String::from_utf8(zstd::bulk::decompress(&body, usize::try_from(size)?)?)?;
                let left = [
                    "Категории:",
                    "Категория:",
                    "Координаттар:",
                    "Санат:",
                    "Санаттар:",
                ];
                let body = body
                    .lines()
                    .filter(|l| !left.iter().any(|x| l.starts_with(x) && l.len() < 60))
                    .collect::<Vec<_>>()
                    .join("\n");
                return Ok(Some((
                    body,
                    Source {
                        title,
                        lang: lang.into(),
                    },
                )));
            }
        }
        Ok(None)
    }
    fn first(&self, id: i64, n: usize) -> Result<(Vec<String>, Option<Source>)> {
        Ok(match self.article(id)? {
            Some((body, s)) => (sentences(&body).into_iter().take(n).collect(), Some(s)),
            None => (Vec::new(), None),
        })
    }

    fn weight(&self, w: &str) -> Result<f64> {
        let mut q = self.db.prepare_cached("SELECT n FROM df WHERE stem = ?")?;
        let all: i64 = q.query_row([""], |r| r.get(0))?;
        let n: i64 = q.query_row([w], |r| r.get(0)).optional()?.unwrap_or(1);
        Ok((all as f64 / n as f64).ln().max(0.2))
    }

    /// The sentences that have the most of the words of the question.
    fn quote(&self, main: Option<&Found>) -> Result<Option<Answer>> {
        let mut asked: Vec<Term> = Vec::new();
        let want_many = self.words.iter().any(|w| w.folded == "сколько");
        for (i, w) in self.words.iter().enumerate() {
            if is_empty(&w.folded)
                || w.folded.chars().count() < 3
                || main.is_some() && is_kind(&w.folded)
                || main.is_some_and(|f| (f.from..f.to).contains(&i))
            {
                continue;
            }
            if !asked.iter().any(|a| a.stem == w.stem) {
                asked.push(Term {
                    stem: w.stem.clone(),
                    like: (sense::like(&w.folded).into_iter().map(str::to_owned))
                        .chain(w.also.clone().filter(|s| s.chars().count() > 3))
                        .collect(),
                    weight: self.weight(&w.stem)?,
                });
            }
        }
        // "How old is the Earth": both words are of no weight elsewhere.
        if self
            .words
            .windows(2)
            .any(|w| w[0].folded == "сколько" && w[1].folded == "лет")
        {
            asked.push(Term {
                stem: "возраст".into(),
                like: ["миллиард", "млрд", "возраст"].map(str::to_owned).into(),
                weight: 4.0,
            });
        }
        // "How many are left" asks for all that there are, not for a word of the past.
        for a in &mut asked {
            if want_many && a.stem.starts_with("остал") {
                a.stem = stem("общая");
                a.like = ["насчитыва", "численност", "популяц", "особ"]
                    .map(str::to_owned)
                    .into();
            }
        }
        let total: f64 = asked.iter().map(|a| a.weight).sum();
        let folded: Vec<String> = self.words.iter().map(|w| w.folded.clone()).collect();
        let want = sense::want(&folded);
        if let Some(f) = main
            && asked.is_empty()
        {
            let (said, source) = self.first(f.id, 4)?;
            let subject = self.subject(f.id)?;
            if said.is_empty() && subject.about.is_none() {
                return Ok(None);
            }
            return Ok(Some(Answer {
                is: "about".into(),
                subject,
                by: None,
                values: vec![],
                said,
                source,
                near: vec![],
                sure: 1.0,
            }));
        }
        // "(1 қыркүйек 1939 – 2 қыркүйек 1945)": when it began and ended is said first.
        if let Some(f) = main
            && want == Want::When
            && has(
                &folded,
                &[
                    "аяқтал",
                    "бітті",
                    "бастал",
                    "начал",
                    "закончи",
                    "кончи",
                    "заверши",
                ],
            )
        {
            let (said, source) = self.first(f.id, 1)?;
            if said.first().is_some_and(|s| sense::spans(s))
                && source.as_ref().is_some_and(|s| s.lang == self.lang)
            {
                return Ok(Some(Answer {
                    is: "found".into(),
                    subject: self.subject(f.id)?,
                    by: None,
                    values: vec![],
                    said,
                    source,
                    near: vec![],
                    sure: 0.8,
                }));
            }
        }
        let name: Vec<&str> = main
            .map(|f| {
                self.words[f.from..f.to]
                    .iter()
                    .map(|w| w.stem.as_str())
                    .collect()
            })
            .unwrap_or_default();
        let mut best: Option<(f64, i64, Vec<String>, Source, f64)> = None;
        let mut try_one = |id: i64, own: f64| -> Result<()> {
            let strange = main.is_none();
            let Some((body, source)) = self.article(id)? else {
                return Ok(());
            };
            let title: HashSet<String> = words(&source.title).iter().map(|w| stem(w.1)).collect();
            // What the article is about must have been asked for.
            if strange && !asked.iter().any(|a| title.contains(&a.stem)) {
                return Ok(());
            }
            if own < 0.0 && !name.iter().all(|w| title.contains(*w)) {
                return Ok(());
            }
            let list = told(&body);
            for (i, (head, s)) in list.iter().enumerate() {
                let has: HashSet<String> = words(s).iter().map(|w| stem(w.1)).collect();
                let head: HashSet<String> = words(head).iter().map(|w| stem(w.1)).collect();
                // Its own words, and those of what it stands under.
                let (mut got, mut exact) = (0.0, 0.0);
                for a in &asked {
                    let own = a.met(&has);
                    let under = 0.7 * a.met(&head);
                    let title = if title.contains(&a.stem) { 0.8 } else { 0.0 };
                    got += a.weight * own.max(under).max(title);
                    exact += a.weight * own;
                }
                if exact <= 0.0 {
                    continue;
                }
                let fits = answers(want, s, &asked);
                // What is said first is said best, but a long article answers further on.
                let score = got / total.max(0.1) + own
                    - 0.01 * i.min(12) as f64
                    - if fits { 0.0 } else { 0.3 };
                if best.as_ref().is_none_or(|b| score > b.0) {
                    let more = list
                        .get(i + 1)
                        .filter(|_| s.chars().count() < 160)
                        .map(|m| m.1.clone());
                    // Word for word it is an answer only when it has all that was asked for.
                    let sure = if !fits || exact < 0.95 * total {
                        score.min(0.7)
                    } else if asked.len() > 1 {
                        score
                    } else {
                        score.min(0.76)
                    };
                    best = Some((
                        score,
                        id,
                        [s.clone()].into_iter().chain(more).collect(),
                        source.clone(),
                        sure,
                    ));
                }
            }
            Ok(())
        };
        if let Some(f) = main {
            try_one(f.id, 0.0)?;
        }
        // Everything else that is written of it.
        let quote = |w: &str| format!("\"{}\"", w.replace('"', ""));
        let mut all: Vec<String> = asked
            .iter()
            .filter(|a| !a.stem.is_empty())
            .flat_map(|a| {
                [quote(&a.stem)]
                    .into_iter()
                    .chain(a.like.iter().take(3).map(|l| format!("{}*", quote(l))))
            })
            .collect();
        if all.is_empty() {
            all.extend(name.iter().map(|w| quote(w)));
        }
        let any = all
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(" OR ");
        let must = name
            .iter()
            .map(|w| quote(w))
            .collect::<Vec<_>>()
            .join(" AND ");
        if all.is_empty() {
            return Ok(None);
        }
        let query = if must.is_empty() {
            any
        } else {
            format!("({must}) AND ({any})")
        };
        let mut ids: Vec<(i64, f64)> = self
            .db
            .prepare_cached("SELECT o.id, d.s, i.n FROM (SELECT rowid AS r, bm25(doc, 6.0, 1.0) AS s FROM doc WHERE doc MATCH ?1 ORDER BY s LIMIT 60) d JOIN of o ON o.row = d.r JOIN item i ON i.id = o.id WHERE o.lang = ?2")?
            .query_map(params![query, self.lang], |r| Ok((r.get(0)?, r.get::<_, f64>(1)? - 0.6 * r.get::<_, f64>(2)?.ln_1p())))?
            .collect::<Result<_, _>>()?;
        ids.sort_by(|a, b| a.1.total_cmp(&b.1));
        ids.truncate(14);
        // Without the name of the subject in the title it must say more.
        for &(id, _) in &ids {
            try_one(id, if main.is_some() { -0.12 } else { 0.0 })?;
        }
        let mut read: Vec<i64> = main.iter().map(|f| f.id).collect();
        read.extend(
            ids.iter()
                .map(|x| x.0)
                .filter(|id| main.is_none_or(|f| f.id != *id)),
        );
        read.truncate(9);
        if let Some((score, id, said, source, sure)) = best
            && score >= if main.is_some() { 0.5 } else { 0.72 }
        {
            let (near, close) = self.gather(&read, &asked, &name, want)?;
            // Dates and numbers are said word for word: retold they get mixed up.
            let exact = matches!(want, Want::When | Want::Many);
            let (said, source, sure) = match close {
                Some((said, source, true)) if sure < 0.95 => {
                    (said, source, if exact { 0.8 } else { sure })
                }
                _ => (said, source, sure),
            };
            return Ok(Some(Answer {
                is: "found".into(),
                subject: self.subject(id)?,
                by: None,
                values: vec![],
                said,
                source: Some(source),
                near,
                sure: sure.min(1.0),
            }));
        }
        let Some(f) = main else { return Ok(None) };
        let (near, close) = self.gather(&read, &asked, &name, want)?;
        let exact = matches!(want, Want::When | Want::Many) && close.as_ref().is_some_and(|c| c.2);
        let (said, source) = match close {
            Some((said, source, _)) => (said, Some(source)),
            None => self.first(f.id, 3)?,
        };
        if said.is_empty() {
            return Ok(None);
        }
        Ok(Some(Answer {
            is: if exact { "found" } else { "near" }.into(),
            subject: self.subject(f.id)?,
            by: None,
            values: vec![],
            said,
            source,
            near,
            sure: if exact {
                0.8
            } else if f.score > 5.0 {
                0.3
            } else {
                0.1
            },
        }))
    }

    /// Sentences of several articles that together answer best, each article under its title; and the nearest of one of them.
    #[allow(clippy::type_complexity)]
    fn gather(
        &self,
        ids: &[i64],
        asked: &[Term],
        name: &[&str],
        want: Want,
    ) -> Result<(Vec<String>, Option<(Vec<String>, Source, bool)>)> {
        let all: f64 = asked.iter().map(|a| a.weight).sum();
        let mut by: Vec<(f64, usize, usize, String)> = Vec::new();
        let mut sources: Vec<Option<Source>> = Vec::new();
        for (n, id) in ids.iter().enumerate() {
            let Some((body, source)) = self.article(*id)? else {
                sources.push(None);
                continue;
            };
            let title: HashSet<String> = words(&source.title).iter().map(|w| stem(w.1)).collect();
            let own = name.iter().all(|w| alike(&title, w) > 0.0);
            // Words of another language do not meet: its beginning is given to read.
            let other = n == 0 && source.lang != self.lang;
            for (i, (head, s)) in told(&body).into_iter().enumerate() {
                let has: HashSet<String> = words(&s).iter().map(|w| stem(w.1)).collect();
                let head: HashSet<String> = words(head).iter().map(|w| stem(w.1)).collect();
                let near = own || name.iter().all(|w| has.contains(*w));
                let (mut got, mut under) = (0.0, 0.0);
                for a in asked {
                    got += a.weight * a.met(&has);
                    under += a.weight
                        * a.met(&head)
                            .max(if a.met(&title) > 0.0 { 0.7 } else { 0.0 });
                }
                if s.contains("қараңыз") || s.starts_with("См. ") {
                    continue;
                }
                if got + 0.5 * under > 0.0 && (near || n == 0) || n == 0 && i == 0 || other && i < 9
                {
                    let fits = if want == Want::Any || got + under <= 0.0 {
                        0.0
                    } else if answers(want, &s, asked) {
                        2.0
                    } else {
                        -1.0
                    };
                    by.push((
                        got + 0.5 * under
 + fits
 // What is counted of it is counted in its own article: elsewhere it is a part.
 + if n == 0 && want == Want::Many && !name.is_empty() { 1.5 } else { 0.0 }
                            + if i == 0 && want == Want::Who {
                                2.0
                            } else {
                                0.0
                            }
                            - 0.002 * i.min(100) as f64
                            - 0.05 * n as f64,
                        n,
                        i,
                        s,
                    ));
                }
            }
            sources.push(Some(source));
        }
        by.sort_by(|a, b| b.0.total_cmp(&a.0));
        let close = by.first().filter(|b| b.0 > 0.5).and_then(|top| {
            let mut own: Vec<(usize, &String)> = by
                .iter()
                .take(12)
                .filter(|b| b.1 == top.1 && b.0 > 0.6 * top.0)
                .take(3)
                .map(|b| (b.2, &b.3))
                .collect();
            // The best goes first, what is beside it follows.
            own.sort_by_key(|x| (x.0 != top.2, x.0));
            let said = own.into_iter().map(|x| x.1.clone()).collect();
            Some((
                said,
                sources[top.1].clone()?,
                (want != Want::Many || top.1 == 0 || name.is_empty())
                    && answers(want, &top.3, asked)
                    && top.0 > 3.0 + 0.35 * all,
            ))
        });
        let mut room = 2400;
        let mut take: Vec<(usize, usize, String)> = Vec::new();
        for (_, n, i, s) in by {
            let long = s.chars().count();
            if long < room && take.len() < 12 {
                room -= long;
                take.push((n, i, s));
            }
        }
        take.sort();
        let mut said: Vec<String> = Vec::new();
        let mut last = usize::MAX;
        for (n, _, s) in take {
            match &sources[n] {
                Some(source) if n != last => said.push(format!("[{}] {s}", source.title)),
                _ => said.push(s),
            }
            last = n;
        }
        Ok((said, close))
    }

    /// "Which countries are in the ...".
    fn members(&self, folded: &[String], found: &[Found]) -> Result<Option<Answer>> {
        if !has(folded, MEMBERS) {
            return Ok(None);
        }
        for f in found.iter().take(3) {
            let ids: Vec<i64> = self
                .db
                .prepare_cached("SELECT f.id FROM fact f JOIN item i ON i.id = f.id WHERE f.p = 'P463' AND f.q = ?1 AND (' ' || i.kind || ' ') LIKE '% land %' ORDER BY i.n DESC LIMIT 200")?
                .query_map([f.id], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
            if ids.len() < 2 {
                continue;
            }
            let values = ids
                .iter()
                .map(|id| {
                    let s = self.subject(*id)?;
                    Ok(Value {
                        name: Some(s.name),
                        at: s.at,
                        value: None,
                    })
                })
                .collect::<Result<Vec<Value>>>()?;
            return Ok(Some(Answer {
                is: "members".into(),
                subject: self.subject(f.id)?,
                by: None,
                values,
                said: vec![],
                source: None,
                near: vec![],
                sure: 1.0,
            }));
        }
        Ok(None)
    }

    /// "How many cities of over a million are in ...", with their list.
    fn millions(&self, folded: &[String], found: &[Found]) -> Result<Option<Answer>> {
        if !folded
            .iter()
            .any(|w| w.starts_with("миллион") || w.starts_with("million"))
            || !folded.iter().any(|w| {
                is_kind(w) && rel::kind_of(w) == Some("town")
                    || w.starts_with("город")
                    || w.starts_with("қала")
                    || w.starts_with("cit")
            })
        {
            return Ok(None);
        }
        let Some(land) = found
            .iter()
            .filter(|f| f.kind.split(' ').any(|k| k == "land"))
            .max_by(|a, b| a.score.total_cmp(&b.score))
        else {
            return Ok(None);
        };
        let rows: Vec<(i64, f64)> = self
            .db
            .prepare_cached("SELECT f.id, f.v FROM fact f JOIN item i ON i.id = f.id WHERE f.p = 'P1082' AND (' ' || i.kind || ' ') LIKE '% town %' AND EXISTS(SELECT 1 FROM fact l WHERE l.id = f.id AND l.p = 'P17' AND l.q = ?1) AND f.v >= 1000000 ORDER BY f.v DESC LIMIT 200")?
            .query_map([land.id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        let values = rows
            .iter()
            .map(|(id, v)| {
                let s = self.subject(*id)?;
                Ok(Value {
                    name: Some(s.name),
                    at: s.at,
                    value: Some((*v).into()),
                })
            })
            .collect::<Result<Vec<Value>>>()?;
        let mut seen = HashSet::new();
        // A town and the district around it have one name.
        let values = values
            .into_iter()
            .filter(|v| seen.insert(v.name.clone()))
            .collect();
        Ok(Some(Answer {
            is: "million".into(),
            subject: self.subject(land.id)?,
            by: Some("P1082"),
            values,
            said: vec![],
            source: None,
            near: vec![],
            sure: 1.0,
        }))
    }

    /// What a place is known for: the more languages write of it, the better known it is.
    fn sights(&self, f: &Found) -> Result<Option<Answer>> {
        let subject = self.subject(f.id)?;
        let land = f.kind.split(' ').any(|k| k == "land");
        let Some([lon, lat]) = subject.at else {
            return Ok(None);
        };
        let mut best = Vec::new();
        // A small town has its lakes and mountains around.
        for r in [0.11, 0.3] {
            let wide = r / lat.to_radians().cos().max(0.1);
            let rows: Vec<(i64, String, Option<String>)> = self
                .db
                .prepare_cached(if land {
                    "SELECT i.id, i.kind, (SELECT group_concat(about, ' ') FROM word w WHERE w.id = i.id AND w.lang IN ('ru', 'en')) FROM fact f JOIN item i ON i.id = f.id WHERE f.p = 'P17' AND f.q = ?5 AND i.lon IS NOT NULL AND ?1 + ?2 + ?3 + ?4 IS NOT NULL ORDER BY i.n DESC LIMIT 400"
                } else {
                    "SELECT i.id, i.kind, (SELECT group_concat(about, ' ') FROM word w WHERE w.id = i.id AND w.lang IN ('ru', 'en')) FROM item i WHERE i.lon BETWEEN ?1 AND ?2 AND i.lat BETWEEN ?3 AND ?4 AND i.id <> ?5 ORDER BY i.n DESC LIMIT 400"
                })?
                .query_map(params![lon - wide, lon + wide, lat - r, lat + r, f.id], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))?
                .collect::<Result<_, _>>()?;
            best = rows
                .into_iter()
                .filter(|(_, kind, about)| is_sight(kind, about.as_deref().unwrap_or("")))
                .map(|x| x.0)
                .take(8)
                .collect();
            if best.len() >= 5 || land {
                break;
            }
        }
        if best.len() < 3 {
            return Ok(None);
        }
        let values = best
            .into_iter()
            .map(|id| {
                let s = self.subject(id)?;
                Ok(Value {
                    name: Some(s.name),
                    at: s.at,
                    value: s.about.map(Into::into),
                })
            })
            .collect::<Result<_>>()?;
        Ok(Some(Answer {
            is: "sights".into(),
            subject,
            by: None,
            values,
            said: vec![],
            source: None,
            near: vec![],
            sure: 1.0,
        }))
    }

    // ------------------------------------------------------------- greatest --
    /// "The deepest lake of Kazakhstan", "the highest mountain of Africa".
    fn greatest(&self, folded: &[String], found: &[Found]) -> Result<Option<Answer>> {
        if !has(folded, MOST) {
            return Ok(None);
        }
        let Some(class) = CLASSES.iter().find(|c| {
            folded.iter().any(|w| {
                c.words
                    .iter()
                    .any(|p| w == p || (p.chars().count() > 3 && w.starts_with(p)))
            })
        }) else {
            return Ok(None);
        };
        let Some((by, _)) = class.by.iter().find(|(_, words)| has(folded, words)) else {
            return Ok(None);
        };
        // The other words must be the name of a country or of a part of the world.
        let is_class = |w: &str| class.words.iter().any(|p| w.starts_with(p));
        let mut region = None;
        for f in found {
            if self.words[f.from..f.to].iter().any(|w| is_class(&w.folded)) {
                continue;
            }
            let part = CONTINENTS.contains(&f.id);
            if (part || f.kind.split(' ').any(|k| k == "land"))
                && region.is_none_or(|(_, _, s)| f.score > s)
            {
                region = Some((f, part, f.score));
            }
        }
        let known = |i: usize| region.is_some_and(|(f, ..)| (f.from..f.to).contains(&i));
        let strange = self.words.iter().enumerate().any(|(i, w)| {
            !known(i)
                && !is_empty(&w.folded)
                && !is_class(&w.folded)
                && !has(folded_one(&w.folded).as_slice(), MOST)
                && !class
                    .by
                    .iter()
                    .any(|(_, l)| has(folded_one(&w.folded).as_slice(), l))
                && !has(
                    folded_one(&w.folded).as_slice(),
                    &["высот", "глубин", "длин", "площад", "названи"],
                )
        });
        if strange {
            return Ok(None);
        }
        let least = has(folded, LEAST);
        let place = match region {
            // A river of Russia is on the side where it lies.
            Some((_, true, _)) => {
                "AND (EXISTS(SELECT 1 FROM fact c WHERE c.id = f.id AND c.p = 'P30' AND c.q = ?3) OR (NOT EXISTS(SELECT 1 FROM fact c WHERE c.id = f.id AND c.p = 'P30') AND EXISTS(SELECT 1 FROM fact l JOIN fact c ON c.id = l.q AND c.p = 'P30' WHERE l.id = f.id AND l.p = 'P17' AND c.q = ?3 AND ((SELECT count(*) FROM fact x WHERE x.id = l.q AND x.p = 'P30') = 1 OR ?3 = 46 AND i.lon < 58 AND i.lat > 36 AND (i.lat > 41.3 OR i.lon < 26.5) OR ?3 = 48 AND (i.lon >= 58 OR i.lat <= 41.3 AND i.lon >= 26.5)))))"
            }
            Some(_) => {
                "AND EXISTS(SELECT 1 FROM fact l WHERE l.id = f.id AND l.p = 'P17' AND l.q = ?3)"
            }
            // The highest mountain of all is on Mars.
            None => {
                "AND ?3 = 0 AND (?2 IN ('% land %', '% sea %') OR EXISTS(SELECT 1 FROM fact l WHERE l.id = f.id AND l.p IN ('P17', 'P30')))"
            }
        };
        let sql = format!(
            "SELECT f.id, f.v FROM fact f JOIN item i ON i.id = f.id WHERE f.p = ?1 AND (' ' || i.kind || ' ') LIKE ?2 AND i.n >= ?4 {place} AND f.v > 0 AND i.id <> 252 AND (?2 <> '% land %' OR i.id = 237 OR EXISTS(SELECT 1 FROM fact u WHERE u.id = i.id AND u.p = 'P463' AND u.q = 1065)) ORDER BY f.v {} LIMIT 5",
            if least { "ASC" } else { "DESC" }
        );
        let rows: Vec<(i64, f64)> = self
            .db
            .prepare_cached(&sql)?
            .query_map(
                params![
                    by,
                    format!("% {} %", class.kind),
                    region.map_or(0, |r| r.0.id),
                    if region.is_some() { 8 } else { 30 }
                ],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?
            .collect::<Result<_, _>>()?;
        let Some(&(first, _)) = rows.first() else {
            return Ok(None);
        };
        let values = rows
            .iter()
            .map(|(id, v)| {
                let s = self.subject(*id)?;
                Ok(Value {
                    name: Some(s.name),
                    at: s.at,
                    value: Some((*v).into()),
                })
            })
            .collect::<Result<_>>()?;
        let (said, source) = self.first(first, 2)?;
        Ok(Some(Answer {
            is: "greatest".into(),
            subject: self.subject(first)?,
            by: Some(by),
            values,
            said,
            source,
            near: vec![],
            sure: 1.0,
        }))
    }
}

const CONTINENTS: &[i64] = &[15, 46, 48, 49, 18, 51, 55643, 538, 3960];
const SIGHTS: &[&str] = &[
    "посмотреть",
    "достопримечательност",
    "посетить",
    "сходить",
    "интересн",
    "көру",
    "көрікті",
    "sights",
    "sightseeing",
    "visit",
    "attraction",
    "see",
];
/// Worth a visit, by its kind or by what is said of it in a few words.
fn is_sight(kind: &str, about: &str) -> bool {
    const NOT: &[&str] = &[
        "аэропорт",
        "вселенск",
        "автокефал",
        "council",
        "autocephal",
        "организаци",
        "organization",
        "airport",
        "стадион",
        "stadium",
        "станци",
        "station",
        "университет",
        "university",
        "школ",
        "больниц",
        "hospital",
        "телеканал",
        "авиа",
        "тюрьм",
        "prison",
        "теракт",
        "сражен",
        "battle",
        "компани",
        "company",
        "район",
        "district",
        "arena",
        "арен",
        "метро",
        "metro",
        "академи",
        "электростанц",
        "завод",
        "administrative",
        "commune",
    ];
    const GOOD: &[&str] = &[
        "музе",
        "museum",
        "парк",
        "park",
        "площад",
        "square",
        "мост",
        "bridge",
        "театр",
        "theat",
        "собор",
        "cathedral",
        "мечет",
        "mosque",
        "дворец",
        "palace",
        "башн",
        "tower",
        "рынок",
        "market",
        "bazaar",
        "храм",
        "temple",
        "церк",
        "church",
        "замок",
        "castle",
        "крепост",
        "fort",
        "памятник",
        "monument",
        "мавзоле",
        "mausoleum",
        "каток",
        "курорт",
        "resort",
        "водопад",
        "waterfall",
        "ущел",
        "каньон",
        "canyon",
        "арка",
        "arch",
        "сад",
        "garden",
        "проспект",
        "avenue",
        "городищ",
        "archaeological",
        "пирамид",
        "pyramid",
        "зоопарк",
        "zoo",
        "заповедник",
        "reserve",
        "пещер",
        "cave",
    ];
    let about = about.to_lowercase();
    let is = |k: &str| kind.split(' ').any(|x| x == k);
    let begins = |list: &[&str]| {
        about
            .split(|c: char| !c.is_alphanumeric())
            .any(|w| list.iter().any(|x| w.starts_with(x)))
    };
    if is("land") || is("person") || begins(NOT) {
        return false;
    }
    [
        "mountain",
        "lake",
        "waterfall",
        "canyon",
        "volcano",
        "glacier",
    ]
    .iter()
    .any(|k| is(k))
        || begins(GOOD) && !is("town")
}
const MEMBERS: &[&str] = &[
    "входят",
    "входит",
    "участник",
    "член",
    "состоит",
    "мүше",
    "member",
    "belong",
];
/// A word that was asked for.
struct Term {
    stem: String,
    /// Beginnings of words that are said in an answer to it.
    like: Vec<String>,
    weight: f64,
}
impl Term {
    /// From 0 to 1.
    fn met(&self, has: &HashSet<String>) -> f64 {
        let own = alike(has, &self.stem);
        // Those that come first in the list say it more exactly.
        let like = self
            .like
            .iter()
            .position(|l| has.iter().any(|w| w.starts_with(l.as_str())))
            .map_or(0.0, |i| if i == 0 { 0.9 } else { 0.75 });
        own.max(like)
    }
}
/// Whether a sentence looks like an answer; a number is one only beside what is counted.
fn answers(want: Want, s: &str, asked: &[Term]) -> bool {
    if want != Want::Many {
        return sense::fits(want, s);
    }
    let list = words(s);
    let Some(counted) = asked.first() else {
        return sense::fits(want, s);
    };
    list.iter().enumerate().any(|(i, w)| {
        w.1.starts_with(|c: char| c.is_ascii_digit())
            // "After 1945 the islands" counts no islands.
            && list.get(i + 1).is_none_or(|x| x.1 != "г" && !x.1.starts_with("год"))
            && list[i + 1..]
                .iter()
                .take(4)
                .any(|x| x.1.chars().count() > 3 && counted.met(&HashSet::from([stem(x.1)])) >= 0.6)
    })
}
/// 1: the word is there; less: only one of its family, "добывают" and "добыча".
fn alike(has: &HashSet<String>, stem: &str) -> f64 {
    if has.contains(stem) {
        return 1.0;
    }
    let long = stem.chars().count();
    let near = |w: &String| {
        let same = w
            .chars()
            .zip(stem.chars())
            .take_while(|(a, b)| a == b)
            .count();
        same >= 4 && long <= same + 2 && w.chars().count() <= same + 3
    };
    if long >= 4 && has.iter().any(near) {
        0.6
    } else {
        0.0
    }
}
fn folded_one(w: &str) -> [String; 1] {
    [w.to_owned()]
}
fn plain(v: rusqlite::types::Value) -> serde_json::Value {
    match v {
        rusqlite::types::Value::Real(x) => x.into(),
        rusqlite::types::Value::Integer(x) => x.into(),
        rusqlite::types::Value::Text(s) => s.into(),
        _ => serde_json::Value::Null,
    }
}
const _: () = assert!(!EMPTY.is_empty());
