//! Every source in one form: a feature file with our classes and attributes.
//! It is kept, so an unchanged source is not read twice.

use crate::category::{self, Meaning};
use crate::{Counts, Input, Kind, address, store};
use anyhow::{Context, Result, bail, ensure};
use geobuild::Progress;
use geocore::{Attrs, Class, Coord, Feature, FeatureId, Geometry, Polygon, SourceKind};
use geosource::registry::{self, Region, Source};
use geosource::{geonames, openaddresses, overture, wikidata};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Raise it when the rules below change: kept files are made again.
const RULES: u32 = 4;

/// Id of an object of another source: `Other`, four bits of the source, 58
/// bits of BLAKE3 of its id there. Equal ids are looked for in every build.
pub fn feature_id(source: &Source, id: &str) -> FeatureId {
    let hash = blake3::hash(id.as_bytes());
    let bits = u64::from_le_bytes(hash.as_bytes()[..8].try_into().expect("8 bytes")) >> 6;
    FeatureId::new(SourceKind::Other, u64::from(source.namespace) << 58 | bits)
}

struct Sink<'a> {
    source: &'static Source,
    out: &'a geobuild::extsort::Sorter,
    counts: Mutex<BTreeMap<Kind, Counts>>,
}

impl Sink<'_> {
    /// Stores what `convert` makes of the items; an error is the reason why
    /// an item is not used.
    fn put<T>(
        &self,
        items: Vec<T>,
        kind: impl Fn(&T) -> Kind,
        convert: impl Fn(T) -> Result<(String, Class, Geometry, Attrs), &'static str>,
    ) -> Result<()> {
        let mut counts: BTreeMap<Kind, Counts> = BTreeMap::new();
        self.out.with(|w| {
            for item in items {
                let n = counts.entry(kind(&item)).or_default();
                n.read += 1;
                match convert(item) {
                    Ok((id, class, geometry, mut attrs)) => {
                        attrs.set("source", self.source.id);
                        attrs.set("source:id", id.as_str());
                        let id = feature_id(self.source, &id);
                        store::push(
                            w,
                            &Feature {
                                id,
                                class,
                                geometry,
                                attrs,
                            },
                        );
                    }
                    Err(why) => n.drop(why),
                }
            }
        })?;
        let mut all = self.counts.lock().expect("no panics");
        for (k, c) in counts {
            all.entry(k).or_default().add(&c);
        }
        Ok(())
    }

    fn unreadable(&self, kind: Kind, n: u64) {
        if n > 0 {
            let mut all = self.counts.lock().expect("no panics");
            let c = all.entry(kind).or_default();
            c.read += n;
            *c.dropped.entry("unreadable".into()).or_default() += n;
        }
    }
}

/// Opens every file as a file of the source; nothing is kept.
pub fn check(source: &Source, region: &Region, files: &[PathBuf]) -> Result<()> {
    for f in files {
        let name = f.display();
        match source.id {
            "overture" => drop(overture::kind(f).with_context(|| format!("{name}"))?),
            "openaddresses" => {
                let mut n = 0u64;
                openaddresses::read(f, |_| n += 1).with_context(|| format!("{name}"))?;
                ensure!(n > 0, "{name}: no addresses");
            }
            "wikidata" => {
                let (list, _) = wikidata::read(f).with_context(|| format!("{name}"))?;
                ensure!(!list.is_empty(), "{name}: no names");
            }
            "geonames" => {
                let code = region.country.and_then(registry::iso2);
                let code = code.context("GeoNames comes by countries")?;
                let names = [format!("{code}.zip"), format!("{code}-names.zip")];
                let own = f.file_name().and_then(|n| n.to_str()).unwrap_or("");
                ensure!(
                    names.iter().any(|n| n == own),
                    "{name}: expected {code}.zip or {code}-names.zip (alternatenames/{code}.zip renamed)"
                );
                let zip = std::fs::read(f)?;
                geosource::shapefile::unzip(&zip, &format!("{code}.txt"))
                    .with_context(|| format!("{name}"))?;
            }
            other => bail!("{other} is not merged with the map"),
        }
    }
    Ok(())
}

/// The normalised file of one version of a source: `cache/<source>/<region>/
/// <version>.jgf` in `data`. Made only if the one there is of other files.
/// `dir` holds the files of the source with their record.
pub fn normalise(
    data: &Path,
    source: &'static Source,
    region: &Region,
    version: &str,
    dir: &Path,
    progress: Progress,
) -> Result<Input> {
    let license = geosource::fetch::recorded_license(dir)
        .with_context(|| format!("{}: no record of the license", dir.display()))?;
    let terms = if source.license == registry::PER_FILE {
        let t = registry::terms(&license);
        let t = t.with_context(|| format!("license {license:?} is not one we accept"))?;
        t.mergeable
    } else {
        source.mergeable
    };
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.is_file())
        .filter(|p| {
            !p.file_name()
                .is_some_and(|n| n.as_encoded_bytes()[0] == b'.')
        })
        .filter(|p| {
            p.extension().is_none_or(|e| e != "json") && p.extension().is_none_or(|e| e != "part")
        })
        .collect();
    files.sort();
    let record = std::fs::read(dir.join("source.json"))?;
    let record: serde_json::Value = serde_json::from_slice(&record)?;
    let key = format!(
        "{RULES}:{}:{}",
        region.id,
        blake3::hash(record["files"].to_string().as_bytes())
    );
    let out = data
        .join("cache")
        .join(source.id)
        .join(region.id)
        .join(format!("{version}.jgf"));
    let input = |kinds| Input {
        source,
        version: version.to_owned(),
        license: license.clone(),
        mergeable: terms,
        path: out.clone(),
        kinds,
    };
    if let Some(meta) = store::meta(&out)
        && meta["key"] == key.as_str()
        && let Ok(kinds) = serde_json::from_value(meta["kinds"].clone())
    {
        return Ok(input(kinds));
    }
    progress(source.name, 0.0);
    let parent = out.parent().context("no parent directory")?;
    std::fs::create_dir_all(parent)?;
    let sorter = store::sorter(parent)?;
    let sink = Sink {
        source,
        out: &sorter,
        counts: Mutex::default(),
    };
    match source.id {
        "overture" => read_overture(&files, region, &sink, progress)?,
        "openaddresses" => read_openaddresses(&files, &sink)?,
        "geonames" => read_geonames(dir, region, &sink)?,
        "wikidata" => read_wikidata(&files, &sink)?,
        other => bail!("{other} is not merged with the map"),
    }
    let kinds = sink.counts.into_inner().expect("no panics");
    let mut own = geobuild::manifest::SourceRecord::new(source, version, None);
    own.license.clone_from(&license);
    let meta = serde_json::json!({
        "id": region.id, "version": version, "sources": [own], "notice": source.notice,
        "key": key, "kinds": &kinds,
    });
    store::write(sorter, &out, &meta.to_string(), &|_| {})?;
    Ok(input(kinds))
}

// ---------------------------------------------------------------- Overture --

fn read_overture(
    files: &[PathBuf],
    region: &Region,
    sink: &Sink,
    progress: Progress,
) -> Result<()> {
    let country = region.country.and_then(registry::iso2);
    for (i, f) in files.iter().enumerate() {
        progress("Overture Maps", i as f32 / files.len() as f32);
        let failed = Mutex::new(None);
        let kind = overture::kind(f).with_context(|| format!("{}", f.display()))?;
        let ours = match kind {
            overture::Kind::Place => Kind::Place,
            overture::Kind::Address => Kind::Address,
            overture::Kind::Building => Kind::Building,
        };
        let (_, bad) = overture::read(f, &|items| {
            let r = sink.put(items, |_| ours, |i| overture_item(kind, i, country));
            if let Err(e) = r {
                failed.lock().expect("no panics").get_or_insert(e);
            }
        })
        .with_context(|| format!("{}", f.display()))?;
        if let Some(e) = failed.into_inner().expect("no panics") {
            return Err(e);
        }
        sink.unreadable(ours, bad);
    }
    Ok(())
}

/// `Err` when the record may not or need not be merged.
fn rights(sources: &[overture::Origin]) -> Result<(), &'static str> {
    // The record as a whole has an empty property. Our own copy of OSM is
    // newer and complete.
    let osm = |s: &overture::Origin| s.dataset.eq_ignore_ascii_case("openstreetmap");
    if sources.iter().any(|s| s.property.is_empty() && osm(s)) {
        return Err("from_osm");
    }
    if sources.is_empty() {
        return Err("no_license");
    }
    for s in sources {
        match s.license.as_deref().map(registry::terms) {
            Some(Some(t)) if t.mergeable => {}
            Some(Some(_)) => return Err("license_not_mergeable"),
            _ => return Err("no_license"),
        }
    }
    Ok(())
}

fn overture_item(
    kind: overture::Kind,
    i: overture::Item,
    country: Option<&str>,
) -> Result<(String, Class, Geometry, Attrs), &'static str> {
    // Groups of rows hold neighbours: what is not ours to begin with must not
    // be counted as lost for its license.
    let own = i.address.as_ref().and_then(|a| a.country.as_deref());
    if country.is_some() && own.is_some() && own != country {
        return Err("other_country");
    }
    rights(&i.sources)?;
    let mut a = Attrs::default();
    if let Some(s) = i.sources.iter().find(|s| s.property.is_empty()) {
        a.set("source:dataset", s.dataset.as_str());
    }
    match kind {
        overture::Kind::Place => place(i, a),
        overture::Kind::Building => building(i, a),
        overture::Kind::Address => {
            let Geometry::Points(p) = &i.geometry else {
                return Err("bad_geometry");
            };
            let at = p[0];
            let number = i.number.as_deref().ok_or("no_number")?;
            let street = i.street.as_deref().ok_or("no_street")?;
            address::put(&mut a, street, number)?;
            for (k, v) in [
                ("addr:unit", &i.unit),
                ("addr:postcode", &i.postcode),
                ("addr:city", &i.city),
            ] {
                if let Some(v) = v {
                    a.set(k, v.as_str());
                }
            }
            a.set("kind", "addr=point");
            Ok((i.id, Class::HOUSE_NUMBER, Geometry::Points(vec![at]), a))
        }
    }
}

const MAX_NAME: usize = 200;

/// A name worth showing: with letters, not an address of a page.
fn good_name(n: &str) -> bool {
    n.len() <= MAX_NAME
        && n.chars().filter(|c| c.is_alphabetic()).count() >= 2
        && !n.contains("://")
        && !n.contains('\u{fffd}')
        && !n.chars().any(char::is_control)
}

/// «"Магазин "Заря""» without the quotes around all of it.
fn unquote(n: &str) -> &str {
    let inner = n.strip_prefix('"').and_then(|n| n.strip_suffix('"'));
    // `"A" and "B"` has no such quotes.
    let whole = |i: &&str| i.matches('"').count().is_multiple_of(2) && !i.ends_with(' ');
    match inner.filter(whole) {
        Some(i) if i.find('"') == i.rfind('"') || i.ends_with('"') || i.starts_with('"') => i,
        _ => n,
    }
}

fn place(
    i: overture::Item,
    mut a: Attrs,
) -> Result<(String, Class, Geometry, Attrs), &'static str> {
    let Geometry::Points(p) = &i.geometry else {
        return Err("bad_geometry");
    };
    let at = p[0];
    if matches!(
        i.operating_status.as_deref(),
        Some("permanently_closed" | "temporarily_closed")
    ) {
        return Err("closed");
    }
    let name = i.name.filter(|n| good_name(n)).ok_or("no_name")?;
    a.set("name", unquote(&name));
    for (lang, n) in i.names.iter().filter(|(_, n)| good_name(n)) {
        if matches!(lang.as_str(), "kk" | "ru" | "en") {
            a.set(&format!("name:{lang}"), n.as_str());
        }
    }
    let class = match category::overture(&i.categories, i.basic_category.as_deref()) {
        Meaning::Is(class, kind) => {
            a.set("kind", kind);
            class
        }
        Meaning::NotAPlace => return Err("not_a_place"),
        Meaning::Unknown => Class::POI_OTHER,
    };
    if let Some(c) = i.categories.last().or(i.basic_category.as_ref()) {
        a.set("source:category", c.as_str());
    }
    if let Some(c) = i.confidence {
        a.set("source:confidence", format!("{:.2}", c.clamp(0.0, 1.0)));
    }
    let phones: Vec<&str> = i
        .phones
        .iter()
        .map(String::as_str)
        .filter(|p| p.len() <= 30 && p.bytes().filter(u8::is_ascii_digit).count() >= 6)
        .take(3)
        .collect();
    if !phones.is_empty() {
        a.set("phone", phones.join("; "));
    }
    // Only web pages: the value becomes a link.
    let page = |w: &&String| {
        (w.starts_with("https://") || w.starts_with("http://"))
            && w.len() <= 300
            && !w.contains(char::is_whitespace)
    };
    if let Some(w) = i.websites.iter().find(page) {
        a.set("website", w.as_str());
    }
    if let Some(e) = i.emails.iter().find(|e| e.contains('@') && e.len() <= 100) {
        a.set("email", e.as_str());
    }
    if let Some(b) = i.brand.filter(|b| good_name(b)) {
        a.set("brand", b);
    }
    if let Some(d) = i.address {
        if let Some((street, number)) = d.freeform.as_deref().and_then(address::split) {
            // A bad address is no reason to lose the place.
            let _ = address::put(&mut a, &street, &number);
        }
        if let Some(c) = d.locality.filter(|c| good_name(c)) {
            a.set("addr:city", c);
        }
    }
    Ok((i.id, class, Geometry::Points(vec![at]), a))
}

/// Buildings outside of these sizes are mistakes of recognition.
const BUILDING_AREA: std::ops::RangeInclusive<f64> = 8.0..=200_000.0;

fn building(
    i: overture::Item,
    mut a: Attrs,
) -> Result<(String, Class, Geometry, Attrs), &'static str> {
    if i.underground {
        return Err("underground");
    }
    let Geometry::Polygons(p) = i.geometry else {
        return Err("bad_geometry");
    };
    let polygons = clean(p);
    let area: f64 = polygons
        .iter()
        .map(|p| geocore::geodesy::ring_area(&p.outer))
        .sum();
    if polygons.is_empty() {
        return Err("bad_geometry");
    }
    if !BUILDING_AREA.contains(&area) {
        return Err("implausible_size");
    }
    a.set("kind", "building=yes");
    if let Some(n) = i.name.filter(|n| good_name(n)) {
        a.set("name", n);
    }
    if let Some(h) = i.height.filter(|h| (1.0..=1000.0).contains(h)) {
        a.set("height", format!("{h:.1}"));
    }
    if let Some(f) = i.floors.filter(|f| (1..=200).contains(f)) {
        a.set("building:levels", f.to_string());
    }
    Ok((i.id, Class::BUILDING, Geometry::Polygons(polygons), a))
}

/// Simple rings in the orientation of our files: self-touching outlines are
/// cut, holes follow from the geometry.
pub fn clean(polygons: Vec<Polygon>) -> Vec<Polygon> {
    let mut loops = Vec::new();
    for p in polygons {
        for mut ring in std::iter::once(p.outer).chain(p.holes) {
            ring.dedup();
            if ring.len() > 1 && ring.first() == ring.last() {
                ring.pop();
            }
            if ring.len() >= 3 {
                geobuild::rings::simple_loops(&ring, &mut loops);
            }
        }
    }
    geobuild::rings::nest(loops)
}

// ----------------------------------------------------------- OpenAddresses --

fn read_openaddresses(files: &[PathBuf], sink: &Sink) -> Result<()> {
    let one = |a: openaddresses::Address| {
        let mut out = Attrs::default();
        if a.street.is_empty() {
            return Err("no_street");
        }
        address::put(&mut out, &a.street, &a.number)?;
        for (k, v) in [
            ("addr:unit", &a.unit),
            (
                "addr:city",
                if a.city.is_empty() {
                    &a.district
                } else {
                    &a.city
                },
            ),
            ("addr:postcode", &a.postcode),
        ] {
            if !v.is_empty() {
                out.set(k, v.as_str());
            }
        }
        out.set("kind", "addr=point");
        // The hash covers the content, not the position.
        let id = format!("{}:{},{}", a.id, a.at.lon, a.at.lat);
        let id = if a.id.is_empty() {
            format!("{}|{}|{}{id}", a.street, a.number, a.unit)
        } else {
            id
        };
        Ok((id, Class::HOUSE_NUMBER, Geometry::Points(vec![a.at]), out))
    };
    for f in files {
        let mut batch = Vec::new();
        let mut failed = None;
        let mut flush = |b: &mut Vec<_>| {
            if let Err(e) = sink.put(std::mem::take(b), |_| Kind::Address, one) {
                failed.get_or_insert(e);
            }
        };
        let bad = openaddresses::read(f, |a| {
            batch.push(a);
            if batch.len() == 10_000 {
                flush(&mut batch);
            }
        })
        .with_context(|| format!("{}", f.display()))?;
        flush(&mut batch);
        if let Some(e) = failed {
            return Err(e);
        }
        sink.unreadable(Kind::Address, bad);
    }
    Ok(())
}

// ---------------------------------------------------------------- GeoNames --

fn read_geonames(dir: &Path, region: &Region, sink: &Sink) -> Result<()> {
    let code = region.country.and_then(registry::iso2);
    let code = code.context("GeoNames comes by countries")?;
    let table = std::fs::read(dir.join(format!("{code}.zip")))?;
    let names = std::fs::read(dir.join(format!("{code}-names.zip"))).ok();
    let (list, bad) = geonames::read(&table, names.as_deref(), code)?;
    sink.unreadable(Kind::Place, bad);
    sink.put(
        list,
        |_| Kind::Place,
        |p| {
            let class = category::geonames(p.class, &p.code, p.population).ok_or("not_a_place")?;
            let mut a = Attrs::default();
            if !good_name(&p.name) {
                return Err("no_name");
            }
            a.set("name", p.name);
            for (lang, n) in p.names.iter().filter(|(_, n)| good_name(n)) {
                a.set(&format!("name:{lang}"), n.as_str());
            }
            if p.population > 0 {
                a.set("population", p.population.to_string());
            }
            if let Some(e) = p.elevation.filter(|_| class == Class::PEAK) {
                a.set("ele", e.to_string());
            }
            if let Some(w) = p.wikidata {
                a.set("wikidata", w);
            }
            a.set("kind", format!("geonames={}", p.code));
            Ok((p.id.to_string(), class, Geometry::Points(vec![p.at]), a))
        },
    )
}

// ---------------------------------------------------------------- Wikidata --

/// A label in the letters of its language: some are copies of the English
/// one, which nobody has looked at.
fn good_label(lang: &str, n: &str) -> bool {
    let cyrillic = |c: char| ('\u{400}'..='\u{52f}').contains(&c);
    good_name(n) && (lang == "en") != n.chars().any(cyrillic)
}

fn read_wikidata(files: &[PathBuf], sink: &Sink) -> Result<()> {
    for f in files {
        let (list, bad) = wikidata::read(f).with_context(|| format!("{}", f.display()))?;
        sink.unreadable(Kind::Name, bad);
        sink.put(
            list,
            |_| Kind::Name,
            |i| {
                let mut a = Attrs::default();
                for (lang, n) in ["kk", "ru", "en"].into_iter().zip(i.names) {
                    if let Some(n) = n.filter(|n| good_label(lang, n)) {
                        a.set(&format!("name:{lang}"), n);
                    }
                }
                if a.is_empty() {
                    return Err("no_name");
                }
                a.set("wikidata", i.id.as_str());
                Ok((i.id, Class::LOCALITY, Geometry::Points(vec![i.at]), a))
            },
        )?;
    }
    Ok(())
}

/// Where a feature stands.
pub(crate) fn position(f: &Feature) -> Option<Coord> {
    match &f.geometry {
        Geometry::Points(p) => p.first().copied(),
        Geometry::Lines(l) => l.first().and_then(|l| l.get(l.len() / 2)).copied(),
        Geometry::Polygons(p) => geobuild::rings::label_point(p),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn origin(dataset: &str, license: Option<&str>) -> overture::Origin {
        overture::Origin {
            property: String::new(),
            dataset: dataset.into(),
            license: license.map(Into::into),
        }
    }

    #[test]
    fn rights_are_checked_record_by_record() {
        let ok = origin("meta", Some("CDLA-Permissive-2.0"));
        assert_eq!(rights(std::slice::from_ref(&ok)), Ok(()));
        let osm = origin("OpenStreetMap", Some("ODbL-1.0"));
        assert_eq!(rights(&[osm]), Err("from_osm"));
        let google = origin("Google Open Buildings", Some("CC-BY-4.0"));
        assert_eq!(rights(&[ok.clone(), google]), Err("license_not_mergeable"));
        assert_eq!(rights(&[ok, origin("new", None)]), Err("no_license"));
        assert_eq!(rights(&[]), Err("no_license"));
    }

    #[test]
    fn ids_carry_the_source() {
        let a = feature_id(&registry::OVERTURE, "x");
        assert_eq!(a.kind(), SourceKind::Other);
        assert_eq!(a.source_id() >> 58, 1);
        assert_eq!(a, feature_id(&registry::OVERTURE, "x"));
        assert_ne!(a.0 << 6, feature_id(&registry::OVERTURE, "y").0 << 6);
        assert_eq!(feature_id(&registry::GEONAMES, "x").source_id() >> 58, 3);
    }

    #[test]
    fn outlines_are_repaired() {
        let c = Coord::new;
        let square = |a: i32, b: i32| vec![c(a, a), c(b, a), c(b, b), c(a, b)];
        // A bow tie joined in one point becomes two parts.
        let bow = vec![c(0, 0), c(5, 5), c(10, 0), c(10, 10), c(5, 5), c(0, 10)];
        let polygon = |outer| Polygon {
            outer,
            holes: vec![],
        };
        assert_eq!(clean(vec![polygon(bow)]).len(), 2);
        let with_hole = Polygon {
            outer: square(0, 100),
            holes: vec![square(40, 60)],
        };
        let out = clean(vec![with_hole]);
        assert_eq!((out.len(), out[0].holes.len()), (1, 1));
        assert!(clean(vec![polygon(vec![c(0, 0), c(1, 1), c(0, 0)])]).is_empty());
    }

    fn item() -> overture::Item {
        overture::Item {
            id: "x".into(),
            geometry: Geometry::Points(vec![Coord::from_degrees(76.9, 43.2)]),
            sources: vec![origin("meta", Some("CDLA-Permissive-2.0"))],
            name: Some("Ramstore".into()),
            names: vec![("ru".into(), "Рамстор".into()), ("fr".into(), "Ram".into())],
            confidence: Some(0.876),
            categories: vec!["shopping".into(), "grocery_store".into()],
            basic_category: None,
            brand: None,
            websites: vec!["javascript:alert(1)".into(), "https://ramstore.kz".into()],
            phones: vec!["+77271112233".into(), "—".into()],
            emails: vec![],
            address: Some(overture::PostalAddress {
                freeform: Some("ул. Фурманова, 226".into()),
                locality: Some("Алматы".into()),
                country: Some("KZ".into()),
                ..Default::default()
            }),
            operating_status: None,
            street: None,
            number: None,
            unit: None,
            postcode: None,
            city: None,
            height: None,
            min_height: None,
            floors: None,
            class: None,
            underground: false,
        }
    }

    #[test]
    fn places_of_overture_become_ours() {
        let make = |i| overture_item(overture::Kind::Place, i, Some("KZ"));
        let (id, class, _, a) = make(item()).unwrap();
        assert_eq!((id.as_str(), class), ("x", Class::SUPERMARKET));
        for (k, v) in [
            ("name", "Ramstore"),
            ("name:ru", "Рамстор"),
            ("kind", "shop=supermarket"),
            ("website", "https://ramstore.kz"),
            ("phone", "+77271112233"),
            ("addr:street", "ул. Фурманова"),
            ("addr:housenumber", "226"),
            ("source:confidence", "0.88"),
            ("source:dataset", "meta"),
        ] {
            assert_eq!(a.get(k), Some(v), "{k}");
        }
        assert_eq!(a.get("name:fr"), None);

        type Edit = fn(&mut overture::Item);
        let bad: [(Edit, &str); 5] = [
            (
                |i| i.operating_status = Some("permanently_closed".into()),
                "closed",
            ),
            (
                |i| i.address.as_mut().unwrap().country = Some("IN".into()),
                "other_country",
            ),
            (|i| i.name = Some("!!".into()), "no_name"),
            (
                |i| i.categories = vec!["geographic_entities".into()],
                "not_a_place",
            ),
            (
                |i| i.sources[0].dataset = "OpenStreetMap".into(),
                "from_osm",
            ),
        ];
        for (edit, why) in bad {
            let mut i = item();
            edit(&mut i);
            assert_eq!(make(i).unwrap_err(), why);
        }
    }

    #[test]
    fn addresses_abroad_are_not_a_matter_of_license() {
        // The kinds of records in the group of rows of 2026-12-16.0 that
        // touches Kazakhstan.
        let mut i = item();
        i.sources = vec![origin("lv/countrywide", Some("CC-BY-4.0"))];
        (i.street, i.number) = (Some("Brīvības iela".into()), Some("1".into()));
        i.address = Some(overture::PostalAddress {
            country: Some("LV".into()),
            ..Default::default()
        });
        let make = |i: &overture::Item, own| overture_item(overture::Kind::Address, i.clone(), own);
        assert_eq!(make(&i, Some("KZ")).unwrap_err(), "other_country");
        assert_eq!(make(&i, Some("LV")).unwrap_err(), "license_not_mergeable");
        i.sources[0].license = Some("CC0-1.0".into());
        assert_eq!(make(&i, Some("LV")).unwrap().1, Class::HOUSE_NUMBER);
    }

    #[test]
    fn labels_in_the_wrong_letters_are_not_names() {
        let data = tempfile::tempdir().unwrap();
        let region = registry::region("kazakhstan").unwrap();
        let source = &registry::WIKIDATA;
        let csv = data.path().join("names.csv");
        let text = "item,coord,kk,ru,en\n\
            http://www.wikidata.org/entity/Q1,Point(76.9 43.2),Almaty,Алма-Ата,Almaty\n\
            http://www.wikidata.org/entity/Q2,Point(76.9 43.2),Almaty,,\n";
        std::fs::write(&csv, text).unwrap();
        let files = std::slice::from_ref(&csv);
        check(source, region, files).unwrap();
        let dir = geosource::fetch::import(data.path(), source, region.id, "1", "CC0-1.0", files)
            .unwrap();
        let i = normalise(data.path(), source, region, "1", &dir, &|_, _| {}).unwrap();
        let n = &i.kinds[&Kind::Name];
        assert_eq!((n.read, n.dropped.get("no_name")), (2, Some(&1)));
        let list = store::blocks(&i.path, Ok).unwrap().concat();
        assert_eq!(list[0].attrs.get("name:kk"), None);
        assert_eq!(list[0].attrs.get("name:ru"), Some("Алма-Ата"));
        assert_eq!(list[0].attrs.get("name:en"), Some("Almaty"));
    }

    #[test]
    fn quotes_around_the_whole_name() {
        assert_eq!(unquote("\"Магазин \"Заря\"\""), "Магазин \"Заря\"");
        assert_eq!(unquote("\"Заря\""), "Заря");
        for same in ["\"A\" и \"B\"", "Кафе \"A\"", "\"", ""] {
            assert_eq!(unquote(same), same);
        }
    }

    #[test]
    fn a_file_brought_by_hand_is_normalised_once() {
        let data = tempfile::tempdir().unwrap();
        let region = registry::region("kazakhstan").unwrap();
        let source = &registry::OPENADDRESSES;
        let csv = data.path().join("kz.csv");
        let put = |text: &str| std::fs::write(&csv, text).unwrap();
        let import = |license: &str| {
            let files = std::slice::from_ref(&csv);
            geosource::fetch::import(data.path(), source, region.id, "1", license, files).unwrap()
        };
        let run = |dir: &Path| normalise(data.path(), source, region, "1", dir, &|_, _| {});
        put(
            "LON,LAT,NUMBER,STREET,UNIT,CITY,DISTRICT,REGION,POSTCODE,ID,HASH\n\
             76.9,43.2,10,Абая,,Алматы,,,,,h1\n\
             76.9,43.3,б/н,Абая,,Алматы,,,,,h2\n\
             x,43.3,5,Абая,,Алматы,,,,,h3\n",
        );
        check(source, region, std::slice::from_ref(&csv)).unwrap();
        let dir = import("CC0-1.0");
        let i = run(&dir).unwrap();
        assert!(i.mergeable);
        let n = &i.kinds[&Kind::Address];
        assert_eq!((n.read, n.dropped.values().sum()), (3, 2), "{n:?}");
        let made = std::fs::metadata(&i.path).unwrap().modified().unwrap();
        // The same files: the kept one. Others: a new one.
        assert_eq!(run(&dir).unwrap().kinds, i.kinds);
        assert_eq!(
            std::fs::metadata(&i.path).unwrap().modified().unwrap(),
            made
        );
        put("LON,LAT,NUMBER,STREET\n76.9,43.2,11,Абая\n");
        let dir = import("CC-BY-4.0");
        let i = run(&dir).unwrap();
        assert_eq!(i.kinds[&Kind::Address].read, 1);
        assert!(!i.mergeable); // stays a layer of its own
        // A damaged kept file is made again.
        std::fs::write(&i.path, b"broken").unwrap();
        assert_eq!(run(&dir).unwrap().kinds, i.kinds);
        assert!(store::meta(&i.path).is_some());
        // Terms that nobody has read.
        assert!(run(&import("Proprietary")).is_err());
        put("no addresses here");
        assert!(check(source, region, std::slice::from_ref(&csv)).is_err());
    }
}
