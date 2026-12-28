//! Objects or tiles of one source by versions.

use super::{connect, lock, prepare};
use crate::definition::Names;
use crate::model::{Object, Sighting};
use crate::quality::{bounds, fold};
use crate::{Changes, Error, Place, Query, Result};
use anyhow::Context;
use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, Row, params, params_from_iter};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

const STEPS: &[&str] = &["
CREATE TABLE items (
    row INTEGER PRIMARY KEY,
    id TEXT NOT NULL,
    since INTEGER NOT NULL,
    till INTEGER NOT NULL,
    hash BLOB NOT NULL,
    category TEXT,
    until INTEGER,
    w REAL NOT NULL, s REAL NOT NULL, e REAL NOT NULL, n REAL NOT NULL,
    names TEXT NOT NULL, -- folded, a line each; the media type of a tile
    body BLOB NOT NULL) STRICT;
CREATE INDEX items_id ON items(id, till);
CREATE INDEX items_since ON items(since);
CREATE INDEX items_till ON items(till);
CREATE VIRTUAL TABLE boxes USING rtree(row, w, e, s, n);
"];

/// A file of a source, made if there is none.
pub fn file(path: &Path) -> anyhow::Result<Connection> {
    prepare(path, STEPS)
}

/// `till` of what is in the newest version.
const OPEN: i64 = i64::MAX;
const POOL: usize = 8;
/// Everything: instead of a box that is not given.
const WORLD: [f64; 4] = [-1e9, -1e9, 1e9, 1e9];

/// `?1` and `?2` are versions, `?3`–`?6` a box.
const IN_BOX: &str = "o.w <= ?5 AND o.e >= ?3 AND o.s <= ?6 AND o.n >= ?4";
const IN_BOX_P: &str = "p.w <= ?5 AND p.e >= ?3 AND p.s <= ?6 AND p.n >= ?4";

pub struct Item {
    pub id: String,
    pub category: Option<String>,
    pub until: Option<i64>,
    pub bounds: [f64; 4],
    /// Of a block of cells: how many there are.
    pub names: String,
    pub body: Vec<u8>,
}

impl Item {
    pub fn object(o: &Object) -> Self {
        let mut names: Vec<_> = o
            .names
            .values()
            .map(|n| fold(&n.replace('\n', " ")))
            .collect();
        names.sort();
        names.dedup();
        Self {
            id: o.id.clone(),
            category: o.category.clone(),
            until: o.until,
            bounds: bounds(&o.geometry),
            names: names.join("\n"),
            body: serde_json::to_vec(o).expect("an object is always JSON"),
        }
    }

    pub fn tile((z, x, y): (u8, u32, u32), media: &str, body: Vec<u8>) -> Option<Self> {
        let b = geocore::TileId::new(z, x, y)?.bbox();
        Some(Self {
            id: format!("{z}/{x}/{y}"),
            category: None,
            until: None,
            bounds: [
                b.min.lon_deg(),
                b.min.lat_deg(),
                b.max.lon_deg(),
                b.max.lat_deg(),
            ],
            names: media.into(),
            body,
        })
    }

    fn hash(&self) -> [u8; 32] {
        blake3::hash(&self.body).into()
    }
}

pub fn tile_id(id: &str) -> Option<(u8, u32, u32)> {
    let mut p = id.split('/');
    let t = (
        p.next()?.parse().ok()?,
        p.next()?.parse().ok()?,
        p.next()?.parse().ok()?,
    );
    (p.next().is_none() && format!("{}/{}/{}", t.0, t.1, t.2) == id).then_some(t)
}

/// The file of one source. Readers never wait for the writer (WAL).
pub struct Items {
    path: PathBuf,
    /// How many times the file was deleted, and connections to the present one.
    readers: Mutex<(u64, Vec<Connection>)>,
    writer: Mutex<()>,
}

impl Items {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            readers: Mutex::default(),
            writer: Mutex::default(),
        }
    }

    /// Held from the first written object until the pointer has moved.
    pub fn writing(&self) -> MutexGuard<'_, ()> {
        lock(&self.writer)
    }

    pub fn read<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let (age, c) = {
            let mut pool = lock(&self.readers);
            (pool.0, pool.1.pop())
        };
        let c = match c {
            Some(c) => c,
            None if !self.path.exists() => return Err(Error::NotFound),
            None => {
                let c = connect(&self.path)?;
                c.pragma_update(None, "query_only", true)?;
                c
            }
        };
        let out = f(&c);
        let mut pool = lock(&self.readers);
        if pool.0 == age && pool.1.len() < POOL {
            pool.1.push(c);
        }
        out
    }

    pub fn bytes(&self) -> u64 {
        ["", "-wal"]
            .iter()
            .filter_map(|s| std::fs::metadata(with_suffix(&self.path, s)).ok())
            .map(|m| m.len())
            .sum()
    }

    /// Call with [`Items::writing`] held.
    pub fn delete(&self) -> std::io::Result<()> {
        {
            let mut pool = lock(&self.readers);
            pool.0 += 1;
            pool.1.clear();
        }
        for s in ["", "-wal", "-shm"] {
            match std::fs::remove_file(with_suffix(&self.path, s)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
        Ok(())
    }

    /// Removes what is above `newest`, and tells the oldest version the file
    /// still has whole.
    pub fn recover(&self, newest: u64) -> Result<u64> {
        if !self.path.exists() {
            return Ok(0);
        }
        let c = prepare(&self.path, STEPS)?;
        clean(&c, newest as i64)?;
        Ok(floor(&c)?)
    }

    /// Starts version `n`: from nothing, or from the content of version `from`.
    /// `newest` is the last one written, `current` the installed one: they
    /// differ after a rollback, and `from` may be another one still.
    pub fn stage(
        &self,
        current: Option<u64>,
        newest: u64,
        n: u64,
        from: Option<u64>,
    ) -> Result<Stage> {
        let c = prepare(&self.path, STEPS)?;
        clean(&c, newest as i64)?;
        Stage::begin(c, current, newest, n, from)
    }

    /// The first version of a source without a file, only to look at it.
    pub fn stage_in_memory() -> Result<Stage> {
        let c = Connection::open_in_memory()?;
        for s in STEPS {
            c.execute_batch(s)?;
        }
        Stage::begin(c, None, 0, 1, None)
    }

    pub fn exists(&self) -> bool {
        self.path.exists()
    }

    /// Forgets the versions below `oldest`.
    pub fn prune(&self, oldest: u64) -> Result<()> {
        let mut c = connect(&self.path)?;
        let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute(
            "DELETE FROM boxes WHERE row IN (SELECT row FROM items WHERE till <= ?1)",
            [oldest as i64],
        )?;
        tx.execute("DELETE FROM items WHERE till <= ?1", [oldest as i64])?;
        tx.pragma_update(None, "user_version", oldest.min(i32::MAX as u64) as i64)?;
        tx.commit()?;
        Ok(())
    }
}

fn with_suffix(p: &Path, s: &str) -> PathBuf {
    let mut p = p.as_os_str().to_owned();
    p.push(s);
    p.into()
}

pub fn floor(c: &Connection) -> rusqlite::Result<u64> {
    c.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
        .map(|v| v.max(0) as u64)
}

fn clean(c: &Connection, newest: i64) -> rusqlite::Result<()> {
    let dirty: bool = c.query_row(
        "SELECT EXISTS (SELECT 1 FROM items WHERE since > ?1)
             OR EXISTS (SELECT 1 FROM items WHERE till > ?1 AND till < ?2)",
        [newest, OPEN],
        |r| r.get(0),
    )?;
    if !dirty {
        return Ok(());
    }
    let tx = c.unchecked_transaction()?;
    tx.execute(
        "DELETE FROM boxes WHERE row IN (SELECT row FROM items WHERE since > ?1)",
        [newest],
    )?;
    tx.execute("DELETE FROM items WHERE since > ?1", [newest])?;
    tx.execute(
        "UPDATE items SET till = ?2 WHERE till > ?1 AND till < ?2",
        [newest, OPEN],
    )?;
    tx.commit()
}

/// A version being written: one open transaction, gone with the connection
/// if nobody commits it.
pub struct Stage {
    c: Connection,
    current: Option<u64>,
    n: i64,
    /// Rows of a whole set that came again; `None` for differences.
    seen: Option<HashSet<i64>>,
}

impl Stage {
    fn begin(
        c: Connection,
        current: Option<u64>,
        newest: u64,
        n: u64,
        from: Option<u64>,
    ) -> Result<Self> {
        c.execute_batch("BEGIN IMMEDIATE")?;
        let n = i64::try_from(n).map_err(|_| Error::Invalid("version".into()))?;
        // The file continues the newest version, the differences may be from
        // another one: bring its state back first.
        if let Some(from) = from.filter(|f| *f != newest) {
            let from = from as i64;
            c.execute(
                "UPDATE items SET till = ?2 WHERE till = ?3 AND since > ?1",
                [from, n, OPEN],
            )?;
            let top: i64 =
                c.query_row("SELECT coalesce(max(row), 0) FROM items", [], |r| r.get(0))?;
            c.execute(
                "INSERT INTO items (id, since, till, hash, category, until, w, s, e, n, names, body)
                 SELECT id, ?2, ?3, hash, category, until, w, s, e, n, names, body FROM items
                 WHERE since <= ?1 AND till > ?1 AND till < ?3",
                [from, n, OPEN],
            )?;
            c.execute(
                "INSERT INTO boxes SELECT row, w, e, s, n FROM items WHERE row > ?1",
                [top],
            )?;
        }
        Ok(Self {
            c,
            current,
            n,
            seen: from.is_none().then(HashSet::new),
        })
    }

    pub fn put(&mut self, i: &Item) -> Result<()> {
        let hash = i.hash();
        let old: Option<(i64, i64, bool)> = self
            .c
            .prepare_cached("SELECT row, since, hash = ?3 FROM items WHERE id = ?1 AND till = ?2")?
            .query_row(params![i.id, OPEN, hash], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .optional()?;
        if let Some((row, since, same)) = old {
            if same {
                if let Some(s) = &mut self.seen {
                    s.insert(row);
                }
                return Ok(());
            }
            self.close(row, since)?;
        }
        let [w, s, e, n] = i.bounds;
        self.c
            .prepare_cached(
                "INSERT INTO items (id, since, till, hash, category, until, w, s, e, n, names, body)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            )?
            .execute(params![
                i.id, self.n, OPEN, hash, i.category, i.until, w, s, e, n, i.names, i.body
            ])?;
        let row = self.c.last_insert_rowid();
        self.c
            .prepare_cached("INSERT INTO boxes VALUES (?1, ?2, ?3, ?4, ?5)")?
            .execute(params![row, w, e, s, n])?;
        if let Some(s) = &mut self.seen {
            s.insert(row);
        }
        Ok(())
    }

    /// Whether there is an object with this id.
    pub fn has(&self, id: &str) -> Result<bool> {
        Ok(self.hash(id)?.is_some())
    }

    /// Whether this very object is there.
    pub fn holds(&self, i: &Item) -> Result<bool> {
        Ok(self.hash(&i.id)? == Some(i.hash()))
    }

    fn hash(&self, id: &str) -> Result<Option<[u8; 32]>> {
        Ok(self
            .c
            .prepare_cached("SELECT hash FROM items WHERE id = ?1 AND till = ?2")?
            .query_row(params![id, OPEN], |r| r.get(0))
            .optional()?)
    }

    /// `false`: there is no such object.
    pub fn delete(&mut self, id: &str) -> Result<bool> {
        let old: Option<(i64, i64)> = self
            .c
            .prepare_cached("SELECT row, since FROM items WHERE id = ?1 AND till = ?2")?
            .query_row(params![id, OPEN], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        if let Some((row, since)) = old {
            self.close(row, since)?;
        }
        Ok(old.is_some())
    }

    fn close(&self, row: i64, since: i64) -> Result<()> {
        if since == self.n {
            for sql in [
                "DELETE FROM items WHERE row = ?1",
                "DELETE FROM boxes WHERE row = ?1",
            ] {
                self.c.prepare_cached(sql)?.execute([row])?;
            }
        } else {
            self.c
                .prepare_cached("UPDATE items SET till = ?2 WHERE row = ?1")?
                .execute([row, self.n])?;
        }
        Ok(())
    }

    /// What is new against the installed version, how much there is, and the
    /// digest of it.
    pub fn finish(&mut self) -> Result<(Changes, u64, String)> {
        if let Some(seen) = self.seen.take() {
            let gone: Vec<i64> = {
                let mut q = self.c.prepare("SELECT row FROM items WHERE till = ?1")?;
                let rows = q.query_map([OPEN], |r| r.get(0))?;
                rows.filter(|r| r.as_ref().map_or(true, |r| !seen.contains(r)))
                    .collect::<rusqlite::Result<_>>()?
            };
            for row in gone {
                self.close(row, 0)?;
            }
        }
        let n = self.n as u64;
        let changes = changes(&self.c, self.current, n, None)?;
        let (count, digest) = digest(&self.c, n, None)?;
        Ok((changes, count, digest))
    }

    /// Of blocks: how many cells all of them have.
    pub fn cells(&self) -> Result<u64> {
        let sql = "SELECT coalesce(sum(CAST(names AS INTEGER)), 0) FROM items WHERE till = ?1";
        let n: i64 = self.c.query_row(sql, [OPEN], |r| r.get(0))?;
        Ok(n.max(0) as u64)
    }

    pub fn commit(self) -> Result<()> {
        Ok(self.c.execute_batch("COMMIT")?)
    }
}

/// Version 0 has nothing: it stands for "no version".
fn versions(a: Option<u64>, b: u64, bbox: Option<[f64; 4]>) -> [Value; 6] {
    let [w, s, e, n] = bbox.unwrap_or(WORLD).map(Value::Real);
    [
        Value::Integer(a.unwrap_or(0) as i64),
        Value::Integer(b as i64),
        w,
        s,
        e,
        n,
    ]
}

pub fn changes(c: &Connection, a: Option<u64>, b: u64, bbox: Option<[f64; 4]>) -> Result<Changes> {
    let args = versions(a, b, bbox);
    let (added, changed) = c.query_row(
        &format!(
            "SELECT count(*) FILTER (WHERE old IS NULL), count(*) FILTER (WHERE old <> hash) FROM (
                 SELECT o.hash, (SELECT p.hash FROM items p WHERE p.id = o.id
                     AND p.since <= ?1 AND p.till > ?1 AND {IN_BOX_P}) AS old
                 FROM items o WHERE o.since <= ?2 AND o.till > ?2 AND {IN_BOX}
                     AND NOT (o.since <= ?1 AND o.till > ?1))"
        ),
        params_from_iter(&args),
        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
    )?;
    let removed: i64 = c.query_row(
        &format!("SELECT count(*) FROM ({})", gone()),
        params_from_iter(&args),
        |r| r.get(0),
    )?;
    Ok(Changes {
        added: added as u64,
        changed: changed as u64,
        removed: removed as u64,
    })
}

fn gone() -> String {
    format!(
        "SELECT o.id FROM items o WHERE o.since <= ?1 AND o.till > ?1 AND {IN_BOX}
             AND NOT (o.since <= ?2 AND o.till > ?2)
             AND NOT EXISTS (SELECT 1 FROM items p WHERE p.id = o.id
                 AND p.since <= ?2 AND p.till > ?2 AND {IN_BOX_P})
         ORDER BY o.id"
    )
}

/// Ids that are in `a` and not in `b`.
pub fn each_gone(
    c: &Connection,
    a: u64,
    b: u64,
    bbox: Option<[f64; 4]>,
    f: &mut dyn FnMut(&str) -> Result<()>,
) -> Result<()> {
    let mut q = c.prepare(&gone())?;
    let mut rows = q.query(params_from_iter(versions(Some(a), b, bbox)))?;
    while let Some(r) = rows.next()? {
        f(r.get_ref(0)?.as_str().map_err(rusqlite::Error::from)?)?;
    }
    Ok(())
}

type Each<'a> = dyn FnMut(&str, &[u8]) -> Result<()> + 'a;

/// Id and body of what is in `b` and not the same in `a`.
pub fn each_new(
    c: &Connection,
    a: Option<u64>,
    b: u64,
    bbox: Option<[f64; 4]>,
    f: &mut Each,
) -> Result<()> {
    let mut q = c.prepare(&format!(
        "SELECT o.id, o.body FROM items o
         WHERE o.since <= ?2 AND o.till > ?2 AND {IN_BOX}
             AND NOT (o.since <= ?1 AND o.till > ?1)
             AND NOT EXISTS (SELECT 1 FROM items p WHERE p.id = o.id AND p.hash = o.hash
                 AND p.since <= ?1 AND p.till > ?1 AND {IN_BOX_P})
         ORDER BY o.id"
    ))?;
    let mut rows = q.query(params_from_iter(versions(a, b, bbox)))?;
    while let Some(r) = rows.next()? {
        f(
            r.get_ref(0)?.as_str().map_err(rusqlite::Error::from)?,
            r.get_ref(1)?.as_blob().map_err(rusqlite::Error::from)?,
        )?;
    }
    Ok(())
}

/// Number and digest of what is in a version: the same content has the same
/// digest on every installation.
pub fn digest(c: &Connection, v: u64, bbox: Option<[f64; 4]>) -> Result<(u64, String)> {
    let mut q = c.prepare(&format!(
        "SELECT o.id, o.hash FROM items o
         WHERE o.since <= ?2 AND o.till > ?2 AND {IN_BOX} ORDER BY o.id"
    ))?;
    let mut rows = q.query(params_from_iter(versions(None, v, bbox)))?;
    let (mut count, mut h) = (0, blake3::Hasher::new());
    while let Some(r) = rows.next()? {
        let id = r.get_ref(0)?.as_bytes().map_err(rusqlite::Error::from)?;
        h.update(&(id.len() as u64).to_le_bytes()).update(id);
        h.update(r.get_ref(1)?.as_blob().map_err(rusqlite::Error::from)?);
        count += 1;
    }
    Ok((count, h.finalize().to_hex().to_string()))
}

/// How many objects there are now by category, and when the next one is over.
pub fn count(c: &Connection, v: u64, now: i64) -> Result<(BTreeMap<String, u64>, u64, i64)> {
    let mut q = c.prepare(
        "SELECT category, count(*), min(until) FROM items
         WHERE since <= ?1 AND till > ?1 AND (until IS NULL OR until > ?2) GROUP BY category",
    )?;
    let mut rows = q.query([v as i64, now])?;
    let (mut by, mut all, mut next) = (BTreeMap::new(), 0, i64::MAX);
    while let Some(r) = rows.next()? {
        let n = r.get::<_, i64>(1)? as u64;
        all += n;
        if let Some(c) = r.get::<_, Option<String>>(0)? {
            by.insert(c, n);
        }
        next = next.min(r.get::<_, Option<i64>>(2)?.unwrap_or(i64::MAX));
    }
    Ok((by, all, next))
}

fn parse(r: &Row, column: usize) -> Result<Object> {
    let raw = r
        .get_ref(column)?
        .as_blob()
        .map_err(rusqlite::Error::from)?;
    Ok(serde_json::from_slice(raw).context("a damaged object")?)
}

/// `FROM …` with everything a query asks for but the text; its arguments.
fn asked(v: u64, q: &Query, now: i64) -> Result<(String, Vec<Value>)> {
    let mut args = vec![Value::Integer(v as i64), Value::Integer(now)];
    let visible = "o.since <= ?1 AND o.till > ?1 AND (o.until IS NULL OR o.until > ?2)";
    let mut sql = if let Some(b) = q.bbox {
        if !b.iter().all(|v| v.is_finite()) {
            return Err(Error::Invalid("bbox".into()));
        }
        args.extend(b.map(Value::Real));
        // The tree keeps rounded numbers: it finds, the columns decide. For
        // a large part of the world reading in order is faster than finding.
        if b[2] - b[0] > 120.0 {
            format!("FROM items o WHERE {IN_BOX} AND {visible}")
        } else {
            format!(
                "FROM boxes b CROSS JOIN items o ON o.row = b.row
                 WHERE b.w <= ?5 AND b.e >= ?3 AND b.s <= ?6 AND b.n >= ?4 AND {IN_BOX} AND {visible}"
            )
        }
    } else {
        format!("FROM items o WHERE {visible}")
    };
    if !q.categories.is_empty() {
        let marks: Vec<_> = q
            .categories
            .iter()
            .take(500)
            .map(|c| {
                args.push(Value::Text(c.clone()));
                format!("?{}", args.len())
            })
            .collect();
        sql += &format!(" AND o.category IN ({})", marks.join(","));
    }
    Ok((sql, args))
}

/// Words of a search in folded names.
struct Words(Vec<String>);

impl Words {
    fn of(q: &Query) -> Self {
        let text = fold(q.text.as_deref().unwrap_or(""));
        let words = text.split_whitespace().take(16);
        Self(words.map(Into::into).collect())
    }

    fn fit(&self, r: &Row, column: usize) -> rusqlite::Result<bool> {
        if self.0.is_empty() {
            return Ok(true);
        }
        let names = r.get_ref(column)?.as_str()?;
        Ok(names
            .lines()
            .any(|n| self.0.iter().all(|w| n.contains(w.as_str()))))
    }
}

pub fn query(c: &Connection, v: u64, q: &Query, now: i64) -> Result<(Vec<Object>, u64)> {
    let (from, args) = asked(v, q, now)?;
    let words = Words::of(q);
    let (mut out, mut total) = (Vec::new(), 0);
    if words.0.is_empty() && q.limit == 0 {
        let sql = format!("SELECT count(*) {from}");
        let n: i64 = c.query_row(&sql, params_from_iter(args), |r| r.get(0))?;
        return Ok((out, n as u64));
    }
    let mut stmt = c.prepare(&format!("SELECT o.names, o.body {from}"))?;
    let mut rows = stmt.query(params_from_iter(args))?;
    while let Some(r) = rows.next()? {
        if !words.fit(r, 0)? {
            continue;
        }
        total += 1;
        if out.len() < q.limit {
            out.push(parse(r, 1)?);
        }
    }
    Ok((out, total))
}

/// [`query`] one by one and only with the numbers of `props`: whoever looks at
/// all fires of the world must not hold every word about them.
pub fn sightings(
    c: &Connection,
    v: u64,
    q: &Query,
    props: &[&str],
    now: i64,
    f: &mut dyn FnMut(Sighting),
) -> Result<()> {
    #[derive(serde::Deserialize)]
    struct Slim<'a> {
        id: String,
        geometry: crate::Shape,
        #[serde(default)]
        names: Names,
        #[serde(default)]
        category: Option<String>,
        #[serde(default)]
        observed: Option<i64>,
        #[serde(default)]
        until: Option<i64>,
        #[serde(default, borrow)]
        props: Option<&'a serde_json::value::RawValue>,
    }
    let (from, args) = asked(v, q, now)?;
    let words = Words::of(q);
    let mut stmt = c.prepare(&format!("SELECT o.names, o.body {from}"))?;
    let mut rows = stmt.query(params_from_iter(args))?;
    while let Some(r) = rows.next()? {
        if !words.fit(r, 0)? {
            continue;
        }
        let raw = r.get_ref(1)?.as_blob().map_err(rusqlite::Error::from)?;
        let o: Slim = serde_json::from_slice(raw).context("a damaged object")?;
        let numbers = match o.props {
            Some(raw) if !props.is_empty() => {
                let mut de = serde_json::Deserializer::from_str(raw.get());
                serde::de::DeserializeSeed::deserialize(Numbers(props), &mut de)
                    .context("a damaged object")?
            }
            _ => vec![None; props.len()],
        };
        f(Sighting {
            id: o.id,
            geometry: o.geometry,
            names: o.names,
            category: o.category,
            observed: o.observed,
            until: o.until,
            numbers,
        });
    }
    Ok(())
}

/// Reads some numbers out of the properties and steps over the others.
struct Numbers<'a>(&'a [&'a str]);

impl<'de> serde::de::DeserializeSeed<'de> for Numbers<'_> {
    type Value = Vec<Option<f64>>;

    fn deserialize<D: serde::Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de> serde::de::Visitor<'de> for Numbers<'_> {
    type Value = Vec<Option<f64>>;

    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("properties")
    }

    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut m: A) -> Result<Self::Value, A::Error> {
        let mut out = vec![None; self.0.len()];
        while let Some(k) = m.next_key::<std::borrow::Cow<str>>()? {
            if !self.0.contains(&&*k) {
                m.next_value::<serde::de::IgnoredAny>()?;
                continue;
            }
            let v: serde_json::Value = m.next_value()?;
            let v = v.as_f64().or_else(|| v.as_str()?.trim().parse().ok());
            for (p, out) in self.0.iter().zip(&mut out) {
                if *p == k {
                    *out = v;
                }
            }
        }
        Ok(out)
    }
}

/// Where the objects are, without reading them: a map of the whole world has
/// hundreds of thousands and shows some hundreds of marks. `limit` is not for
/// this.
pub fn places(c: &Connection, v: u64, q: &Query, now: i64) -> Result<Vec<Place>> {
    let (from, args) = asked(v, q, now)?;
    let words = Words::of(q);
    let names = if words.0.is_empty() { "''" } else { "o.names" };
    let sql = format!("SELECT {names}, o.row, o.id, o.w, o.s, o.e, o.n, o.category {from}");
    let mut stmt = c.prepare(&sql)?;
    let mut rows = stmt.query(params_from_iter(args))?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        if words.fit(r, 0)? {
            out.push(Place {
                row: r.get(1)?,
                id: r.get::<_, String>(2)?.into(),
                bounds: [r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?],
                category: r.get::<_, Option<String>>(7)?.map(Into::into),
            });
        }
    }
    Ok(out)
}

/// Objects of [`places`]; one that was forgotten meanwhile is `None`.
pub fn at(c: &Connection, rows: &[i64]) -> Result<Vec<Option<Object>>> {
    let mut q = c.prepare_cached("SELECT body FROM items WHERE row = ?1")?;
    let one = |row: &i64| {
        let mut rows = q.query([row])?;
        rows.next()?.map(|r| parse(r, 0)).transpose()
    };
    rows.iter().map(one).collect()
}

pub fn object(c: &Connection, v: u64, id: &str, now: i64) -> Result<Object> {
    let mut q = c.prepare_cached(
        "SELECT body FROM items WHERE id = ?1 AND since <= ?2 AND till > ?2
             AND (until IS NULL OR until > ?3)",
    )?;
    let mut rows = q.query(params![id, v as i64, now])?;
    parse(rows.next()?.ok_or(Error::NotFound)?, 0)
}

/// From the first row to the one behind the last, of all versions.
pub fn rows(c: &Connection) -> Result<std::ops::Range<i64>> {
    let sql = "SELECT coalesce(min(row), 0), coalesce(max(row), 0) + 1 FROM items";
    Ok(c.query_row(sql, [], |r| Ok(r.get(0)?..r.get(1)?))?)
}

/// Id and body of what a version has in these rows, in no order.
pub fn each(
    c: &Connection,
    v: u64,
    rows: std::ops::Range<i64>,
    f: &mut dyn FnMut(&str, &[u8]) -> Result<()>,
) -> Result<()> {
    let mut q = c.prepare(
        "SELECT id, body FROM items WHERE row >= ?2 AND row < ?3 AND since <= ?1 AND till > ?1",
    )?;
    let mut rows = q.query([v as i64, rows.start, rows.end])?;
    while let Some(r) = rows.next()? {
        f(
            r.get_ref(0)?.as_str().map_err(rusqlite::Error::from)?,
            r.get_ref(1)?.as_blob().map_err(rusqlite::Error::from)?,
        )?;
    }
    Ok(())
}

pub fn body(c: &Connection, v: u64, id: &str) -> Result<Option<Vec<u8>>> {
    Ok(
        c.prepare_cached("SELECT body FROM items WHERE id = ?1 AND since <= ?2 AND till > ?2")?
            .query_row(params![id, v as i64], |r| r.get(0))
            .optional()?,
    )
}

/// Ids of what is in a version, for sources with few items.
pub fn ids(c: &Connection, v: u64) -> Result<Vec<String>> {
    let mut q =
        c.prepare_cached("SELECT id FROM items WHERE since <= ?1 AND till > ?1 ORDER BY id")?;
    let rows = q.query_map([v as i64], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The last zoom of the tiles of a version.
pub fn deepest(c: &Connection, v: u64, most: u8) -> Result<Option<u8>> {
    let mut q = c.prepare_cached(
        "SELECT 1 FROM items WHERE id > ?1 || '/' AND id < ?1 || '0'
             AND since <= ?2 AND till > ?2 LIMIT 1",
    )?;
    for z in (0..=most).rev() {
        if q.exists(params![z.to_string(), v as i64])? {
            return Ok(Some(z));
        }
    }
    Ok(None)
}

/// The versions that have an item with this id.
pub fn spans(c: &Connection, id: &str) -> Result<Vec<std::ops::Range<u64>>> {
    let mut q = c.prepare_cached("SELECT since, till FROM items WHERE id = ?1")?;
    let rows = q.query_map([id], |r| {
        Ok(r.get::<_, i64>(0)? as u64..r.get::<_, i64>(1)? as u64)
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The first `n` bytes of an item.
pub fn start(c: &Connection, v: u64, id: &str, n: usize) -> Result<Option<Vec<u8>>> {
    Ok(c.prepare_cached(
        "SELECT substr(body, 1, ?3) FROM items WHERE id = ?1 AND since <= ?2 AND till > ?2",
    )?
    .query_row(params![id, v as i64, n as i64], |r| r.get(0))
    .optional()?)
}

pub fn tile(c: &Connection, v: u64, id: &str) -> Result<Option<(Vec<u8>, &'static str)>> {
    let found = c
        .prepare_cached(
            "SELECT body, names FROM items WHERE id = ?1 AND since <= ?2 AND till > ?2",
        )?
        .query_row(params![id, v as i64], |r| {
            Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, String>(1)?))
        })
        .optional()?;
    Ok(found.map(|(b, m)| {
        let media = match m.as_str() {
            "image/jpeg" => "image/jpeg",
            "image/webp" => "image/webp",
            _ => "image/png",
        };
        (b, media)
    }))
}
