//! Names of the IAU as features.
//!
//! The Gazetteer of Planetary Nomenclature gives Latin names, and those are
//! what the map writes. A Russian or a Kazakh name is taken only where
//! Wikidata has one for the same number of the gazetteer: nothing is
//! translated here.

use anyhow::{Context, Result, bail, ensure};
use geobuild::extsort::Sorter;
use geobuild::features::{sort_key, write_blocks};
use geobuild::{TileOptions, build_tiles};
use geocore::{Attrs, Body, Class, Coord, Feature, FeatureId, Frame, Geometry, SourceKind};
use geoformat::features::{self as format, FeatureWriter};
use geoformat::{ContainerWriter, FileKind};
use geosource::shapefile::{Table, unzip};
use std::collections::HashMap;
use std::path::Path;

/// Names and tracks need no deeper tiles: 5 m to a unit there.
pub const MAX_ZOOM: u8 = 12;
/// More than the whole gazetteer, unpacked.
const LARGEST: u64 = 512 << 20;

/// A line of the gazetteer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Name {
    /// Its number in the gazetteer.
    pub id: u64,
    pub name: String,
    /// Type of the IAU, two letters: `AA` is a crater, `SF` one with the name
    /// of its neighbour and a letter.
    pub code: String,
    /// Degrees to the east, −180..180, and to the north.
    pub lon: f64,
    pub lat: f64,
    /// Kilometres; for long ones their length. 0: the gazetteer has none.
    pub diameter_km: f64,
    pub origin: Option<String>,
    /// Year, or the day where the gazetteer knows it.
    pub approved: Option<String>,
    pub quad: Option<String>,
}

pub fn class(code: &str) -> Class {
    match code {
        "AA" | "SF" => Class::CRATER,
        "ME" => Class::MARE,
        "MO" => Class::MONS,
        "VA" => Class::VALLIS,
        "RI" => Class::RIMA,
        "RU" => Class::RUPES,
        "LC" => Class::LACUS,
        "SI" => Class::SINUS,
        "PA" => Class::PALUS,
        "OC" => Class::OCEANUS,
        "PL" => Class::PLANITIA,
        "DO" => Class::DORSUM,
        "CA" => Class::CATENA,
        "PR" => Class::PROMONTORIUM,
        _ => Class::PLANET_FEATURE,
    }
}

/// `1935/01/01 00:00:00`: where only the year is known the gazetteer writes
/// the first day of it.
fn day(text: &str) -> Option<String> {
    let text = text.split([' ', 'T']).next()?.replace('/', "-");
    let mut parts = text.split('-');
    let year = parts
        .next()
        .filter(|y| y.len() == 4 && y.bytes().all(|b| b.is_ascii_digit()))?;
    match (parts.next(), parts.next()) {
        (Some("01"), Some("01")) | (None, _) | (_, None) => Some(year.into()),
        _ => Some(text),
    }
}

/// Reads the gazetteer: the archive with a shapefile, its `.dbf`, or a table
/// in CSV as the search of the site gives it.
pub fn read(path: &Path) -> Result<Vec<Name>> {
    let name = path.display().to_string();
    let len = std::fs::metadata(path).with_context(|| name.clone())?.len();
    ensure!(len <= LARGEST, "{name}: too large for a list of names");
    let data = std::fs::read(path)?;
    let list = if data.starts_with(b"PK") {
        table(&Table::parse(&unzip(&data, ".dbf")?)?)
    } else if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("dbf"))
    {
        table(&Table::parse(&data)?)
    } else {
        comma_separated(&data)
    };
    let list = list.with_context(|| name.clone())?;
    ensure!(!list.is_empty(), "{name}: no names");
    Ok(list)
}

fn table(t: &Table) -> Result<Vec<Name>> {
    (0..t.len())
        .filter_map(|row| one(|field| t.get(row, field[0])).transpose())
        .collect()
}

fn comma_separated(data: &[u8]) -> Result<Vec<Name>> {
    let mut r = csv::ReaderBuilder::new().flexible(true).from_reader(data);
    let plain = |s: &str| s.trim().to_ascii_lowercase().replace([' ', '_'], "");
    let head: Vec<String> = r.headers()?.iter().map(plain).collect();
    let mut out = Vec::new();
    for row in r.records() {
        let row = row?;
        let get = |fields: &[&str]| {
            let at = head
                .iter()
                .position(|h| fields.iter().any(|f| *h == plain(f)))?;
            let v = row.get(at)?.trim();
            (!v.is_empty()).then(|| v.to_owned())
        };
        out.extend(one(get)?);
    }
    Ok(out)
}

/// One line; `get` knows a field by any of several names, the first of which
/// is that of the shapefile. `None`: a name that is not in use.
fn one(get: impl Fn(&[&str]) -> Option<String>) -> Result<Option<Name>> {
    let approval = get(&["approval", "Approval_Status"]);
    if approval.is_some_and(|a| !a.starts_with("Adopted") && a != "5") {
        return Ok(None);
    }
    let name = get(&["name", "Feature_Name"]).context("a line without a name")?;
    let id = get(&["link", "Feature_ID"]).context("a name without a number")?;
    let id = id.rsplit('/').next().and_then(|n| n.parse().ok());
    let number = |fields: &[&str]| -> Result<f64> {
        let v = get(fields).with_context(|| format!("{name}: no {}", fields[0]))?;
        let v: f64 = v.parse().with_context(|| format!("{name}: {v:?}"))?;
        ensure!(v.is_finite(), "{name}: {v}");
        Ok(v)
    };
    let (lon, lat) = (
        number(&["center_lon", "Center_Longitude"])?,
        number(&["center_lat", "Center_Latitude"])?,
    );
    ensure!(
        (-360.0..=360.0).contains(&lon) && (-90.0..=90.0).contains(&lat),
        "{name}: a place outside of the body"
    );
    Ok(Some(Name {
        id: id.with_context(|| format!("{name}: no number"))?,
        code: get(&["code", "Feature_Type_Code"]).unwrap_or_default(),
        lon: (lon + 180.0).rem_euclid(360.0) - 180.0,
        lat,
        diameter_km: number(&["diameter", "Diameter"]).unwrap_or(0.0).max(0.0),
        origin: get(&["origin", "Origin"]),
        approved: get(&["approvaldt", "Approval_Date"]).and_then(|d| day(&d)),
        quad: get(&["quad_code", "Quad"]),
        name,
    }))
}

/// Names in other languages by the number of the gazetteer.
pub type Translations = HashMap<u64, Vec<(String, String)>>;

/// The languages of the program that have an alphabet of their own; English
/// maps use the Latin names.
pub const LANGUAGES: [&str; 2] = ["kk", "ru"];

/// The question to `https://query.wikidata.org/sparql` whose answer in JSON
/// [`translations`] reads. P2824 is the number in the gazetteer.
pub const QUERY: &str = "SELECT ?i ?id ?l WHERE { ?i wdt:P2824 ?id ; rdfs:label ?l . \
                         FILTER(LANG(?l) IN (\"ru\",\"kk\")) } ORDER BY ?id";

/// Reads an answer of Wikidata to [`QUERY`].
pub fn translations(path: &Path) -> Result<Translations> {
    let text = std::fs::read(path).with_context(|| path.display().to_string())?;
    let all: serde_json::Value = serde_json::from_slice(&text)?;
    let rows = all["results"]["bindings"]
        .as_array()
        .context("not an answer of Wikidata")?;
    let mut out = Translations::new();
    for r in rows {
        let id = r["id"]["value"].as_str().and_then(|v| v.parse().ok());
        let (Some(id), Some(label)) = (id, r["l"]["value"].as_str()) else {
            continue;
        };
        let lang = r["l"]["xml:lang"].as_str().unwrap_or("");
        if let (true, Some(label)) = (LANGUAGES.contains(&lang), proper(label)) {
            let list = out.entry(id).or_default();
            // Two objects of Wikidata with one number: the first one counts.
            if list.iter().all(|(l, _)| l != lang) {
                list.push((lang.into(), label));
            }
        }
    }
    Ok(out)
}

/// «Реутов (кратер)» is Реутов. A label in Latin letters is no translation.
fn proper(label: &str) -> Option<String> {
    let name = label.split(" (").next()?.trim();
    let cyrillic = |c: char| ('\u{400}'..='\u{52f}').contains(&c);
    name.chars().any(cyrillic).then(|| name.to_owned())
}

pub fn features(names: &[Name], other: &Translations, body: &Body, namespace: u8) -> Vec<Feature> {
    let one = |n: &Name| {
        let metres = n.diameter_km * 1000.0;
        let mut attrs = Attrs::default();
        attrs.set("name", &*n.name);
        for (lang, name) in other.get(&n.id).into_iter().flatten() {
            attrs.set(&format!("name:{lang}"), &**name);
        }
        attrs.set("iau:id", n.id.to_string());
        attrs.set("kind", format!("iau={}", n.code));
        attrs.set("min_zoom", body.name_zoom(metres).to_string());
        if metres > 0.0 {
            attrs.set("diameter_m", format!("{}", metres.round()));
        }
        for (key, v) in [
            ("origin", &n.origin),
            ("approved", &n.approved),
            ("quad", &n.quad),
        ] {
            if let Some(v) = v {
                attrs.set(key, &**v);
            }
        }
        Feature {
            id: FeatureId::new(SourceKind::Other, u64::from(namespace) << 58 | n.id),
            class: class(&n.code),
            geometry: Geometry::Points(vec![Coord::from_degrees(n.lon, n.lat)]),
            attrs,
        }
    };
    names.iter().map(one).collect()
}

/// Writes a file of features in the order of the format.
pub fn write(list: &[Feature], out: &Path, meta: &str) -> Result<()> {
    ensure!(!list.is_empty(), "no features to write");
    let dir = out.parent().context("a directory")?;
    let sorter = Sorter::new(dir, 32 << 20)?;
    sorter.with(|w| {
        for f in list {
            w.push(sort_key(f), &format::encode_block(std::slice::from_ref(f)));
        }
    })?;
    let mut file = ContainerWriter::create(out, FileKind::Features)?;
    file.section(format::TAG_META, meta.as_bytes())?;
    let mut writer = FeatureWriter::new(&mut file)?;
    write_blocks(sorter, &mut writer, |_| {})?;
    let boxes = writer.finish()?;
    format::write_boxes(&mut file, &boxes)?;
    file.finish()?;
    Ok(())
}

/// The features of a map of a frame at the places they have there.
fn turned(list: &[Feature], frame: Frame) -> Vec<Feature> {
    let edge = geocore::mercator::MAX_LAT;
    let from = crate::warp::POLAR_FROM;
    let mut out = Vec::new();
    for f in list {
        let b = f.geometry.bbox();
        let far = match frame {
            // Beyond the edge of the map a name would stand at the edge.
            Frame::Main => b.min.lat_deg() > edge || b.max.lat_deg() < -edge,
            Frame::North => b.max.lat_deg() < from,
            Frame::South => b.min.lat_deg() > -from,
        };
        // Near the pole a frame has everything, elsewhere the overview.
        let early = f.attrs.get("min_zoom").and_then(|z| z.parse::<u8>().ok());
        let overview = early.is_some_and(|z| z <= crate::warp::OVERVIEW);
        if far && (frame == Frame::Main || !overview) {
            continue;
        }
        let place = |c: &Coord| {
            let (lon, lat) = frame.forward(c.lon_deg(), c.lat_deg());
            Coord::from_degrees(lon, lat)
        };
        let line = |l: &Vec<Coord>| l.iter().map(place).collect::<Vec<_>>();
        let geometry = match &f.geometry {
            _ if frame == Frame::Main => f.geometry.clone(),
            Geometry::Points(p) => Geometry::Points(p.iter().map(place).collect()),
            Geometry::Lines(l) => Geometry::Lines(l.iter().map(line).collect()),
            // Areas may lie over the edge of the frame, which needs cutting.
            Geometry::Polygons(_) => continue,
        };
        out.push(Feature {
            geometry,
            ..f.clone()
        });
    }
    out
}

/// Vector tiles of a frame. `work` is for files that go away again.
pub fn tiles(list: &[Feature], frame: Frame, out: &Path, work: &Path, meta: &str) -> Result<()> {
    let list = turned(list, frame);
    if list.is_empty() {
        bail!("nothing for the frame {}", frame.id());
    }
    let dir = tempfile::tempdir_in(work)?;
    let part = dir.path().join("features.jgf");
    write(&list, &part, meta)?;
    let options = TileOptions {
        max_zoom: MAX_ZOOM,
        meta: meta.into(),
        everywhere: true,
        ..TileOptions::default()
    };
    build_tiles(&part, out, &options, &|_, _| {})?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use geocore::body::MOON;
    use geocore::mercator::{TileId, WorldPoint};
    use geoformat::Container;
    use geoformat::tile::{self, Tile};

    const CSV: &str = "Feature_ID,Feature_Name,Diameter,Center_Latitude,Center_Longitude,\
Feature_Type_Code,Approval_Status,Approval_Date,Origin,Quad
6163,Tycho,85.29,-43.2958,348.7847,AA,Adopted by IAU,1935/01/01,\"Tycho Brahe; Danish astronomer.\",LAC-112
5442,Shackleton,20.92,-89.67,129.78,AA,Adopted by IAU,1994/01/01,,LAC-144
1,Nowhere,3,0,0,AA,Dropped,1900,,
13562,Tycho R,4.4991364,-41.9076,346.3178,SF,Adopted by IAU,2006/03/04 00:00:00,,LAC-112
";

    fn list(dir: &Path) -> Vec<Feature> {
        std::fs::write(dir.join("a.csv"), CSV).unwrap();
        std::fs::write(
            dir.join("a.json"),
            r#"{"results":{"bindings":[
{"id":{"value":"6163"},"l":{"xml:lang":"ru","value":"Тихо (лунный кратер)"}},
{"id":{"value":"6163"},"l":{"xml:lang":"kk","value":"Tycho"}},
{"id":{"value":"x"},"l":{"xml:lang":"ru","value":"Б"}}]}}"#,
        )
        .unwrap();
        let names = read(&dir.join("a.csv")).unwrap();
        let other = translations(&dir.join("a.json")).unwrap();
        features(&names, &other, &MOON, 5)
    }

    #[test]
    fn a_line_of_the_gazetteer() {
        let dir = tempfile::tempdir().unwrap();
        let all = list(dir.path());
        assert_eq!(all.len(), 3);
        let tycho = &all[0];
        let get = |k| tycho.attrs.get(k);
        assert_eq!((get("name"), get("name:ru")), (Some("Tycho"), Some("Тихо")));
        // Nobody has a Kazakh name for it, so there is none.
        assert_eq!((get("name:kk"), get("iau:id")), (None, Some("6163")));
        assert_eq!(
            (get("approved"), get("diameter_m")),
            (Some("1935"), Some("85290"))
        );
        assert_eq!(all[2].attrs.get("approved"), Some("2006-03-04"));
        assert_eq!(all[2].class, Class::CRATER);
        let Geometry::Points(p) = &tycho.geometry else {
            panic!()
        };
        assert!((p[0].lon_deg() + 11.2153).abs() < 1e-6);
        std::fs::write(dir.path().join("b.csv"), "Feature_ID,Feature_Name\n1,A\n").unwrap();
        assert!(read(&dir.path().join("b.csv")).is_err());
        std::fs::write(dir.path().join("b.zip"), "PK\x03\x04 broken").unwrap();
        assert!(read(&dir.path().join("b.zip")).is_err());
    }

    #[test]
    fn a_name_at_the_pole_is_on_its_own_map_only() {
        let dir = tempfile::tempdir().unwrap();
        let all = list(dir.path());
        for (frame, id, seen) in [
            (Frame::Main, 5442, false),
            (Frame::North, 5442, true),
            (Frame::South, 5442, true),
            (Frame::Main, 6163, true),
            (Frame::South, 6163, true),
            (Frame::North, 13562, false),
        ] {
            let out = dir.path().join("t.jgf");
            tiles(&all, frame, &out, dir.path(), "{}").unwrap();
            let file = Container::open(&out, FileKind::Tiles).unwrap();
            let set = file.blobs(tile::BLOBS).unwrap();
            let f = all.iter().find(|f| f.id.0 & 0xffff == id).unwrap();
            let Geometry::Points(p) = &f.geometry else {
                panic!()
            };
            let (lon, lat) = frame.forward(p[0].lon_deg(), p[0].lat_deg());
            let at = WorldPoint::from_coord(Coord::from_degrees(lon, lat));
            let t = TileId::containing(at, 4);
            let found = set.get(t.key()).unwrap().is_some_and(|b| {
                let t = Tile::from_blob(b).unwrap();
                t.layers
                    .iter()
                    .flat_map(|l| &l.features)
                    .any(|o| o.id == f.id)
            });
            assert_eq!(found, seen, "{frame:?} {id}");
        }
    }
}
