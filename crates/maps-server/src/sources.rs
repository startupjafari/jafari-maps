//! The data engine inside the server: its keys, its geocoder, its start.

use crate::Config;
use crate::crypto::Keyring;
use crate::data::Catalog;
use dataengine::{Engine, Geocoder, Options, Secrets};
use geosearch::{Hit, SearchQuery};
use std::sync::Arc;

/// Versions kept of every source.
const KEEP: u32 = 10;
/// Ties a sealed value to its use: nothing else decrypts as a key of a source.
const CONTEXT: &str = "engine/source-key";

/// Keys of sources, encrypted with the key of the server.
pub struct Sealer(pub Keyring);

impl Secrets for Sealer {
    fn seal(&self, plain: &[u8]) -> anyhow::Result<Vec<u8>> {
        self.0.seal(CONTEXT, plain)
    }

    fn open(&self, sealed: &[u8]) -> anyhow::Result<zeroize::Zeroizing<Vec<u8>>> {
        self.0.open(CONTEXT, sealed)
    }
}

/// Blocking. Nothing is requested before [`Engine::start`].
pub fn open(c: &Config, maps: Arc<Catalog>) -> anyhow::Result<Arc<Engine>> {
    let ring = Keyring::load(&c.key_source(), false)?;
    let e = Engine::open(Options {
        dir: c.engine_dir(),
        mode: c.mode.into(),
        net: c.net_policy(),
        secrets: Arc::new(Sealer(ring)),
        geocoder: Some(Arc::new(MapGeocoder(maps))),
        keep: KEEP,
    })?;
    Ok(Arc::new(e))
}

/// Addresses are looked up in the installed maps; nobody else is asked.
struct MapGeocoder(Arc<Catalog>);

impl Geocoder for MapGeocoder {
    fn locate(&self, address: &str) -> Option<[f64; 2]> {
        let want = words(address);
        // Without a house number the result would be the middle of a street.
        if want.len() < 2 || address.chars().count() > 300 || !want.iter().any(|w| is_house(w)) {
            return None;
        }
        for d in self.0.all() {
            let Some(index) = &d.search else { continue };
            // The answer is in the asked language, and so is the address.
            for lang in ["ru", "kk"] {
                let q = SearchQuery {
                    q: address.to_owned(),
                    lang: lang.into(),
                    limit: Some(10),
                    ..SearchQuery::default()
                };
                match index.search(&q) {
                    Ok(hits) => {
                        if let Some(p) = certain(&want, &hits) {
                            return Some(p);
                        }
                    }
                    Err(e) => tracing::warn!(error = %e, "an address cannot be looked up"),
                }
            }
        }
        None
    }
}

fn is_house(w: &str) -> bool {
    w.starts_with(|c: char| c.is_ascii_digit())
}

/// Words that say what kind of thing the next word names.
const KINDS: &[&str] = &[
    "г",
    "город",
    "ул",
    "улица",
    "пр",
    "просп",
    "проспект",
    "пл",
    "площадь",
    "мкр",
    "мкрн",
    "микрорайон",
    "д",
    "дом",
    "обл",
    "область",
    "район",
    "р",
    "н",
    "село",
    "с",
    "пос",
    "поселок",
    "республика",
    "казахстан",
    "қазақстан",
    "көшесі",
    "даңғылы",
    "қаласы",
    "қ",
    "облысы",
    "ауданы",
    "үй",
    "ауылы",
    "street",
    "st",
    "avenue",
    "ave",
    "city",
    "kazakhstan",
    "рк",
];

fn words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .replace('ё', "е")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && !KINDS.contains(w))
        .map(str::to_owned)
        .collect()
}

/// The place all of whose words of the address are found in, if there is one
/// such place: two houses with the same address are a question, not an answer.
fn certain(want: &[String], hits: &[Hit]) -> Option<[f64; 2]> {
    let mut found: Option<[f64; 2]> = None;
    for h in hits {
        if ["coordinate", "postcode"].contains(&h.class.as_str()) {
            continue;
        }
        let have = words(&format!("{} {}", h.name, h.address));
        if !want.iter().all(|w| have.contains(w)) {
            continue;
        }
        match found {
            None => found = Some(h.position),
            Some(p) if metres(p, h.position) <= 150.0 => {}
            Some(_) => return None,
        }
    }
    found
}

fn metres(a: [f64; 2], b: [f64; 2]) -> f64 {
    let k = 111_320.0;
    let x = (a[0] - b[0]) * k * a[1].to_radians().cos();
    let y = (a[1] - b[1]) * k;
    x.hypot(y)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(name: &str, address: &str, position: [f64; 2]) -> Hit {
        Hit {
            id: "n1".into(),
            class: "address".into(),
            name: name.into(),
            address: address.into(),
            position,
            bbox: None,
            distance: None,
            score: 1.0,
            source: None,
        }
    }

    #[test]
    fn only_a_certain_house_is_an_answer() {
        let want = words("г. Алматы, ул. Абая, д. 52");
        assert_eq!(want, ["алматы", "абая", "52"]);
        let a = hit("Школа", "проспект Абая, 52, Алматы", [76.9, 43.2]);
        let same = hit("Кафе", "проспект Абая, 52, Алматы", [76.9005, 43.2]);
        let far = hit("Дом", "улица Абая, 52, Алматы", [76.7, 43.3]);
        let other = hit("", "проспект Абая, 152, Алматы", [76.9, 43.2]);
        let street = hit("проспект Абая", "Алматы", [76.9, 43.2]);
        assert_eq!(
            certain(&want, &[other.clone(), a.clone(), same]),
            Some([76.9, 43.2])
        );
        assert_eq!(certain(&want, &[a, far]), None);
        assert_eq!(certain(&want, &[other, street]), None);
    }
}
