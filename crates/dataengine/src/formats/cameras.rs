//! Public cameras of road and water services that allow their pictures to be
//! shown elsewhere. Every service has a list of its own form; which one it is
//! is seen from the answer. A record has the address of the last picture, whose
//! it is and under which terms.

use super::bulletins;
use super::geometry::{self, Geo};
use super::record::text;
use super::{Each, FormatError, Limits};
use crate::model::Shape;
use crate::time;
use serde_json::{Value, json};

/// A camera of a river without a picture for longer is taken down or broken.
const SILENT: i64 = 7 * 86400;

/// Whose cameras: the beginning of the ids, the words they want to be named
/// by, and their terms.
struct Service {
    id: &'static str,
    owner: &'static str,
    terms: &'static str,
}

const FINLAND: Service = Service {
    id: "fi",
    owner: "Fintraffic / digitraffic.fi, CC BY 4.0",
    terms: "https://www.digitraffic.fi/en/terms-of-service/",
};
const LONDON: Service = Service {
    id: "london",
    owner: "Powered by TfL Open Data. Contains OS data © Crown copyright and database rights",
    terms: "https://tfl.gov.uk/corporate/terms-and-conditions/transport-data-service",
};
const HONG_KONG: Service = Service {
    id: "hk",
    owner: "Transport Department, HKSAR Government, DATA.GOV.HK",
    terms: "https://data.gov.hk/en/terms-and-conditions",
};
const SINGAPORE: Service = Service {
    id: "sg",
    owner: "Land Transport Authority, data.gov.sg, Singapore Open Data Licence 1.0",
    terms: "https://data.gov.sg/open-data-licence",
};
const RIVERS: Service = Service {
    id: "usgs",
    owner: "U.S. Geological Survey",
    terms: "https://www.usgs.gov/information-policies-and-instructions/copyrights-and-credits",
};

struct Camera {
    id: String,
    name: String,
    at: Option<[f64; 2]>,
    /// Of the last picture.
    picture: String,
    taken: Option<i64>,
    view: Option<String>,
    place: Option<String>,
}

impl Service {
    fn give(&self, c: Camera, each: Each) -> Result<(), FormatError> {
        let at = c.at.ok_or("no_geometry");
        let at = at.and_then(|[lon, lat]| geometry::position(lon, lat));
        let geo = match at {
            Ok(p) => Geo::Shape(Shape::Point(p)),
            Err(reason) => Geo::Bad(reason),
        };
        let record = json!({
            "id": format!("{}-{}", self.id, c.id),
            "name": c.name,
            "kind": if self.id == RIVERS.id { "river" } else { "road" },
            "snapshot": c.picture,
            "taken": c.taken,
            "view": c.view,
            "place": c.place,
            "owner": self.owner,
            "terms": self.terms,
        });
        each(record, geo).map(|_| ())
    }
}

/// What may be a part of an address: it comes from outside.
fn plain(id: &str) -> bool {
    !id.is_empty()
        && !id.contains("..")
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.trim().parse().ok())
}

fn pair(lon: &Value, lat: &Value) -> Option<[f64; 2]> {
    Some([number(lon)?, number(lat)?])
}

/// `kt51_Inkoo_Degerby`: the road, then the place.
fn finnish(name: &str) -> String {
    match name.split_once('_') {
        Some((road, place)) if !place.is_empty() => {
            format!("{} ({road})", place.replace('_', " "))
        }
        _ => name.to_owned(),
    }
}

/// A station of Finland; it looks into several directions, the first is taken.
fn finland(f: &Value) -> Option<Camera> {
    let p = &f["properties"];
    let id = p["id"].as_str().filter(|id| plain(id))?;
    let views = p["presets"].as_array()?;
    let on = |v: &&Value| v["inCollection"].as_bool() == Some(true);
    let view = views.iter().find(on)?["id"].as_str();
    let view = view.filter(|v| plain(v))?;
    if p["collectionStatus"] != "GATHERING" {
        return None;
    }
    let at = &f["geometry"]["coordinates"];
    Some(Camera {
        id: id.into(),
        name: finnish(p["name"].as_str()?),
        at: pair(&at[0], &at[1]),
        picture: format!("https://weathercam.digitraffic.fi/{view}.jpg"),
        taken: None,
        view: None,
        place: None,
    })
}

fn london(c: &Value) -> Option<Camera> {
    let more = c["additionalProperties"].as_array()?;
    let of = |key: &str| {
        let p = more.iter().find(|p| p["key"] == key)?;
        p["value"].as_str().filter(|v| !v.trim().is_empty())
    };
    if of("available") == Some("false") {
        return None;
    }
    let id = c["id"].as_str()?.trim_start_matches("JamCams_");
    Some(Camera {
        id: Some(id).filter(|id| plain(id))?.into(),
        name: c["commonName"].as_str()?.trim().into(),
        at: pair(&c["lon"], &c["lat"]),
        picture: of("imageUrl")?.into(),
        taken: None,
        view: of("view").map(|v| v.trim().to_owned()),
        place: Some("London".into()),
    })
}

fn singapore(c: &Value) -> Option<Camera> {
    let id = text(&c["camera_id"]).filter(|id| plain(id))?;
    let at = &c["location"];
    Some(Camera {
        name: format!("LTA {id}"),
        id,
        at: pair(&at["longitude"], &at["latitude"]),
        picture: c["image"].as_str()?.into(),
        taken: c["timestamp"].as_str().and_then(time::iso),
        view: None,
        place: Some("Singapore".into()),
    })
}

/// A camera at a river. `newest`: the last picture of any of them; the clock
/// of this server does not matter.
fn river(c: &Value, newest: i64) -> Option<Camera> {
    let id = c["camId"].as_str().filter(|id| plain(id))?;
    let taken = time::iso(c["newestImageDT"].as_str()?)?;
    if c["hideCam"].as_bool() == Some(true) || newest - taken > SILENT {
        return None;
    }
    let dir = c["smallDir"].as_str()?.trim_end_matches('/');
    Some(Camera {
        id: id.into(),
        name: c["camName"].as_str()?.trim().into(),
        at: pair(&c["lng"], &c["lat"]),
        // Always the last one, so the list may be older than the picture.
        picture: format!("{dir}/{id}_newest.jpg"),
        taken: None,
        view: None,
        place: c["stateAbrv"].as_str().map(|s| format!("{s}, USA")),
    })
}

/// A table with tabs.
fn hong_kong(t: &str, each: Each) -> Result<(), FormatError> {
    let mut lines = t.trim_start_matches('\u{feff}').lines();
    let head: Vec<&str> = lines.next().unwrap_or("").split('\t').collect();
    let col = |name: &str| {
        let at = head.iter().position(|h| h.trim() == name);
        at.ok_or_else(|| FormatError::Mapping(format!("no column {name:?}")))
    };
    let (key, about, district) = (col("key")?, col("description")?, col("district")?);
    let (lat, lon, url) = (col("latitude")?, col("longitude")?, col("url")?);
    for line in lines.filter(|l| !l.trim().is_empty()) {
        let row: Vec<&str> = line.split('\t').map(str::trim).collect();
        let of = |i: usize| row.get(i).copied().unwrap_or("");
        if !plain(of(key)) || of(url).is_empty() {
            bulletins::drop(each, "filtered")?;
            continue;
        }
        let name = of(about).split(" [").next().unwrap_or("");
        let c = Camera {
            id: of(key).into(),
            name: name.into(),
            at: of(lon)
                .parse()
                .ok()
                .zip(of(lat).parse().ok())
                .map(<[f64; 2]>::from),
            picture: of(url).into(),
            taken: None,
            view: None,
            place: Some(format!("{}, Hong Kong", of(district))),
        };
        HONG_KONG.give(c, each)?;
    }
    Ok(())
}

pub fn records(data: &[u8], limits: &Limits, each: Each) -> Result<(), FormatError> {
    for t in bulletins::answers(data) {
        limits.check()?;
        if t.contains("\tlatitude\t") {
            hong_kong(&t, each)?;
            continue;
        }
        // A page about repairs, for one; the other services are not to blame.
        let Ok(v) = serde_json::from_str::<Value>(&t) else {
            bulletins::drop(each, "bad_format")?;
            continue;
        };
        let none = Vec::new();
        let list = |v: &'_ Value| v.as_array().cloned().unwrap_or_default();
        let (service, cameras): (&Service, Vec<Option<Camera>>) =
            if let Some(l) = v["features"].as_array() {
                (&FINLAND, l.iter().map(finland).collect())
            } else if v["items"].is_array() {
                let l = list(&v["items"][0]["cameras"]);
                (&SINGAPORE, l.iter().map(singapore).collect())
            } else {
                let l = v.as_array().unwrap_or(&none);
                let Some(first) = l.first() else {
                    bulletins::drop(each, "bad_format")?;
                    continue;
                };
                if first["camId"].is_string() {
                    let at = |c: &Value| time::iso(c["newestImageDT"].as_str()?);
                    let newest = l.iter().filter_map(at).max().unwrap_or(0);
                    (&RIVERS, l.iter().map(|c| river(c, newest)).collect())
                } else {
                    (&LONDON, l.iter().map(london).collect())
                }
            };
        for c in cameras {
            match c {
                Some(c) => service.give(c, each)?,
                None => bulletins::drop(each, "filtered")?,
            }
        }
    }
    Ok(())
}
