//! GeoPackage, OGC 12-128r18: tables with geometry in a file of SQLite.
//! The file is a stranger's, and its schema is a program: a view may never
//! end, a computed column may be larger than the memory. So it is opened out
//! of memory and read only, and
//! - every table that is read, also those of the standard, is an ordinary one
//!   and has no computed columns, see [`plain`];
//! - SQLite itself refuses functions, recursion, views and all that is not
//!   reading of an ordinary table;
//! - the time and the size of a value and of a row have limits.

use super::geometry::{Geo, Project};
use super::shapefile::whole;
use super::{Each, FormatError, Limits, wkb};
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use rusqlite::limits::Limit;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, ErrorCode, OptionalExtension};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

const MAGIC: &[u8] = b"SQLite format 3\0";
/// One value: five times a geometry of 200 000 vertices with Z and M.
const VALUE: i32 = 32 << 20;
/// All values of a row. A text that is not UTF-8 grows threefold.
const ROW: usize = 64 << 20;
const COLUMNS: i32 = 1000;
const LAYERS: usize = 1000;
/// Steps of SQLite between two looks at the clock.
const STEPS: i32 = 10_000;

fn bad<E>(_: E) -> FormatError {
    FormatError::Syntax {
        format: "GeoPackage",
        at: 0,
    }
}

pub fn failed(e: rusqlite::Error) -> FormatError {
    match e.sqlite_error_code() {
        Some(ErrorCode::OperationInterrupted) if crate::net::cancelled() => FormatError::Cancelled,
        Some(ErrorCode::OperationInterrupted | ErrorCode::TooBig) => FormatError::TooLarge,
        _ => bad(e),
    }
}

struct File {
    c: Connection,
    /// Ordinary tables in small letters, and their order.
    tables: HashMap<String, usize>,
}

/// Lets through the reading of these tables, these functions of SQLite and
/// nothing else.
pub fn guard(
    c: &mut Connection,
    tables: HashSet<String>,
    functions: &'static [&'static str],
) -> Result<(), FormatError> {
    let may = move |x: AuthContext<'_>| match x.action {
        AuthAction::Select => Authorization::Allow,
        // The accessor is a view.
        AuthAction::Read { table_name, .. }
            if x.accessor.is_none() && tables.contains(&table_name.to_ascii_lowercase()) =>
        {
            Authorization::Allow
        }
        AuthAction::Function { function_name } if functions.contains(&function_name) => {
            Authorization::Allow
        }
        AuthAction::Pragma {
            pragma_name: "table_xinfo",
            ..
        } => Authorization::Allow,
        _ => Authorization::Deny,
    };
    c.authorizer(Some(may)).map_err(bad)
}

fn open(data: &[u8], limits: &Limits) -> Result<File, FormatError> {
    if !data.starts_with(MAGIC) || data.len() < 100 {
        return Err(bad(()));
    }
    // SQLite takes a file that was cut as long as it does not need the rest.
    let page = match u16::from_be_bytes([data[16], data[17]]) {
        1 => 65_536,
        n => usize::from(n),
    };
    let pages = u32::from_be_bytes([data[28], data[29], data[30], data[31]]) as usize;
    if data.len() < pages.saturating_mul(page) {
        return Err(bad(()));
    }
    let mut c = Connection::open_in_memory().map_err(bad)?;
    // The journal of a file in the WAL mode is not here, and there is no
    // place for one: the header says which mode it is.
    let head = [&data[..18], &[1, 1]].concat();
    let whole = std::io::Read::chain(&head[..], &data[20..]);
    c.deserialize_read_exact("main", whole, data.len(), true)
        .map_err(bad)?;
    let limits = *limits;
    let stop = move || limits.check().is_err();
    c.progress_handler(STEPS, Some(stop)).map_err(bad)?;
    for (what, most) in [
        (Limit::SQLITE_LIMIT_LENGTH, VALUE),
        (Limit::SQLITE_LIMIT_COLUMN, COLUMNS),
    ] {
        c.set_limit(what, most).map_err(bad)?;
    }
    c.pragma_update(None, "trusted_schema", false)
        .map_err(bad)?;
    c.pragma_update(None, "cell_size_check", true)
        .map_err(bad)?;
    let schema = ["sqlite_master", "sqlite_schema"].map(str::to_owned);
    guard(&mut c, schema.into(), &[])?;
    let tables = tables(&c).map_err(failed)?;
    guard(&mut c, tables.keys().cloned().collect(), &[])?;
    Ok(File { c, tables })
}

/// Views have another type; virtual tables have this one and no page.
pub fn tables(c: &Connection) -> rusqlite::Result<HashMap<String, usize>> {
    let mut q = c.prepare("SELECT type, name, rootpage, sql FROM sqlite_schema")?;
    let mut rows = q.query([])?;
    let mut out = HashMap::new();
    while let Some(r) = rows.next()? {
        let text = |i| r.get_ref(i).ok().and_then(|v| v.as_str().ok());
        let page = r.get_ref(2)?.as_i64().unwrap_or(0);
        let sql = text(3).and_then(|s| s.get(..13));
        if text(0) == Some("table")
            && page > 0
            && sql.is_some_and(|s| s.eq_ignore_ascii_case("CREATE TABLE "))
            && let Some(name) = text(1)
        {
            out.insert(name.to_ascii_lowercase(), out.len());
        }
    }
    Ok(out)
}

fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

struct Layer {
    table: String,
    column: String,
    srs: i64,
}

impl File {
    fn place(&self, table: &str) -> Option<usize> {
        self.tables.get(&table.to_ascii_lowercase()).copied()
    }

    fn plain(&self, table: &str) -> Result<(), FormatError> {
        self.place(table).ok_or_else(|| bad(()))?;
        plain(&self.c, table)
    }

    fn layers(&self) -> Result<Vec<Layer>, FormatError> {
        self.plain("gpkg_geometry_columns")?;
        let sql = "SELECT table_name, column_name, srs_id FROM gpkg_geometry_columns";
        let mut q = self.c.prepare(sql).map_err(failed)?;
        let mut rows = q.query([]).map_err(failed)?;
        let mut out = BTreeMap::new();
        while let Some(r) = rows.next().map_err(failed)? {
            let name = r.get_ref(0).map_err(failed)?;
            let Some(table) = name.as_str().ok() else {
                continue;
            };
            // The standard allows one geometry in a table.
            if let Some(at) = self.place(table)
                && out.len() < LAYERS
                && !out.contains_key(&at)
            {
                let layer = Layer {
                    table: table.to_owned(),
                    column: r.get(1).map_err(failed)?,
                    srs: r.get(2).map_err(failed)?,
                };
                out.insert(at, layer);
            }
        }
        Ok(out.into_values().collect())
    }
}

/// An error if a column of a known table is computed. The guard does not see
/// the functions of a column: SQLite read them earlier.
pub fn plain(c: &Connection, table: &str) -> Result<(), FormatError> {
    let sql = format!("PRAGMA table_xinfo({})", quoted(table));
    let mut q = c.prepare(&sql).map_err(failed)?;
    let mut rows = q.query([]).map_err(failed)?;
    while let Some(r) = rows.next().map_err(failed)? {
        // 2 and 3: a generated column, virtual and stored.
        if r.get::<_, i64>("hidden").map_err(failed)? != 0 {
            return Err(bad(()));
        }
    }
    Ok(())
}

pub fn layers(data: &[u8], limits: &Limits) -> Result<Vec<String>, FormatError> {
    let all = open(data, limits)?.layers()?;
    Ok(all.into_iter().map(|l| l.table).collect())
}

fn projection(file: &File, srs: i64) -> Result<Project, FormatError> {
    file.plain("gpkg_spatial_ref_sys")?;
    let known: Option<(String, i64)> = file
        .c
        .query_row(
            "SELECT organization, organization_coordsys_id FROM gpkg_spatial_ref_sys
             WHERE srs_id = ?1",
            [srs],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(failed)?;
    let code = match known {
        Some((who, code)) if who.eq_ignore_ascii_case("EPSG") => code,
        // 0: degrees of an unknown ellipsoid.
        _ => srs,
    };
    match code {
        0 | 4326 | 4258 | 4979 => Ok(Project::Degrees),
        3857 | 900_913 | 102_100 => Ok(Project::Mercator),
        _ => Err(FormatError::Crs),
    }
}

/// All layers, or the one with this name.
pub fn records(
    data: &[u8],
    layer: Option<&str>,
    limits: &Limits,
    each: Each,
) -> Result<(), FormatError> {
    let file = open(data, limits)?;
    let mut all = file.layers()?;
    if let Some(l) = layer {
        all.retain(|x| x.table == l);
    }
    if all.is_empty() {
        return Err(FormatError::NoRecords);
    }
    for l in &all {
        let project = projection(&file, l.srs)?;
        file.plain(&l.table)?;
        let sql = format!("SELECT * FROM {}", quoted(&l.table));
        let mut q = file.c.prepare(&sql).map_err(failed)?;
        let names: Vec<String> = q.column_names().map(Into::into).collect();
        let own = names.iter().position(|n| n.eq_ignore_ascii_case(&l.column));
        let own = own.ok_or_else(|| bad(()))?;
        let mut rows = q.query([]).map_err(failed)?;
        while let Some(r) = rows.next().map_err(failed)? {
            let mut size = 0;
            for i in 0..names.len() {
                size += match r.get_ref(i).map_err(bad)? {
                    ValueRef::Text(b) | ValueRef::Blob(b) => b.len(),
                    _ => 0,
                };
            }
            if size > ROW {
                return Err(FormatError::TooLarge);
            }
            let geometry = match r.get_ref(own).map_err(bad)? {
                ValueRef::Null => Geo::None,
                ValueRef::Blob(b) => blob(b, project, limits),
                _ => Geo::Bad("bad_geometry"),
            };
            let mut values = Map::new();
            if !matches!(geometry, Geo::Bad("outside")) {
                for (i, name) in names.iter().enumerate().filter(|(i, _)| *i != own) {
                    let v = match r.get_ref(i).map_err(bad)? {
                        ValueRef::Integer(n) => n.into(),
                        ValueRef::Real(n) => match serde_json::Number::from_f64(n) {
                            Some(n) => whole(Value::Number(n)),
                            None => continue,
                        },
                        ValueRef::Text(t) => String::from_utf8_lossy(t).into(),
                        ValueRef::Null | ValueRef::Blob(_) => continue,
                    };
                    values.insert(name.clone(), v);
                }
            }
            if !each(Value::Object(values), geometry)? {
                return Ok(());
            }
        }
    }
    Ok(())
}

/// The header of a geometry, part 2.1.3 of the standard, then WKB.
fn blob(b: &[u8], project: Project, limits: &Limits) -> Geo {
    let wrong = Geo::Bad("bad_geometry");
    let (Some(b"GP"), Some(&flags)) = (b.get(..2), b.get(3)) else {
        return wrong;
    };
    let numbers = match flags >> 1 & 7 {
        0 => 0,
        1 => 4,
        2 | 3 => 6,
        4 => 8,
        _ => return wrong,
    };
    let Some(body) = b.get(8 + numbers * 8..) else {
        return wrong;
    };
    // Bit 4: empty.
    if flags & 0x10 != 0 {
        return Geo::None;
    }
    if let Some(area) = limits.area
        && numbers > 0
    {
        // West, east, south, north.
        let n = |i: usize| {
            let at = 8 + i * 8;
            let raw: [u8; 8] = b[at..at + 8].try_into().unwrap_or_default();
            if flags & 1 == 1 {
                f64::from_le_bytes(raw)
            } else {
                f64::from_be_bytes(raw)
            }
        };
        if let Some(b) = project.bounds([n(0), n(2), n(1), n(3)])
            && !crate::quality::touches(&b, &area)
        {
            return Geo::Bad("outside");
        }
    }
    wkb::parse(body, project, limits.vertices).into()
}
