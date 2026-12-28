//! Landing sites and tracks: `missions.json`, see `docs/MOON.md`.
//!
//! Everything comes from the tables in `data/missions`, so the file needs no
//! network and no sources on disk. A place is taken from the list of LROC where
//! the spacecraft was found in images, else from a book of NASA; the file
//! always says which. Where no source with clear terms has a place, the
//! mission is only named in `missing_sites`.

use anyhow::{Context, Result, ensure};
use geocore::body::{Body, MOON};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

const LROC: &str = include_str!("../data/missions/lroc.tsv");
const NAVIGATION: &str = include_str!("../data/missions/lrv.tsv");
const SITES: &str = include_str!("../data/missions/sites.json");
const TRACKS: &str = include_str!("../data/missions/tracks.json");
const UNLOCATED: &str = include_str!("../data/missions/unlocated.json");
const SOURCES: &str = include_str!("../data/missions/sources.json");

type Point = (f64, f64);
type Texts = BTreeMap<String, String>;

/// A line of the list of LROC.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub id: &'static str,
    pub mission: &'static str,
    pub name: &'static str,
    pub place: Point,
    pub uncertainty_m: f64,
    pub method: &'static str,
    pub references: &'static str,
}

/// A place that a book gives.
#[derive(Debug, Deserialize)]
struct Place {
    source: String,
    position: Point,
}

#[derive(Debug, Deserialize)]
struct Site {
    id: String,
    names: Texts,
    /// Of the landing or the impact, UTC. The list of LROC has the day of the
    /// launch for some, so it is not used for days.
    date: String,
    kind: String,
    outcome: String,
    country: String,
    operator: String,
    #[serde(default)]
    crewed: bool,
    lroc: Option<String>,
    /// For those that are not in the list of LROC.
    place: Option<Place>,
    fact_sources: Vec<String>,
    note: Option<Texts>,
}

fn rows(table: &'static str) -> impl Iterator<Item = Vec<&'static str>> {
    table
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|l| l.split('\t').collect())
}

pub fn found() -> Result<Vec<Found>> {
    rows(LROC)
        .map(|c| {
            ensure!(c.len() == 9, "wrong line of LROC: {c:?}");
            Ok(Found {
                id: c[0],
                mission: c[1],
                name: c[2],
                place: (c[3].parse()?, c[4].parse()?),
                uncertainty_m: c[6].parse()?,
                method: c[7],
                references: c[8],
            })
        })
        .collect()
}

/// The way of an Apollo rover out of what its navigation showed: the bearing
/// to the Lunar Module and the range to it, from a known place of the module.
pub fn navigated(traverse: &str, zero: Point, body: &Body) -> Result<Vec<Point>> {
    let mut line: Vec<Point> = Vec::new();
    for c in rows(NAVIGATION).filter(|c| c[0] == traverse) {
        let (bearing, range): (f64, f64) = (c[2].parse()?, c[3].parse()?);
        let p = ahead(body, zero, bearing + 180.0, range);
        if line.last() != Some(&p) {
            line.push(p);
        }
    }
    ensure!(line.len() > 1, "no readouts of {traverse}");
    Ok(line)
}

/// The end of a great circle of `length` metres.
pub(crate) fn ahead(body: &Body, from: Point, bearing: f64, length: f64) -> Point {
    let (sd, cd) = (length / body.radius).sin_cos();
    let (sb, cb) = bearing.to_radians().sin_cos();
    let (sp, cp) = from.1.to_radians().sin_cos();
    let lat = (sp * cd + cp * sd * cb).asin();
    let lon = from.0.to_radians() + (sb * sd * cp).atan2(cd - sp * lat.sin());
    (lon.to_degrees(), lat.to_degrees())
}

fn t(kk: &str, ru: &str, en: &str) -> Value {
    json!({ "kk": kk, "ru": ru, "en": en })
}

/// Words for the codes in the file.
fn labels() -> Value {
    json!({
        "kind": {
            "lander": t("Қону аппараты", "Посадочный аппарат", "Lander"),
            "rover": t("Ай ровері", "Луноход", "Rover"),
            "orbiter": t("Орбиталық аппарат", "Орбитальный аппарат", "Orbiter"),
            "impact": t("Соқтығысу зонды", "Ударный зонд", "Impact probe"),
            "stage": t("Ракета немесе кеме сатысы", "Ступень ракеты или корабля", "Stage of a rocket or a ship"),
        },
        "outcome": {
            "landed": t("Сәтті қонды", "Успешная посадка", "Landed"),
            "sample_return": t("Қонды, топырағы Жерге жеткізілді", "Посадка, грунт доставлен на Землю", "Landed, soil returned to the Earth"),
            "tilted": t("Қонды, бірақ қисайып", "Посадка в наклонном положении", "Landed, not upright"),
            "damaged": t("Қонғанда зақымданды", "Повреждён при посадке", "Damaged at the landing"),
            "crashed": t("Қону сәтсіз, құлады", "Посадка не удалась, разбился", "Landing failed, crashed"),
            "contact_lost": t("Қонар алдында байланыс үзілді", "Связь потеряна перед посадкой", "Contact lost before the landing"),
            "planned_impact": t("Жоспарлы түсу", "Намеренное падение", "Planned impact"),
            "impact": t("Айға түсті", "Упал на Луну", "Fell on the Moon"),
        },
        "confidence": {
            "measured": t("Суретте табылған, координаттары өлшенген", "Найден на снимке, координаты измерены", "Found in an image, place measured"),
            "derived": t("Есептелген", "Вычислено", "Computed"),
            "catalogue": t("Каталогтан, суретпен расталмаған", "Из каталога, снимком не подтверждено", "From a catalogue, not confirmed by an image"),
        },
        "track": {
            "rover": t("Ровер жолы", "Путь ровера", "Track of a rover"),
            "foot": t("Жаяу жол", "Пеший путь", "Path on foot"),
        }
    })
}

/// Things that stand beside a lander, by the end of their id in the list.
fn thing(id: &str) -> Option<Value> {
    Some(match id.rsplit_once('_')?.1 {
        "LRRR" => t(
            "Лазер шағылдырғышы",
            "Лазерный отражатель",
            "Laser retroreflector",
        ),
        "ALSEP" => t(
            "ALSEP орталық станциясы",
            "Центральная станция ALSEP",
            "ALSEP central station",
        ),
        "PSE" => t("Сейсмометр", "Сейсмометр", "Seismometer"),
        "SEP" => t("SEP тәжірибесі", "Эксперимент SEP", "SEP experiment"),
        "Retrorocket" => t(
            "Тежеу қозғалтқышының түскен жері",
            "Место падения тормозного двигателя",
            "Impact of the retrorocket",
        ),
        _ => return None,
    })
}

fn source_of(id: &str, sources: &Map<String, Value>) -> Result<Value> {
    // `lroc-image-1131` is a page of `lroc-image`.
    let (key, page) = match id.strip_prefix("lroc-image-") {
        Some(n) => ("lroc-image", Some(n)),
        None => (id, None),
    };
    let s = sources
        .get(key)
        .with_context(|| format!("no source {id}"))?;
    Ok(match page {
        Some(n) => json!({ "id": key, "url": format!("https://lroc.im-ldi.com/images/{n}") }),
        None => json!({ "id": key, "url": s["url"] }),
    })
}

fn site(s: &Site, found: &[Found], used: &[&str], sources: &Map<String, Value>) -> Result<Value> {
    let mut v = json!({
        "id": s.id, "names": s.names, "date": s.date, "kind": s.kind, "outcome": s.outcome,
        "country": s.country, "operator": s.operator, "crewed": s.crewed,
        "note": s.note,
        "facts": s.fact_sources.iter().map(|f| source_of(f, sources)).collect::<Result<Vec<_>>>()?,
    });
    if let Some(id) = &s.lroc {
        let f = found
            .iter()
            .find(|f| f.id == id)
            .with_context(|| format!("{id} is not in the list of LROC"))?;
        let laser = f.method == "Laser Ranging";
        v["position"] = json!([f.place.0, f.place.1]);
        // The list has 0 for laser ranging: under its last digit, not exact.
        v["uncertainty_m"] = if laser {
            Value::Null
        } else {
            json!(f.uncertainty_m)
        };
        v["confidence"] = json!("measured");
        v["position_source"] = json!({
            "id": "lroc-anthropogenic", "method": f.method,
            "references": f.references.split("; ").collect::<Vec<_>>(),
        });
        let things: Vec<Value> = found
            .iter()
            .filter(|o| o.mission == f.mission && !used.contains(&o.id) && s.kind == "lander")
            .filter_map(|o| {
                Some(json!({ "id": o.id, "names": thing(o.id)?, "position": [o.place.0, o.place.1] }))
            })
            .collect();
        if !things.is_empty() {
            v["objects"] = json!(things);
        }
    } else {
        let p = s.place.as_ref();
        let p = p.with_context(|| format!("{}: no place", s.id))?;
        v["position"] = json!([p.position.0, p.position.1]);
        v["uncertainty_m"] = Value::Null;
        v["confidence"] = json!("catalogue");
        v["position_source"] = source_of(&p.source, sources)?;
    }
    Ok(v)
}

fn length(line: &[Point]) -> f64 {
    line.windows(2).map(|w| MOON.distance(w[0], w[1])).sum()
}

fn tracks(found: &[Found]) -> Result<Vec<Value>> {
    let drawn: BTreeMap<String, Vec<Vec<Point>>> = serde_json::from_str(TRACKS)?;
    let place = |id: &str| -> Result<Point> {
        Ok(found
            .iter()
            .find(|f| f.id == id)
            .context("no module")?
            .place)
    };
    let mut all = Vec::new();
    let mut add =
        |id: &str, mission: &str, kind: &str, eva: Option<u8>, lines: &[Vec<Point>], how: Value| {
            let round = |v: f64| (v * 1e6).round() / 1e6;
            let lines_m: f64 = lines.iter().map(|l| length(l)).sum();
            let lines: Vec<Vec<[f64; 2]>> = lines
                .iter()
                .map(|l| l.iter().map(|p| [round(p.0), round(p.1)]).collect())
                .collect();
            let mut v = json!({
                "id": id, "mission": mission, "kind": kind, "eva": eva,
                "lines": lines, "drawn_length_m": lines_m.round(),
            });
            if let (Value::Object(v), Value::Object(how)) = (&mut v, how) {
                v.extend(how);
            }
            all.push(v);
        };

    for (name, mission) in [
        ("11-1", 11),
        ("12-1", 12),
        ("12-2", 12),
        ("14-1", 14),
        ("14-2", 14),
    ] {
        let key = format!("apollo-{name}");
        let eva = name.ends_with('2').then_some(2).or(Some(1));
        add(
            &key,
            &format!("apollo-{mission}"),
            "foot",
            eva,
            drawn.get(&key).context("no track")?,
            json!({
                "confidence": "measured",
                "uncertainty_m": null,
                "source": "lroc-apollo-paths",
                "method": t(
                    "Экипаж командирінің жолы, LROC NAC суреттері мен ұшу жазбалары бойынша салынған.",
                    "Путь командира экипажа, проведён по снимкам LROC NAC и записям миссии.",
                    "Path of the commander, drawn on LROC NAC images with the records of the mission."),
            }),
        );
    }
    add(
        "apollo-17",
        "apollo-17",
        "rover",
        None,
        drawn.get("apollo-17").context("no track")?,
        json!({
            "confidence": "measured",
            "uncertainty_m": null,
            "source": "usgs-apollo17-haase",
            "method": t(
                "Үш шығудағы ровер жолы, LROC NAC ортомозаикасы бойынша (0,5 м/пиксель). Жол шығуларға бөлінбеген.",
                "Путь ровера за три выхода по ортомозаике LROC NAC (0,5 м на пиксель). На выходы не разделён.",
                "Way of the rover in three EVAs on the LROC NAC orthomosaic (0.5 m a pixel). Not divided into EVAs."),
        }),
    );
    for (mission, eva) in [(15, 1), (15, 2), (15, 3), (16, 1), (16, 2), (16, 3)] {
        let key = format!("apollo-{mission}-{eva}");
        // The third drive of Apollo 15 was counted from the ALSEP.
        let zero = place(&if key == "apollo-15-3" {
            "A15_ALSEP".to_owned()
        } else {
            format!("A{mission}_LM")
        })?;
        let cut = key == "apollo-16-2";
        let line = navigated(&key, zero, &MOON)?;
        add(
            &key,
            &format!("apollo-{mission}"),
            "rover",
            Some(eva),
            &[line],
            json!({
                "confidence": "derived",
                // Readouts are whole 100 m and degrees; NASA asked for 100 m.
                "uncertainty_m": 100,
                "source": "nasa-tn-d-7469",
                "method": t(
                    "Есептеу: ровер навигациясының қону модуліне дейінгі бағыты мен қашықтығы көрсеткіштерінен. Көрсеткіштер арасы — түзу, нақты жол емес.",
                    "Расчёт по показаниям навигации ровера: направление и расстояние до лунного модуля. Между отсчётами — прямые, а не настоящий путь.",
                    "Computed from the navigation of the rover: bearing and range to the Lunar Module. Straight between the readouts, not the real way."),
                "note": cut.then(|| t(
                    "9-станциядан кейін навигация істемей қалды: қайтар жол жоқ.",
                    "После станции 9 навигация перестала работать: обратного пути нет.",
                    "The navigation failed after station 9: the way back is missing.")),
            }),
        );
    }
    Ok(all)
}

/// Rovers whose way is known only as a drawing in an article.
fn missing(found: &[Found]) -> Result<Vec<Value>> {
    let place = |id: &str| {
        found
            .iter()
            .find(|f| f.id == id)
            .map(|f| [f.place.0, f.place.1])
    };
    let reason = t(
        "Ашық әрі пайдалануға рұқсат етілген жол деректері табылмады: мақалаларда тек сурет түрінде бар.",
        "Открытых данных пути с правом использования не найдено: в статьях он есть только рисунком.",
        "No open data of the way with a right to use it was found: articles have it only as a drawing.",
    );
    Ok([
        (
            "lunokhod-1",
            t("«Луноход-1»", "«Луноход-1»", "Lunokhod 1"),
            "Luna17",
            Some("Lunokhod1"),
        ),
        (
            "lunokhod-2",
            t("«Луноход-2»", "«Луноход-2»", "Lunokhod 2"),
            "Luna21",
            Some("Lunokhod2"),
        ),
        (
            "yutu",
            t("«Юйту»", "«Юйту»", "Yutu"),
            "ChangE3",
            Some("Yutu1"),
        ),
        (
            "yutu-2",
            t("«Юйту-2»", "«Юйту-2»", "Yutu-2"),
            "ChangE4",
            None,
        ),
        (
            "pragyan",
            t("«Прагьян»", "«Прагьян»", "Pragyan"),
            "Vikram2",
            None,
        ),
    ]
    .into_iter()
    .map(|(id, names, start, end)| {
        json!({
            "id": id, "names": names, "start": place(start), "end": end.and_then(place),
            "reason": reason, "checked": "2026-12-28",
        })
    })
    .collect())
}

/// Records of the registry that `missions.json` rests on.
pub const REGISTRY: [&str; 6] = [
    "lroc",
    "nasa-tn-d-7469",
    "usgs-apollo17-haase",
    "deep-space-chronicle",
    "nasa-science",
    "apollo-by-the-numbers",
];

pub fn build() -> Result<Value> {
    let sources: Map<String, Value> = serde_json::from_str(SOURCES)?;
    let found = found()?;
    let sites: Vec<Site> = serde_json::from_str(SITES)?;
    let used: Vec<&str> = sites.iter().filter_map(|s| s.lroc.as_deref()).collect();
    let sites: Vec<Value> = sites
        .iter()
        .map(|s| site(s, &found, &used, &sources))
        .collect::<Result<_>>()?;
    Ok(json!({
        "version": 1,
        "body": MOON.id,
        "system": "IAU_2015:30100, longitude east -180..180",
        "checked": "2026-12-28",
        "labels": labels(),
        "sites": sites,
        "tracks": tracks(&found)?,
        "missing_tracks": missing(&found)?,
        "missing_sites": serde_json::from_str::<Value>(UNLOCATED)?,
        "sources": sources,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_site_has_a_place_a_source_and_words() {
        let v = build().unwrap();
        let sites = v["sites"].as_array().unwrap();
        assert!(sites.len() >= 60, "{}", sites.len());
        let mut ids = std::collections::BTreeSet::new();
        for s in sites {
            let id = s["id"].as_str().unwrap();
            assert!(ids.insert(id), "{id} twice");
            let p = s["position"].as_array().unwrap();
            assert!(p[0].as_f64().unwrap().abs() <= 180.0, "{id}");
            assert!(p[1].as_f64().unwrap().abs() <= 90.0, "{id}");
            for (key, words) in [
                ("kind", "kind"),
                ("outcome", "outcome"),
                ("confidence", "confidence"),
            ] {
                let code = s[key].as_str().unwrap();
                assert!(v["labels"][words][code].is_object(), "{id}: {code}");
            }
            for lang in ["kk", "ru", "en"] {
                assert!(!s["names"][lang].as_str().unwrap().is_empty(), "{id}");
                if s["note"].is_object() {
                    assert!(!s["note"][lang].as_str().unwrap().is_empty(), "{id}");
                }
            }
            assert!(!s["facts"].as_array().unwrap().is_empty(), "{id}");
            // Only what an image shows is measured.
            let measured = s["position_source"]["id"] == "lroc-anthropogenic";
            assert_eq!(s["confidence"] == "measured", measured, "{id}");
        }
    }

    #[test]
    fn a_mission_without_a_place_says_why() {
        let v = build().unwrap();
        let missing = v["missing_sites"].as_array().unwrap();
        assert!(!missing.is_empty());
        for m in missing {
            for lang in ["kk", "ru", "en"] {
                assert!(!m["reason"][lang].as_str().unwrap().is_empty());
            }
            let sites = v["sites"].as_array().unwrap();
            assert!(sites.iter().all(|s| s["id"] != m["id"]), "{}", m["id"]);
        }
    }

    #[test]
    fn nothing_of_the_list_of_lroc_is_lost() {
        let v = build().unwrap();
        let sites: Vec<Site> = serde_json::from_str(SITES).unwrap();
        let mut seen: Vec<String> = sites.into_iter().filter_map(|s| s.lroc).collect();
        for s in v["sites"].as_array().unwrap() {
            for o in s["objects"].as_array().into_iter().flatten() {
                seen.push(o["id"].as_str().unwrap().to_owned());
            }
        }
        for f in found().unwrap() {
            assert!(seen.iter().any(|s| s == f.id), "{} is missing", f.id);
        }
    }

    #[test]
    fn a_rover_is_on_the_other_side_of_its_bearing() {
        // North of a rover the module, so the rover is south of the module.
        let p = ahead(&MOON, (3.0, 26.0), 180.0, 5000.0);
        assert!((p.0 - 3.0).abs() < 1e-9 && p.1 < 26.0);
        assert!((MOON.distance(p, (3.0, 26.0)) - 5000.0).abs() < 1e-3);
        // Station 9A of Apollo 15 is at Hadley Rille, west of the module.
        let lm = (3.6333, 26.13239);
        let way = navigated("apollo-15-3", lm, &MOON).unwrap();
        let west = way.iter().map(|p| p.0).fold(f64::MAX, f64::min);
        assert!(west < lm.0 - 0.06);
        // Hadley Mountain Front, where the second drive went, is south.
        let way = navigated("apollo-15-2", lm, &MOON).unwrap();
        assert!(way.iter().all(|p| p.1 < lm.1 + 1e-6));
        assert!(navigated("apollo-18-1", lm, &MOON).is_err());
    }

    #[test]
    fn tracks_begin_at_their_landers() {
        let v = build().unwrap();
        let tracks = v["tracks"].as_array().unwrap();
        assert_eq!(tracks.len(), 12);
        for track in tracks {
            let mission = track["mission"].as_str().unwrap();
            let site = v["sites"]
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["id"] == mission)
                .unwrap();
            let at = |p: &Value| (p[0].as_f64().unwrap(), p[1].as_f64().unwrap());
            let lander = at(&site["position"]);
            let near = track["lines"]
                .as_array()
                .unwrap()
                .iter()
                .flat_map(|l| l.as_array().unwrap())
                .map(|p| MOON.distance(at(p), lander))
                .fold(f64::MAX, f64::min);
            assert!(near < 220.0, "{}: {near} m", track["id"]);
            assert!(v["sources"][track["source"].as_str().unwrap()].is_object());
        }
        assert_eq!(v["missing_tracks"].as_array().unwrap().len(), 5);
    }
}
