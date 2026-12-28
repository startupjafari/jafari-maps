//! GeoNames: the table of a country and its names by language. The layout is
//! described in <https://download.geonames.org/export/dump/readme.txt>.

use crate::shapefile::{ShapeError, unzip};
use geocore::Coord;
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub id: u64,
    pub name: String,
    pub at: Coord,
    /// One letter: P settlements, H water, T relief, S structures…
    pub class: char,
    pub code: String,
    pub population: u64,
    pub elevation: Option<i32>,
    /// Best name for `kk`, `ru`, `en`.
    pub names: Vec<(&'static str, String)>,
    pub wikidata: Option<String>,
}

fn text(archive: &[u8], code: &str) -> Result<String, ShapeError> {
    // The archive of names has the name of the table too, next to a readme.
    let raw = unzip(archive, &format!("{code}.txt"))?;
    String::from_utf8(raw).map_err(|_| ShapeError::Broken("text encoding"))
}

/// Reads the archives of the country `code` (`KZ`). Rows without a number,
/// name or valid position are counted, not returned.
pub fn read(
    table: &[u8],
    names: Option<&[u8]>,
    code: &str,
) -> Result<(Vec<Place>, u64), ShapeError> {
    let (mut known, mut wikidata) = match names {
        Some(n) => alternates(&text(n, code)?),
        None => Default::default(),
    };
    let (mut out, mut bad) = (Vec::new(), 0);
    for line in text(table, code)?.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() != 19 {
            return Err(ShapeError::Broken("table of GeoNames"));
        }
        let place = || {
            let (lat, lon): (f64, f64) = (f[4].parse().ok()?, f[5].parse().ok()?);
            let ok = lat.abs() <= 90.0 && lon.abs() <= 180.0 && !f[1].trim().is_empty();
            ok.then_some(Place {
                id: f[0].parse().ok()?,
                name: f[1].trim().to_owned(),
                at: Coord::from_degrees(lon, lat),
                class: f[6].chars().next()?,
                code: f[7].to_owned(),
                population: f[14].parse().unwrap_or(0),
                elevation: f[15].parse().ok(),
                names: Vec::new(),
                wikidata: None,
            })
        };
        match place() {
            Some(mut p) => {
                p.names = known.remove(&p.id).unwrap_or_default();
                p.wikidata = wikidata.remove(&p.id);
                out.push(p);
            }
            None => bad += 1,
        }
    }
    Ok((out, bad))
}

type Names = HashMap<u64, Vec<(&'static str, String)>>;

fn alternates(text: &str) -> (Names, HashMap<u64, String>) {
    let (mut names, mut wikidata) = (HashMap::new(), HashMap::new());
    // Preferred names win, then the first one.
    let mut best: HashMap<(u64, &'static str), (bool, String)> = HashMap::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let flag = |i: usize| f.get(i) == Some(&"1");
        let (Some(id), Some(lang), Some(name)) = (
            f.get(1).and_then(|v| v.parse().ok()),
            f.get(2),
            f.get(3).map(|n| n.trim()).filter(|n| !n.is_empty()),
        ) else {
            continue;
        };
        let lang = match *lang {
            "wkdt" => {
                wikidata.entry(id).or_insert_with(|| name.to_owned());
                continue;
            }
            "kk" => "kk",
            "ru" => "ru",
            "en" => "en",
            _ => continue,
        };
        // Colloquial and historic names are not what the map should say.
        if flag(6) || flag(7) {
            continue;
        }
        let preferred = flag(4);
        let e = best.entry((id, lang)).or_insert((preferred, name.into()));
        if preferred && !e.0 {
            *e = (true, name.into());
        }
    }
    for ((id, lang), (_, name)) in best {
        let list: &mut Vec<_> = names.entry(id).or_default();
        list.push((lang, name));
        list.sort_unstable();
    }
    (names, wikidata)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ZIP archive with one stored member.
    fn zip(name: &str, body: &str) -> Vec<u8> {
        let mut crc = flate2::Crc::new();
        crc.update(body.as_bytes());
        let (n, sum) = (body.len() as u32, crc.sum());
        let mut common = vec![20, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        for v in [sum, n, n] {
            common.extend(v.to_le_bytes());
        }
        common.extend((name.len() as u16).to_le_bytes());
        common.extend([0, 0]);
        let mut out = b"PK\x03\x04".to_vec();
        out.extend(&common);
        out.extend(name.as_bytes());
        out.extend(body.as_bytes());
        let at = out.len() as u32;
        out.extend(b"PK\x01\x02\x14\x00");
        out.extend(&common);
        out.extend([0; 14]);
        out.extend(name.as_bytes());
        let size = out.len() as u32 - at;
        out.extend(b"PK\x05\x06\0\0\0\0\x01\0\x01\0");
        out.extend(size.to_le_bytes());
        out.extend(at.to_le_bytes());
        out.extend([0, 0]);
        out
    }

    const TABLE: &str = "1526384\tAlmaty\tAlmaty\t\t43.25\t76.91667\tP\tPPLA\tKZ\t\t02\t\t\t\t1977011\t787\t791\tAsia/Almaty\t2023-01-01\n\
        5\tNowhere\tNowhere\t\t143.25\t76.9\tP\tPPL\tKZ\t\t02\t\t\t\t0\t\t0\tAsia/Almaty\t2023-01-01\n";
    const NAMES: &str = "1\t1526384\tru\tАлма-Ата\t\t\t\t1\t\t\n\
        2\t1526384\tru\tГород Алматы\t\t\t\t\t\t\n\
        3\t1526384\tru\tАлматы\t1\t\t\t\t\t\n\
        4\t1526384\tkk\tАлматы\t\t\t\t\t\t\n\
        5\t1526384\tlink\thttps://example.org\t\t\t\t\t\t\n\
        6\t1526384\twkdt\tQ35493\t\t\t\t\t\t\n";

    #[test]
    fn joins_the_table_with_the_names() {
        let (table, names) = (zip("KZ.txt", TABLE), zip("KZ.txt", NAMES));
        let (list, bad) = read(&table, Some(&names), "KZ").unwrap();
        assert_eq!((list.len(), bad), (1, 1));
        let a = &list[0];
        assert_eq!((a.id, a.population, a.class), (1_526_384, 1_977_011, 'P'));
        let want = [("kk", "Алматы"), ("ru", "Алматы")].map(|(l, n)| (l, n.to_owned()));
        assert_eq!(a.names, want);
        assert_eq!(a.wikidata.as_deref(), Some("Q35493"));
        assert_eq!(read(&table, None, "KZ").unwrap().0.len(), 1);
    }

    #[test]
    fn damage_is_an_error() {
        let table = zip("KZ.txt", TABLE);
        // The last two bytes are the length of the comment.
        for i in 0..table.len() - 2 {
            assert!(read(&table[..i], None, "KZ").is_err());
        }
        assert!(read(&table, None, "UZ").is_err());
        assert!(read(&zip("KZ.txt", "one\ttwo\n"), None, "KZ").is_err());
    }
}
