//! GeoPackage, OGC 12-128r18: tables with geometry in a file of SQLite.
//! The file is a stranger's: it is opened out of memory and read only, and
//! nothing in it runs — only plain tables are read, no views.

use super::geometry::{Geo, Project};
use super::shapefile::whole;
use super::{Each, FormatError, Limits, wkb};
use rusqlite::limits::Limit;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OptionalExtension};
use serde_json::{Map, Value};

const MAGIC: &[u8] = b"SQLite format 3\0";

fn bad<E>(_: E) -> FormatError {
    FormatError::Syntax {
        format: "GeoPackage",
        at: 0,
    }
}

fn open(data: &[u8]) -> Result<Connection, FormatError> {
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
    c.pragma_update(None, "trusted_schema", false)
        .map_err(bad)?;
    c.pragma_update(None, "cell_size_check", true)
        .map_err(bad)?;
    c.set_limit(Limit::SQLITE_LIMIT_LENGTH, 64 << 20)
        .map_err(bad)?;
    Ok(c)
}

fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

struct Layer {
    table: String,
    column: String,
    srs: i64,
}

fn list(c: &Connection) -> rusqlite::Result<Vec<Layer>> {
    // `sql` of a real table; views and virtual tables are left out.
    let mut q = c.prepare(
        "SELECT g.table_name, g.column_name, g.srs_id FROM gpkg_geometry_columns g
         JOIN sqlite_schema s ON s.type = 'table' AND s.name = g.table_name COLLATE NOCASE
             AND s.sql NOT LIKE 'CREATE VIRTUAL%'
         ORDER BY s.rowid LIMIT 1000",
    )?;
    let rows = q.query_map([], |r| {
        Ok(Layer {
            table: r.get(0)?,
            column: r.get(1)?,
            srs: r.get(2)?,
        })
    })?;
    rows.collect()
}

pub fn layers(data: &[u8]) -> Result<Vec<String>, FormatError> {
    let all = list(&open(data)?).map_err(bad)?;
    Ok(all.into_iter().map(|l| l.table).collect())
}

fn projection(c: &Connection, srs: i64) -> Result<Project, FormatError> {
    let known: Option<(String, i64)> = c
        .query_row(
            "SELECT organization, organization_coordsys_id FROM gpkg_spatial_ref_sys
             WHERE srs_id = ?1",
            [srs],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(bad)?;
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
    let c = open(data)?;
    let mut all = list(&c).map_err(bad)?;
    if let Some(l) = layer {
        all.retain(|x| x.table == l);
    }
    if all.is_empty() {
        return Err(FormatError::NoRecords);
    }
    for l in &all {
        let project = projection(&c, l.srs)?;
        let sql = format!("SELECT * FROM {}", quoted(&l.table));
        let mut q = c.prepare(&sql).map_err(bad)?;
        let names: Vec<String> = q.column_names().map(Into::into).collect();
        let own = names.iter().position(|n| n.eq_ignore_ascii_case(&l.column));
        let own = own.ok_or_else(|| bad(()))?;
        let mut rows = q.query([]).map_err(bad)?;
        while let Some(r) = rows.next().map_err(bad)? {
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
