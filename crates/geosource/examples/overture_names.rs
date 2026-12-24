//! `overture_names CITIES.zip OUT.tsv`: Kazakh names of the cities of Natural
//! Earth (`ne_10m_populated_places.zip`) from the divisions of Overture Maps,
//! joined by the id of Wikidata. Transfers about 90 MB. The names are those of
//! OpenStreetMap, so the table is under the ODbL.
use geosource::overture::fetch;
use geosource::shapefile::{Table, unzip};
use parquet::record::{Field, Row};
use std::collections::BTreeMap;

fn get<'a>(row: &'a Row, name: &str) -> Option<&'a Field> {
    row.get_column_iter().find(|c| c.0 == name).map(|c| c.1)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().collect();
    let table = Table::parse(&unzip(&std::fs::read(&a[1])?, ".dbf")?)?;
    let ids = (0..table.len()).filter_map(|i| table.get(i, "wikidataid"));
    let mut names: BTreeMap<String, BTreeMap<String, u32>> =
        ids.map(|id| (id, BTreeMap::new())).collect();
    let client = geosource::fetch::Client::default();
    let release = fetch::latest(&client)?;
    let columns = ["names", "wikidata"];
    let kind = ("divisions", "division");
    let bytes = fetch::scan(&client, &release, kind, &columns, 100_000_000, &mut |row| {
        let (Some(Field::Str(id)), Some(Field::Group(n))) =
            (get(row, "wikidata"), get(row, "names"))
        else {
            return;
        };
        let (Some(own), Some(Field::MapInternal(all))) = (names.get_mut(id), get(n, "common"))
        else {
            return;
        };
        for (k, v) in all.entries() {
            if let (Field::Str(k), Field::Str(v)) = (k, v)
                && k == "kk"
            {
                *own.entry(v.trim().to_owned()).or_default() += 1;
            }
        }
    })?;
    // Two divisions of one id, a city and its district, may disagree: then
    // nobody knows which of them is the name.
    let letter = |c: char| ('\u{400}'..='\u{52f}').contains(&c) || "’ .-–".contains(c);
    let one = |(id, n): (String, BTreeMap<String, u32>)| {
        let n: Vec<String> = n.into_keys().collect();
        let district = |n: &String| n.ends_with(" ауданы") || n.ends_with(" облысы");
        let good = n.len() == 1 && n[0].chars().all(letter) && !district(&n[0]);
        good.then(|| format!("{id}\t{}\n", n[0]))
    };
    let all = names.len();
    let lines: Vec<String> = names.into_iter().filter_map(one).collect();
    println!("{release}: {bytes} bytes, {} of {all} cities", lines.len());
    std::fs::write(&a[2], lines.concat())?;
    Ok(())
}
