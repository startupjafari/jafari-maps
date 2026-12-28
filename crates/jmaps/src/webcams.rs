//! Webcams of OpenStreetMap: objects with an address of a camera that its owner
//! shows to everybody (`contact:webcam`). Cameras of surveillance without such
//! an address are nobody's business and are not taken.

use anyhow::{Context, Result, ensure};
use clitext::{say, tr};
use dataengine::definition::Format;
use geosource::pbf::{PbfFile, Want};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Source in the Data Engine that shows them.
const SOURCE: &str = "osm-webcams";
const TAG: &str = "contact:webcam";
const NODES: Want = Want {
    nodes: true,
    ways: false,
    relations: false,
};

#[derive(clap::Args)]
pub struct Webcams {
    /// Directory with the extracts, `*.osm.pbf`, or one such file.
    pub from: PathBuf,
    /// File to write, GeoJSON. The Data Center takes it too.
    pub to: PathBuf,
    /// Put the layer into the server that keeps its files in this directory and
    /// is stopped now.
    #[arg(long, value_name = "DIR")]
    pub state_dir: Option<PathBuf>,
}

type Tags<'a> = HashMap<&'a str, &'a str>;

/// The first address of a page or a picture in the tag.
fn address(all: &str) -> Option<String> {
    let one = all.split([';', ' ']).map(str::trim).find(|u| {
        let rest = u
            .strip_prefix("https://")
            .or_else(|| u.strip_prefix("http://"));
        // A name and a password in an address were not meant for everybody.
        rest.is_some_and(|r| r.contains('.') && !r.split('/').next().unwrap_or("").contains('@'))
    })?;
    // Meters of wind that somebody has marked as cameras, hundreds of them.
    let meter = one.contains("://pioupiou.com/") || one.contains(".pioupiou.com/");
    (one.len() <= 1000 && !meter).then(|| one.to_owned())
}

fn kind(tags: &Tags) -> &'static str {
    let is = |k: &str, v: &str| tags.get(k) == Some(&v);
    if tags
        .keys()
        .any(|k| k.starts_with("monitoring:water") || *k == "monitoring:flow_rate")
        || tags.contains_key("waterway")
    {
        "water"
    } else if is("surveillance:zone", "traffic") || is("surveillance", "traffic") {
        "road"
    } else {
        "place"
    }
}

fn props<'a>(id: String, tags: impl Iterator<Item = (&'a str, &'a str)>) -> Option<Value> {
    let tags: Tags = tags.collect();
    let url = address(tags.get(TAG)?)?;
    if matches!(tags.get("access"), Some(&("private" | "no"))) {
        return None;
    }
    let mut out = json!({ "id": id, "page": url, "kind": kind(&tags) });
    for (key, tag) in [
        ("name", "name"),
        ("name_kk", "name:kk"),
        ("name_ru", "name:ru"),
        ("name_en", "name:en"),
        ("operator", "operator"),
    ] {
        if let Some(v) = tags.get(tag).filter(|v| !v.trim().is_empty()) {
            out[key] = json!(v.trim());
        }
    }
    Some(out)
}

#[derive(Default)]
struct Found {
    /// Cameras with their places.
    done: Vec<(Value, [f64; 2])>,
    /// Outlines with the address of a camera: the place is that of a node.
    ways: Vec<(Value, i64)>,
}

fn read(path: &Path) -> Result<Found> {
    let pbf = PbfFile::open(path)?;
    let want = Want {
        ways: true,
        ..NODES
    };
    let mut all = pbf.map_reduce(
        want,
        Found::default,
        |mut f, b| {
            for n in &b.nodes {
                if let Some(p) = props(format!("n{}", n.id), b.node_tags(n).iter()) {
                    f.done.push((p, [n.coord.lon_deg(), n.coord.lat_deg()]));
                }
            }
            for w in &b.ways {
                let first = b.way_refs(w).first();
                let p = props(format!("w{}", w.id), b.way_tags(w).iter());
                f.ways.extend(p.zip(first.copied()));
            }
            f
        },
        |mut a, b| {
            a.done.extend(b.done);
            a.ways.extend(b.ways);
            a
        },
    )?;
    if !all.ways.is_empty() {
        let need: HashSet<i64> = all.ways.iter().map(|w| w.1).collect();
        let at: HashMap<i64, [f64; 2]> = pbf.map_reduce(
            NODES,
            HashMap::new,
            |mut m, b| {
                let mine = b.nodes.iter().filter(|n| need.contains(&n.id));
                m.extend(mine.map(|n| (n.id, [n.coord.lon_deg(), n.coord.lat_deg()])));
                m
            },
            |mut a, b| {
                a.extend(b);
                a
            },
        )?;
        let placed = |(p, n): (Value, i64)| at.get(&n).map(|at| (p, *at));
        all.done
            .extend(std::mem::take(&mut all.ways).into_iter().filter_map(placed));
    }
    Ok(all)
}

fn extracts(from: &Path) -> Result<Vec<PathBuf>> {
    if from.is_file() {
        return Ok(vec![from.to_owned()]);
    }
    let name = || from.display().to_string();
    let mut out: Vec<PathBuf> = std::fs::read_dir(from)
        .with_context(name)?
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.to_string_lossy().ends_with(".osm.pbf"))
        .collect();
    ensure!(
        !out.is_empty(),
        tr!(
            kk: "{} ішінде .osm.pbf файлдары жоқ", ru: "в {} нет файлов .osm.pbf",
            en: "no .osm.pbf files in {}", name())
    );
    out.sort();
    Ok(out)
}

pub fn run(o: &Webcams) -> Result<()> {
    let files = extracts(&o.from)?;
    // Neighbours share what is near their border.
    let mut all: BTreeMap<String, Value> = BTreeMap::new();
    for (i, f) in files.iter().enumerate() {
        let found = read(f).with_context(|| f.display().to_string())?;
        for (p, at) in found.done {
            let id = p["id"].as_str().unwrap_or_default().to_owned();
            let geometry = json!({ "type": "Point", "coordinates": at });
            let feature = json!({ "type": "Feature", "geometry": geometry, "properties": p });
            all.insert(id, feature);
        }
        let (n, of, sum) = (i + 1, files.len(), all.len());
        let name = f.file_name().unwrap_or_default().to_string_lossy();
        say!(
            kk: "{n}/{of} {name}: барлығы {sum} камера", ru: "{n}/{of} {name}: всего камер {sum}",
            en: "{n}/{of} {name}: {sum} cameras so far");
    }
    let sum = all.len();
    let features: Vec<Value> = all.into_values().collect();
    let part = o.to.with_extension("part");
    let json = json!({ "type": "FeatureCollection", "features": features });
    std::fs::write(&part, serde_json::to_vec(&json)?)?;
    std::fs::rename(&part, &o.to)?;
    let to = o.to.display();
    say!(kk: "{to}: {sum} камера", ru: "{to}: камер {sum}", en: "{to}: {sum} cameras");
    if let Some(dir) = &o.state_dir {
        install(dir, &o.to)?;
    }
    Ok(())
}

fn install(state: &Path, file: &Path) -> Result<()> {
    let engine = crate::package::State::at(state).engine()?;
    let run = engine.import_file(SOURCE, Format::Geojson, file)?;
    let why = run.error.unwrap_or_default();
    ensure!(
        run.version.is_some() && why.is_empty(),
        tr!(
            kk: "қабат орнатылмады: {why}", ru: "слой не установлен: {why}",
            en: "the layer was not installed: {why}")
    );
    say!(
        kk: "{SOURCE} қабаты орнатылды", ru: "слой {SOURCE} установлен",
        en: "the layer {SOURCE} is installed");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_cameras_shown_to_everybody() {
        let of = |tags: &[(&'static str, &'static str)]| {
            props("n1".into(), tags.iter().copied()).map(|p| (p["page"].clone(), p["kind"].clone()))
        };
        let cam = (
            "contact:webcam",
            "https://a.example/cam ; https://b.example/",
        );
        let (page, kind) = of(&[cam, ("surveillance:zone", "traffic")]).unwrap();
        assert_eq!(
            (page.as_str(), kind.as_str()),
            (Some("https://a.example/cam"), Some("road"))
        );
        assert_eq!(
            of(&[cam, ("monitoring:water_level", "yes")]).unwrap().1,
            "water"
        );
        assert_eq!(of(&[cam]).unwrap().1, "place");
        for none in [
            vec![
                ("man_made", "surveillance"),
                ("surveillance:type", "camera"),
            ],
            vec![cam, ("access", "private")],
            vec![("contact:webcam", "yes")],
            vec![("contact:webcam", "https://pioupiou.com/en/1")],
            vec![("contact:webcam", "rtsp://a.example/1")],
            vec![("contact:webcam", "http://admin:1234@a.example/")],
        ] {
            assert_eq!(of(&none), None, "{none:?}");
        }
    }

    #[test]
    fn a_stopped_server_takes_the_layer() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("webcams.geojson");
        let props = json!({ "id": "n1", "page": "https://a.example/cam", "kind": "place" });
        let geometry = json!({ "type": "Point", "coordinates": [76.9, 43.2] });
        let one = json!({ "type": "Feature", "geometry": geometry, "properties": props });
        let all = json!({ "type": "FeatureCollection", "features": [one] });
        std::fs::write(&file, all.to_string()).unwrap();
        install(dir.path(), &file).unwrap();
        let engine = crate::package::State::at(dir.path()).engine().unwrap();
        let o = engine.object(SOURCE, "n1").unwrap();
        assert_eq!(o.props["page"], "https://a.example/cam");
    }
}
