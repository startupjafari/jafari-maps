//! `layers.json`: the layers of a dataset, see `docs/MOON.md`, section 2.

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const FILE: &str = "layers.json";
/// Layers that were left out and why; it is there only if there are any.
pub const SKIPPED: &str = "skipped.json";
/// Where the numbers of a layer may come from, see [`Values::from`].
pub const TERRAIN: &str = "terrain";

/// A layer that a dataset does not have although its files were at hand.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Skipped {
    pub id: String,
    pub names: Text,
    /// The files that it would be made of.
    pub product: String,
    pub reason: Text,
}

impl Skipped {
    pub fn no_values(info: &Info) -> Self {
        Self {
            id: info.id.clone(),
            names: info.names.clone(),
            product: info.source.product.clone(),
            reason: Text::new(
                "дереккөз файлдарында бұл қабаттың бірде-бір өлшенген мәні жоқ",
                "в файлах источника нет ни одного измеренного значения этого слоя",
                "the files of the source have no measured value of this layer at all",
            ),
        }
    }
}

/// The same in the three languages.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Text {
    pub kk: String,
    pub ru: String,
    pub en: String,
}

impl Text {
    pub fn new(kk: &str, ru: &str, en: &str) -> Self {
        let [kk, ru, en] = [kk, ru, en].map(str::to_owned);
        Self { kk, ru, en }
    }

    fn whole(&self) -> bool {
        [&self.kk, &self.ru, &self.en]
            .iter()
            .all(|t| !t.trim().is_empty())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Group {
    Imagery,
    Relief,
    Geology,
    Minerals,
    Ice,
    Hydrogen,
    Temperature,
    Gravity,
    Light,
    Places,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Zooms {
    pub min_zoom: u8,
    pub max_zoom: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub color: String,
    pub names: Text,
    /// The number of the class in the values.
    pub code: u16,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Legend {
    /// Colors between the numbers, which grow.
    Ramp {
        unit: String,
        stops: Vec<(f64, String)>,
    },
    Classes {
        items: Vec<Item>,
    },
}

/// The number at a place is the one of the file times `scale` plus `offset`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Values {
    /// `terrain`: they are the heights of the dataset, and the layer has no
    /// files of its own for them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    pub scale: f64,
    pub offset: f64,
    pub unit: String,
    pub decimals: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Origin {
    /// In `geosource::registry`.
    pub id: String,
    pub product: String,
    pub url: String,
    pub citation: String,
    pub license: String,
    pub attribution: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Info {
    pub id: String,
    pub group: Group,
    pub names: Text,
    pub description: Text,
    /// By frame; one without coverage is not there. The build fills it in.
    #[serde(default)]
    pub frames: BTreeMap<String, Zooms>,
    pub coverage: String,
    pub default_opacity: f64,
    /// Only one of these is shown at a time.
    pub base: bool,
    pub legend: Option<Legend>,
    pub values: Option<Values>,
    pub resolution_m: f64,
    /// First and last day of the measurements.
    pub acquired: [String; 2],
    pub published: String,
    pub source: Origin,
    pub processing: Text,
    pub caveat: Option<Text>,
}

/// `#rrggbb` or `#rrggbbaa`.
pub fn color(text: &str) -> Result<[u8; 4]> {
    let hex = text.strip_prefix('#').filter(|h| h.is_ascii());
    let hex = hex.filter(|h| matches!(h.len(), 6 | 8));
    let hex = hex.with_context(|| format!("the color {text:?}"))?;
    let mut out = [255; 4];
    for (i, o) in out.iter_mut().enumerate().take(hex.len() / 2) {
        *o = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16)
            .with_context(|| format!("the color {text:?}"))?;
    }
    Ok(out)
}

impl Info {
    /// What everybody who reads the file relies on.
    pub fn check(&self) -> Result<()> {
        let id = &self.id;
        let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
        ensure!(
            !id.is_empty() && id.bytes().all(plain),
            "the layer id {id:?}"
        );
        ensure!(
            self.names.whole() && self.description.whole() && self.processing.whole(),
            "{id}: a text is missing in one of the languages"
        );
        ensure!(
            self.caveat.as_ref().is_none_or(Text::whole),
            "{id}: the caveat is missing in one of the languages"
        );
        // Signs and models that are easily taken for facts.
        ensure!(
            self.caveat.is_some()
                || !matches!(self.group, Group::Ice | Group::Hydrogen | Group::Light),
            "{id}: a layer of this group needs a caveat"
        );
        ensure!(
            (0.0..=1.0).contains(&self.default_opacity) && self.resolution_m > 0.0,
            "{id}: opacity or resolution"
        );
        let source = geosource::registry::source(&self.source.id)
            .with_context(|| format!("{id}: source {:?} has no license record", self.source.id))?;
        ensure!(
            source.license == self.source.license && !self.source.attribution.is_empty(),
            "{id}: the license is not that of the source"
        );
        match &self.legend {
            Some(Legend::Ramp { stops, .. }) => {
                ensure!(
                    stops.len() >= 2 && stops.windows(2).all(|w| w[0].0 < w[1].0),
                    "{id}: the stops of the legend"
                );
                for s in stops {
                    color(&s.1)?;
                }
            }
            Some(Legend::Classes { items }) => {
                ensure!(!items.is_empty(), "{id}: an empty legend");
                for i in items {
                    color(&i.color)?;
                    ensure!(i.names.whole(), "{id}: a name of class {}", i.code);
                }
            }
            None => {}
        }
        let from = self.values.as_ref().and_then(|v| v.from.as_deref());
        ensure!(
            matches!(from, None | Some(TERRAIN)),
            "{id}: numbers from {from:?}"
        );
        for (f, z) in &self.frames {
            ensure!(
                geocore::Frame::by_id(f).is_some() && z.min_zoom <= z.max_zoom,
                "{id}: the frame {f:?}"
            );
        }
        Ok(())
    }
}

/// Reads and checks the file.
pub fn read(path: &std::path::Path) -> Result<Vec<Info>> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let all: Vec<Info> =
        serde_json::from_str(&text).with_context(|| format!("reading {}", path.display()))?;
    all.iter().try_for_each(Info::check)?;
    Ok(all)
}
