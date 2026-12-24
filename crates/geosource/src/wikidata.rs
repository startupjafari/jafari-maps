//! Names from Wikidata (CC0): the table that its query service gives for the
//! question in `docs/GEOFUSION.md`. A person downloads it in a browser. The
//! program does not ask Wikidata itself: the service wants automated clients
//! to name a contact.

use crate::openaddresses::{AddressError as Error, csv_row};
use geocore::Coord;
use std::collections::HashSet;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

/// More rows than any country has.
const MAX_ITEMS: usize = 20_000_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// `Q` and a number, as in the tag `wikidata` of OpenStreetMap.
    pub id: String,
    pub at: Coord,
    /// Labels in Kazakh, Russian and English.
    pub names: [Option<String>; 3],
}

/// Reads the CSV with the columns `item`, `coord`, `kk`, `ru`, `en` in any
/// order. The second value counts rows without an id or a position on Earth.
pub fn read(path: &Path) -> Result<(Vec<Item>, u64), Error> {
    let mut file = BufReader::with_capacity(1 << 18, File::open(path)?);
    let (mut row, mut bad) = (Vec::new(), 0);
    if !csv_row(&mut file, &mut row)? {
        return Err(Error::Format("empty"));
    }
    let name = |h: &String| h.trim_start_matches('\u{feff}').trim().to_owned();
    let header: Vec<String> = row.iter().map(name).collect();
    let column = |n: &str| header.iter().position(|h| h == n);
    let [Some(id), Some(at), Some(kk), Some(ru), Some(en)] =
        ["item", "coord", "kk", "ru", "en"].map(column)
    else {
        return Err(Error::Format("no columns item, coord, kk, ru, en"));
    };
    let mut out: Vec<Item> = Vec::new();
    // An item with two positions comes twice.
    let mut seen = HashSet::new();
    while csv_row(&mut file, &mut row)? {
        let text = |c: usize| row.get(c).map_or("", |s| s.trim());
        let (Some(q), Some(at)) = (number(text(id)), point(text(at))) else {
            bad += 1;
            continue;
        };
        if !seen.insert(q.to_owned()) {
            continue;
        }
        if out.len() == MAX_ITEMS {
            return Err(Error::Format("too many rows"));
        }
        out.push(Item {
            id: q.to_owned(),
            at,
            names: [kk, ru, en].map(|c| Some(text(c).to_owned()).filter(|n| !n.is_empty())),
        });
    }
    Ok((out, bad))
}

/// `http://www.wikidata.org/entity/Q35493`
fn number(uri: &str) -> Option<&str> {
    let q = uri.rsplit('/').next()?;
    let digits = q.strip_prefix('Q')?;
    let ok = (1..=12).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit());
    ok.then_some(q)
}

/// `Point(76.95 43.25)`; those of other planets begin with an address.
fn point(wkt: &str) -> Option<Coord> {
    let inner = wkt.strip_prefix("Point(")?.strip_suffix(')')?;
    let (lon, lat) = inner.split_once(' ')?;
    let (lon, lat): (f64, f64) = (lon.parse().ok()?, lat.parse().ok()?);
    (lon.abs() <= 180.0 && lat.abs() <= 90.0).then(|| Coord::from_degrees(lon, lat))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &[u8]) -> Result<(Vec<Item>, u64), Error> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("names.csv");
        std::fs::write(&path, text).unwrap();
        read(&path)
    }

    #[test]
    fn reads_the_table_of_the_query_service() {
        let csv = "item,coord,kk,ru,en\r\n\
            http://www.wikidata.org/entity/Q35493,Point(76.95 43.25),Алматы,Алма-Ата,Almaty\r\n\
            http://www.wikidata.org/entity/Q35493,Point(76.9 43.2),Алматы,Алма-Ата,Almaty\r\n\
            http://www.wikidata.org/entity/Q1,<http://www.wikidata.org/entity/Q111> Point(1 2),а,б,c\r\n\
            http://www.wikidata.org/entity/L1,Point(1 2),а,б,c\r\n\
            http://www.wikidata.org/entity/Q2,Point(1 95),а,б,c\r\n\
            http://www.wikidata.org/entity/Q3,Point(70 50),,\"Село, малое\",\r\n";
        let (list, bad) = run(csv.as_bytes()).unwrap();
        assert_eq!((list.len(), bad), (2, 3));
        assert_eq!(list[0].id, "Q35493");
        assert_eq!(list[0].at, Coord::from_degrees(76.95, 43.25));
        assert_eq!(list[1].names, [None, Some("Село, малое".into()), None]);
    }

    #[test]
    fn foreign_and_damaged_files_are_refused() {
        let long = [b"item,coord,kk,ru,en\n".to_vec(), vec![b'x'; 2 << 20]].concat();
        for bad in [
            &b""[..],
            b"item,kk,ru\nQ1,a,b\n",
            b"{\"head\":{}}",
            b"item,coord,kk,ru,en\nQ1,\"open\n",
            b"item,coord,kk,ru,en\nQ1,\xff,,,\n",
            &long,
        ] {
            assert!(run(bad).is_err());
        }
        assert_eq!(run(b"item,coord,kk,ru,en\n").unwrap(), (vec![], 0));
    }
}
