//! `overture_rights FILE.parquet…`: how many records of Overture Maps each
//! supplier gave, under which license and for which country.
use geosource::overture;
use std::collections::BTreeMap;
use std::sync::Mutex;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    for path in std::env::args().skip(1) {
        let all: Mutex<BTreeMap<[String; 4], u64>> = Mutex::default();
        let (kind, bad) = overture::read(path.as_ref(), &|items| {
            let mut all = all.lock().expect("no panics");
            for i in items {
                let whole = i.sources.iter().find(|s| s.property.is_empty());
                let own = |v: Option<&String>| v.map_or("—".into(), String::clone);
                let country = i.address.as_ref().and_then(|a| a.country.as_ref());
                let key = [
                    own(whole.map(|s| &s.dataset)),
                    own(whole.and_then(|s| s.license.as_ref())),
                    own(country),
                    if i.street.is_some() { "street" } else { "" }.into(),
                ];
                *all.entry(key).or_default() += 1;
            }
        })?;
        println!("{path}: {}, {bad} unreadable", kind.name());
        for (k, n) in all.into_inner()? {
            println!("{n:>9}  {}", k.join(" | "));
        }
    }
    Ok(())
}
