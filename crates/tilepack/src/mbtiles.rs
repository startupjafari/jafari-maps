//! MBTiles 1.3: tiles in a file of SQLite.
//!
//! The file is a stranger's, and its schema is a program. The format allows
//! `tiles` to be a view, so views are read, but SQLite refuses functions,
//! recursion and everything that is not reading, looks at the clock, and gives
//! no value larger than a tile.

use crate::pmtiles;
use crate::{Compression, Error, MAX_TILE, Result, TileType, beside, publish};
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use rusqlite::limits::Limit;
use rusqlite::{Connection, ErrorCode, OpenFlags, OptionalExtension, params};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

const MAGIC: &[u8] = b"SQLite format 3\0";
/// Seconds that one row may take.
const PATIENCE: u64 = 20;
/// Steps of SQLite between two looks at the clock.
const STEPS: i32 = 10_000;
const MAX_METADATA: usize = 1000;
const MAX_ZOOM: u8 = 31;

fn failed(e: rusqlite::Error) -> Error {
    match e.sqlite_error_code() {
        Some(ErrorCode::OperationInterrupted) => Error::Damaged("tiles that take too long"),
        Some(ErrorCode::TooBig) => Error::Damaged("a tile that is too large"),
        _ => Error::Damaged("MBTiles"),
    }
}

pub struct Reader {
    c: Connection,
    bytes: u64,
    started: Instant,
    /// Seconds after `started` when the reading ends.
    until: Arc<AtomicU64>,
    metadata: BTreeMap<String, String>,
}

/// Rows of the tiles are numbered from the south.
fn flip(z: u8, y: u32) -> u32 {
    ((1u64 << z) - 1 - u64::from(y)) as u32
}

fn inside(z: u8, x: u32, y: u32) -> bool {
    z <= MAX_ZOOM && u64::from(x.max(y)) < 1 << z
}

/// `%` and `?` mean something in an address.
fn address(path: &Path) -> Result<String> {
    let path = std::path::absolute(path)?;
    let path = path
        .to_str()
        .ok_or(Error::Wrong("the path is not in UTF-8"))?;
    let mut out = String::from("file:");
    for c in path.replace('\\', "/").chars() {
        match c {
            '%' => out.push_str("%25"),
            '?' => out.push_str("%3f"),
            '#' => out.push_str("%23"),
            c => out.push(c),
        }
    }
    // Without a journal nobody can lead us to another file.
    Ok(out + "?mode=ro&immutable=1")
}

impl Reader {
    pub fn open(path: &Path) -> Result<Self> {
        let mut head = [0; 100];
        let mut f = std::fs::File::open(path)?;
        let bytes = f.metadata()?.len();
        f.read_exact(&mut head)
            .map_err(|_| Error::Damaged("MBTiles"))?;
        let page = match u16::from_be_bytes([head[16], head[17]]) {
            1 => 65_536,
            n => u64::from(n),
        };
        let pages = u32::from_be_bytes([head[28], head[29], head[30], head[31]]);
        // SQLite takes a file that was cut as long as it does not need the rest.
        if !head.starts_with(MAGIC) || bytes < u64::from(pages) * page {
            return Err(Error::Damaged("MBTiles"));
        }
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_URI;
        let mut c = Connection::open_with_flags(address(path)?, flags).map_err(failed)?;
        let (started, until) = (Instant::now(), Arc::new(AtomicU64::new(PATIENCE)));
        let end = until.clone();
        c.progress_handler(
            STEPS,
            Some(move || started.elapsed().as_secs() > end.load(Relaxed)),
        )
        .map_err(failed)?;
        for (what, most) in [
            (Limit::SQLITE_LIMIT_LENGTH, MAX_TILE as i32 + 10_000),
            (Limit::SQLITE_LIMIT_COLUMN, 100),
            (Limit::SQLITE_LIMIT_ATTACHED, 0),
            (Limit::SQLITE_LIMIT_COMPOUND_SELECT, 10),
            (Limit::SQLITE_LIMIT_EXPR_DEPTH, 100),
        ] {
            c.set_limit(what, most).map_err(failed)?;
        }
        c.pragma_update(None, "trusted_schema", false)
            .map_err(failed)?;
        c.pragma_update(None, "cell_size_check", true)
            .map_err(failed)?;
        let may = |x: AuthContext<'_>| match x.action {
            AuthAction::Select | AuthAction::Read { .. } => Authorization::Allow,
            _ => Authorization::Deny,
        };
        c.authorizer(Some(may)).map_err(failed)?;
        let mut me = Self {
            c,
            bytes,
            started,
            until,
            metadata: BTreeMap::new(),
        };
        me.metadata = me.read_metadata()?;
        // Also whether there are tiles at all.
        me.c.prepare("SELECT zoom_level, tile_column, tile_row, tile_data FROM tiles")
            .map_err(failed)?;
        Ok(me)
    }

    fn again(&self) {
        let now = self.started.elapsed().as_secs();
        self.until.store(now + PATIENCE, Relaxed);
    }

    fn read_metadata(&self) -> Result<BTreeMap<String, String>> {
        let mut q = self
            .c
            .prepare("SELECT name, value FROM metadata")
            .map_err(failed)?;
        let mut rows = q.query([]).map_err(failed)?;
        let mut all = BTreeMap::new();
        while let Some(r) = rows.next().map_err(failed)? {
            let text = |i| match r.get_ref(i).map_err(failed)? {
                rusqlite::types::ValueRef::Text(t) => {
                    let t = std::str::from_utf8(t);
                    Ok(t.map_err(|_| Error::Damaged("metadata"))?.to_owned())
                }
                rusqlite::types::ValueRef::Integer(n) => Ok(n.to_string()),
                rusqlite::types::ValueRef::Real(n) => Ok(n.to_string()),
                _ => Err(Error::Damaged("metadata")),
            };
            all.insert(text(0)?, text(1)?);
            if all.len() > MAX_METADATA {
                return Err(Error::Damaged("metadata"));
            }
        }
        Ok(all)
    }

    pub fn metadata(&self) -> &BTreeMap<String, String> {
        &self.metadata
    }

    /// From the south to the north, as anywhere else but in the file.
    pub fn get(&self, z: u8, x: u32, y: u32) -> Result<Option<Vec<u8>>> {
        if !inside(z, x, y) {
            return Ok(None);
        }
        self.again();
        self.c
            .query_row(
                "SELECT tile_data FROM tiles
                 WHERE zoom_level = ?1 AND tile_column = ?2 AND tile_row = ?3",
                params![z, x, flip(z, y)],
                |r| r.get(0),
            )
            .optional()
            .map_err(failed)
    }

    /// In the order of the file.
    pub fn for_each(&self, mut f: impl FnMut((u8, u32, u32), &[u8]) -> Result<()>) -> Result<()> {
        self.again();
        let mut q = self
            .c
            .prepare("SELECT zoom_level, tile_column, tile_row, tile_data FROM tiles")
            .map_err(failed)?;
        let mut rows = q.query([]).map_err(failed)?;
        let mut count = 0;
        while let Some(r) = rows.next().map_err(failed)? {
            // A row of a real table takes several bytes; a view of a view of
            // rows makes tiles out of nothing.
            count += 1;
            if count > self.bytes {
                return Err(Error::Damaged("more tiles than the file can hold"));
            }
            let z: u8 = r.get(0).map_err(failed)?;
            let (x, y): (u32, u32) = (r.get(1).map_err(failed)?, r.get(2).map_err(failed)?);
            if !inside(z, x, y) {
                return Err(Error::Damaged("a tile outside of the grid"));
            }
            let data = r.get_ref(3).map_err(failed)?;
            let data = data.as_blob().map_err(|_| Error::Damaged("a tile"))?;
            f((z, x, flip(z, y)), data)?;
            self.again();
        }
        Ok(())
    }
}

pub struct Writer {
    c: Connection,
    file: tempfile::NamedTempFile,
    target: std::path::PathBuf,
}

impl Writer {
    /// `metadata` of the format: `name` and `format` are required.
    pub fn create(target: &Path, metadata: &BTreeMap<String, String>) -> Result<Self> {
        if !["name", "format"].iter().all(|k| metadata.contains_key(*k)) {
            return Err(Error::Wrong("MBTiles need a name and a format"));
        }
        let file = beside(target)?;
        let ours = |e: rusqlite::Error| Error::Io(std::io::Error::other(e));
        let c = Connection::open(file.path()).map_err(ours)?;
        // The file is not seen before it is whole, so nothing has to survive.
        c.execute_batch(
            "PRAGMA journal_mode = OFF; PRAGMA synchronous = OFF;
             PRAGMA application_id = 0x4d504258;
             CREATE TABLE metadata (name TEXT, value TEXT);
             CREATE TABLE tiles (zoom_level INTEGER, tile_column INTEGER,
                                 tile_row INTEGER, tile_data BLOB);
             CREATE UNIQUE INDEX tile_index ON tiles (zoom_level, tile_column, tile_row);
             BEGIN;",
        )
        .map_err(ours)?;
        for (k, v) in metadata {
            c.execute("INSERT INTO metadata VALUES (?1, ?2)", [k, v])
                .map_err(ours)?;
        }
        Ok(Self {
            c,
            file,
            target: target.to_owned(),
        })
    }

    pub fn add(&mut self, z: u8, x: u32, y: u32, tile: &[u8]) -> Result<()> {
        if !inside(z, x, y) || tile.len() > MAX_TILE {
            return Err(Error::Wrong("a tile outside of the grid or too large"));
        }
        self.c
            .prepare_cached("INSERT INTO tiles VALUES (?1, ?2, ?3, ?4)")
            .and_then(|mut q| q.execute(params![z, x, flip(z, y), tile]))
            .map_err(|e| match e.sqlite_error_code() {
                Some(ErrorCode::ConstraintViolation) => Error::Wrong("a tile twice"),
                _ => Error::Io(std::io::Error::other(e)),
            })?;
        Ok(())
    }

    pub fn finish(self) -> Result<()> {
        let ours = |e| Error::Io(std::io::Error::other(e));
        self.c.execute_batch("COMMIT").map_err(ours)?;
        self.c.close().map_err(|(_, e)| ours(e))?;
        publish(self.file, &self.target)
    }
}

fn format(t: TileType) -> Option<&'static str> {
    Some(match t {
        TileType::Mvt => "pbf",
        TileType::Png => "png",
        TileType::Jpeg => "jpg",
        TileType::Webp => "webp",
        // Not in the format, but in use.
        TileType::Avif => "avif",
        TileType::Unknown => return None,
    })
}

/// Everything the metadata says goes along.
pub fn from_pmtiles(from: &Path, to: &Path) -> Result<()> {
    let r = pmtiles::Reader::open(from)?;
    let h = r.header();
    let kind = format(h.tile_type).ok_or(Error::Unsupported("tiles of an unknown kind"))?;
    let gzip = h.tile_type == TileType::Mvt;
    if h.compression
        != if gzip {
            Compression::Gzip
        } else {
            Compression::None
        }
    {
        return Err(Error::Unsupported("the compression of the tiles"));
    }
    let mut metadata = BTreeMap::new();
    let mut json = serde_json::Map::new();
    if let serde_json::Value::Object(all) = r.metadata()? {
        for (k, v) in all {
            match v {
                serde_json::Value::String(v) => {
                    metadata.insert(k, v);
                }
                // `vector_layers` belong there, and other objects too.
                v => {
                    json.insert(k, v);
                }
            }
        }
    }
    if !json.is_empty() {
        metadata.insert("json".into(), serde_json::Value::Object(json).to_string());
    }
    let list = |v: &[f64]| v.iter().map(f64::to_string).collect::<Vec<_>>().join(",");
    metadata.insert("format".into(), kind.into());
    metadata.insert("bounds".into(), list(&h.bounds));
    metadata.insert("minzoom".into(), h.min_zoom.to_string());
    metadata.insert("maxzoom".into(), h.max_zoom.to_string());
    metadata
        .entry("name".into())
        .or_insert_with(|| "tiles".into());
    let mut w = Writer::create(to, &metadata)?;
    r.for_each(|(z, x, y), tile| w.add(z, x, y, tile))?;
    w.finish()
}

pub fn to_pmtiles(from: &Path, to: &Path) -> Result<pmtiles::Summary> {
    let r = Reader::open(from)?;
    let mut all = r.metadata().clone();
    let tile_type = match all.remove("format").as_deref() {
        Some("pbf") => TileType::Mvt,
        Some("png") => TileType::Png,
        Some("jpg" | "jpeg") => TileType::Jpeg,
        Some("webp") => TileType::Webp,
        Some("avif") => TileType::Avif,
        _ => return Err(Error::Unsupported("tiles of an unknown kind")),
    };
    for k in ["minzoom", "maxzoom"] {
        all.remove(k);
    }
    let bounds = all.remove("bounds").and_then(|b| {
        let v: Vec<f64> = b.split(',').map_while(|n| n.trim().parse().ok()).collect();
        let v: [f64; 4] = v.try_into().ok()?;
        let [w, s, e, n] = v;
        (w >= -180.0 && e <= 180.0 && s >= -90.0 && n <= 90.0 && w < e && s < n).then_some(v)
    });
    let mut metadata = serde_json::Map::new();
    if let Some(json) = all.remove("json") {
        let json: serde_json::Map<_, _> =
            serde_json::from_str(&json).map_err(|_| Error::Damaged("metadata"))?;
        metadata.extend(json);
    }
    metadata.extend(all.into_iter().map(|(k, v)| (k, v.into())));
    let mut o = pmtiles::Options::pictures(tile_type, metadata.into());
    if tile_type == TileType::Mvt {
        o.compression = Compression::Gzip;
    }
    if let Some(b) = bounds {
        o.bounds = b;
    }
    let mut w = pmtiles::Writer::create(to, o)?;
    r.for_each(|(z, x, y), tile| {
        // What the file calls a picture may be anything.
        let sound = match tile_type {
            TileType::Mvt => tile.starts_with(&[0x1f, 0x8b]),
            t => TileType::of(tile) == t,
        };
        if !sound && !tile.is_empty() {
            return Err(Error::Damaged("a tile of another kind"));
        }
        w.add(z, x, y, tile)
    })?;
    w.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

    fn png(n: u8) -> Vec<u8> {
        [PNG, &[n; 40]].concat()
    }

    fn meta() -> BTreeMap<String, String> {
        [
            ("name", "Test"),
            ("format", "png"),
            ("crs", "IAU_2015:30100"),
        ]
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .into()
    }

    #[test]
    fn there_and_back() {
        let dir = tempfile::tempdir().unwrap();
        let at = |n: &str| dir.path().join(n);
        // A name that means something in an address.
        let mut w = Writer::create(&at("a?b#%.mbtiles"), &meta()).unwrap();
        w.add(2, 1, 0, &png(1)).unwrap();
        w.add(2, 3, 3, &png(2)).unwrap();
        assert!(w.add(2, 3, 3, &png(2)).is_err() && w.add(2, 4, 0, &png(1)).is_err());
        w.finish().unwrap();
        let s = to_pmtiles(&at("a?b#%.mbtiles"), &at("a.pmtiles")).unwrap();
        assert_eq!((s.tiles, s.contents), (2, 2));
        from_pmtiles(&at("a.pmtiles"), &at("b.mbtiles")).unwrap();
        let r = Reader::open(&at("b.mbtiles")).unwrap();
        assert_eq!(r.metadata()["crs"], "IAU_2015:30100");
        assert_eq!(r.metadata()["maxzoom"], "2");
        assert_eq!(r.get(2, 1, 0).unwrap(), Some(png(1)));
        assert_eq!(r.get(2, 3, 3).unwrap(), Some(png(2)));
        assert_eq!(
            (r.get(2, 0, 0).unwrap(), r.get(40, 0, 0).unwrap()),
            (None, None)
        );
        // In the file the rows go from the south.
        let c = Connection::open(at("b.mbtiles")).unwrap();
        let row: u32 = c
            .query_row(
                "SELECT tile_row FROM tiles WHERE tile_column = 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(row, 3);
    }

    fn made(dir: &Path, sql: &str) -> Result<u64> {
        let path = dir.join("x.mbtiles");
        let _ = std::fs::remove_file(&path);
        let c = Connection::open(&path).unwrap();
        c.execute_batch("CREATE TABLE metadata (name TEXT, value TEXT);")
            .unwrap();
        c.execute_batch(sql).unwrap();
        drop(c);
        let r = Reader::open(&path)?;
        let mut n = 0;
        r.for_each(|_, _| {
            n += 1;
            Ok(())
        })?;
        Ok(n)
    }

    #[test]
    fn a_schema_of_a_stranger() {
        let dir = tempfile::tempdir().unwrap();
        let t = |sql: &str| made(dir.path(), sql);
        // As many programs write it.
        let shared = "CREATE TABLE map (zoom_level, tile_column, tile_row, tile_id);
            CREATE TABLE images (tile_data BLOB, tile_id TEXT);
            INSERT INTO images VALUES (x'89504e47', 'a');
            INSERT INTO map VALUES (1, 0, 0, 'a'), (1, 1, 1, 'a');
            CREATE VIEW tiles AS SELECT zoom_level, tile_column, tile_row, tile_data
                FROM map JOIN images ON images.tile_id = map.tile_id;";
        assert_eq!(t(shared).unwrap(), 2);
        let columns = "zoom_level, tile_column, tile_row, tile_data";
        for bad in [
            String::new(),
            format!(
                "CREATE VIEW tiles AS WITH RECURSIVE n(i) AS (SELECT 0 UNION ALL SELECT i + 1 FROM n)
                 SELECT 0 zoom_level, 0 tile_column, 0 tile_row, x'00' tile_data FROM n;"
            ),
            "CREATE TABLE z (a); INSERT INTO z VALUES (1);
             CREATE VIEW tiles AS SELECT 0 zoom_level, 0 tile_column, 0 tile_row,
                zeroblob(900000000) tile_data FROM z;"
                .into(),
            // Rows out of nothing: 1000 × 1000 × 1000.
            format!(
                "CREATE TABLE z (a); INSERT INTO z SELECT 1 FROM (WITH RECURSIVE n(i) AS
                    (SELECT 0 UNION ALL SELECT i + 1 FROM n WHERE i < 999) SELECT i FROM n);
                 CREATE VIEW tiles AS SELECT 0 zoom_level, 0 tile_column, 0 tile_row,
                    x'00' tile_data FROM z a, z b, z c;"
            ),
            format!("CREATE TABLE tiles ({columns}); INSERT INTO tiles VALUES (2, 4, 0, x'00');"),
            format!("CREATE TABLE tiles ({columns}); INSERT INTO tiles VALUES (-1, 0, 0, x'00');"),
            format!("CREATE TABLE tiles ({columns}); INSERT INTO tiles VALUES (0, 0, 0, 'text');"),
            "CREATE TABLE tiles (a, b);".into(),
        ] {
            assert!(t(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn damaged_files_are_errors() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.mbtiles");
        let mut w = Writer::create(&path, &meta()).unwrap();
        for i in 0..200u32 {
            w.add(4, i % 16, i / 16, &png(i as u8)).unwrap();
        }
        w.finish().unwrap();
        let good = std::fs::read(&path).unwrap();
        for cut in (0..good.len()).step_by(997) {
            std::fs::write(&path, &good[..cut]).unwrap();
            assert!(Reader::open(&path).is_err(), "{cut}");
        }
        // Whatever comes out, it comes out in time and without a panic.
        for i in (0..good.len()).step_by(211) {
            let mut bad = good.clone();
            bad[i] ^= 0xff;
            std::fs::write(&path, &bad).unwrap();
            if let Ok(r) = Reader::open(&path) {
                let _ = r.for_each(|_, _| Ok(()));
                let _ = r.get(4, 3, 3);
            }
        }
        let _ = to_pmtiles(&path, &dir.path().join("a.pmtiles"));
        // A page in the place of a picture does not pass.
        let mut w = Writer::create(&path, &meta()).unwrap();
        w.add(0, 0, 0, b"<script>").unwrap();
        w.finish().unwrap();
        assert!(to_pmtiles(&path, &dir.path().join("a.pmtiles")).is_err());
    }
}
