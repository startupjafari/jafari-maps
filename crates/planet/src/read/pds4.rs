//! Labels of PDS4: XML beside the image, PDS4 Information Model 1.x with the
//! cartography dictionary.

use super::label::{Map, metres, number};
use super::{Grid, Kind, Meaning, Order, Plain, Raster, named, tiff};
use anyhow::{Context, Result, bail, ensure};
use geocore::Body;
use quick_xml::events::Event;
use std::path::Path;

struct Item {
    /// Names of the elements around it and its own, without prefixes.
    path: Vec<String>,
    unit: Option<String>,
    text: String,
}

pub(super) struct Label(Vec<Item>);

fn local(name: &str) -> String {
    name.rsplit(':').next().unwrap_or(name).to_owned()
}

impl Label {
    pub(super) fn parse(raw: &[u8]) -> Result<Self> {
        let raw = String::from_utf8_lossy(raw);
        let mut reader = quick_xml::Reader::from_str(&raw);
        let mut out: Vec<Item> = Vec::new();
        let mut path = Vec::new();
        // Of the element that was opened last.
        let (mut unit, mut text) = (None, String::new());
        loop {
            match reader.read_event().context("the label is broken XML")? {
                Event::Start(e) => {
                    path.push(local(e.name().as_ref()));
                    ensure!(path.len() < 64, "a label too deep");
                    unit = None;
                    for a in e.attributes().flatten() {
                        if local(a.key.as_ref()) == "unit" {
                            unit = Some(a.value.into_owned());
                        }
                    }
                    text.clear();
                }
                Event::Text(t) => text.push_str(&t),
                Event::End(_) => {
                    let value = std::mem::take(&mut text);
                    if !value.trim().is_empty() {
                        ensure!(out.len() < 100_000, "an endless label");
                        out.push(Item {
                            path: path.clone(),
                            unit: unit.take(),
                            text: value.trim().to_owned(),
                        });
                    }
                    path.pop();
                }
                Event::Eof => break,
                _ => {}
            }
        }
        ensure!(path.is_empty(), "the label has no end");
        Ok(Self(out))
    }

    /// The first value with these elements around it, in this order.
    fn item(&self, want: &[&str]) -> Option<&Item> {
        self.0.iter().find(|i| {
            let mut left = want.iter();
            let mut next = left.next();
            for p in &i.path {
                if next == Some(&p.as_str()) {
                    next = left.next();
                }
            }
            next.is_none() && i.path.last().map(String::as_str) == want.last().copied()
        })
    }

    fn text(&self, want: &[&str]) -> Option<&str> {
        self.item(want).map(|i| i.text.as_str())
    }

    fn number(&self, want: &[&str]) -> Option<f64> {
        number(self.text(want)?, None)
    }

    /// Metres of a length, or of a length per pixel.
    fn length(&self, want: &[&str]) -> Option<f64> {
        let i = self.item(want)?;
        Some(metres(number(&i.text, None)?, i.unit.as_deref()))
    }
}

fn kind(name: &str) -> Result<(Kind, bool)> {
    Ok(match name {
        "UnsignedByte" => (Kind::U8, false),
        "SignedByte" => (Kind::I8, false),
        "UnsignedLSB2" => (Kind::U16, false),
        "UnsignedMSB2" => (Kind::U16, true),
        "SignedLSB2" => (Kind::I16, false),
        "SignedMSB2" => (Kind::I16, true),
        "UnsignedLSB4" => (Kind::U32, false),
        "UnsignedMSB4" => (Kind::U32, true),
        "SignedLSB4" => (Kind::I32, false),
        "SignedMSB4" => (Kind::I32, true),
        "IEEE754LSBSingle" => (Kind::F32, false),
        "IEEE754MSBSingle" => (Kind::F32, true),
        "IEEE754LSBDouble" => (Kind::F64, false),
        "IEEE754MSBDouble" => (Kind::F64, true),
        _ => bail!("samples {name:?} are not read"),
    })
}

fn map(l: &Label, body: &Body, width: usize, height: usize) -> Result<Grid> {
    const C: &str = "Cartography";
    let n = |k: &str| l.number(&[C, k]);
    let west_positive = l
        .text(&[C, "longitude_direction"])
        .is_some_and(|d| d.to_ascii_lowercase().contains("west"));
    let sign = if west_positive { -1.0 } else { 1.0 };
    let bounds = (|| {
        Some([
            sign * n("west_bounding_coordinate")?,
            n("south_bounding_coordinate")?,
            sign * n("east_bounding_coordinate")?,
            n("north_bounding_coordinate")?,
        ])
    })();
    let radii = [
        "semi_major_radius",
        "semi_minor_radius",
        "polar_radius",
        "a_axis_radius",
        "b_axis_radius",
        "c_axis_radius",
    ];
    let per = l.item(&[C, "pixel_scale_x"]).and_then(|i| {
        let unit = i.unit.as_deref().unwrap_or("").to_ascii_lowercase();
        unit.contains("deg").then(|| number(&i.text, None))?
    });
    Map {
        name: l
            .text(&[C, "map_projection_name"])
            .context("the label does not say the projection")?
            .to_owned(),
        radii: radii.iter().filter_map(|k| l.length(&[C, k])).collect(),
        west_positive,
        bounds,
        center: (
            n("longitude_of_central_meridian")
                .or_else(|| n("straight_vertical_longitude_from_pole")),
            n("latitude_of_projection_origin"),
        ),
        resolution: per,
        scale: l
            .item(&[C, "pixel_resolution_x"])
            .filter(|i| !i.unit.as_deref().unwrap_or("").contains("deg"))
            .and_then(|i| Some(metres(number(&i.text, None)?, i.unit.as_deref()))),
        origin: None,
        corner: l
            .length(&[C, "upperleft_corner_x"])
            .zip(l.length(&[C, "upperleft_corner_y"])),
    }
    .grid(body, width, height)
}

pub(super) fn open(path: &Path, raw: &[u8], body: &Body, grid: Option<Grid>) -> Result<Raster> {
    let l = Label::parse(raw)?;
    let file = l
        .text(&["File_Area_Observational", "File", "file_name"])
        .context("the label names no file")?;
    let file = named(path, file)?;
    let array = [
        "Array_2D_Image",
        "Array_2D_Map",
        "Array_2D",
        "Array_3D_Image",
        "Array_3D",
    ];
    let array = array
        .into_iter()
        .find(|a| l.item(&[a, "Element_Array", "data_type"]).is_some())
        .context("the label describes no image")?;
    let (mut size, mut order) = ([1usize; 3], Vec::new());
    // Axes come one after another, each with its name and then its length.
    let mut axis = None;
    for i in &l.0 {
        if !i.path.iter().any(|p| p == array) || !i.path.iter().any(|p| p == "Axis_Array") {
            continue;
        }
        match i.path.last().map(String::as_str) {
            Some("axis_name") => {
                axis = match i.text.to_ascii_lowercase().as_str() {
                    "sample" => Some(0),
                    "line" => Some(1),
                    "band" => Some(2),
                    a => bail!("the axis {a:?}"),
                }
            }
            Some("elements") => {
                let axis = axis.take().context("an axis without a name")?;
                size[axis] = i.text.parse().ok().context("the length of an axis")?;
                order.push(axis);
            }
            _ => {}
        }
    }
    // The last axis is the fastest one.
    let order = match order[..] {
        [1, 0] | [2, 1, 0] => Order::Bands,
        [1, 2, 0] => Order::Lines,
        [1, 0, 2] => Order::Pixels,
        _ => bail!("the order of the axes"),
    };
    let [width, height, bands] = size;
    let known = map(&l, body, width, height);
    let mut magic = [0; 2];
    std::io::Read::read_exact(&mut std::fs::File::open(&file)?, &mut magic)?;
    if matches!(&magic, b"II" | b"MM") {
        // It knows more about itself, except sometimes where it is.
        return tiff::open(&file, body, grid).or_else(|e| match known {
            Ok(g) => tiff::open(&file, body, Some(g)),
            Err(_) => Err(e),
        });
    }
    let data_type = l.text(&[array, "Element_Array", "data_type"]).unwrap_or("");
    let (kind, big_endian) = kind(data_type)?;
    let mut meaning = Meaning::new(kind, big_endian);
    let n = |k: &str| l.number(&[array, "Element_Array", k]);
    meaning.scale = n("scaling_factor").unwrap_or(1.0);
    meaning.offset = n("value_offset").unwrap_or(0.0);
    meaning.unit = l.text(&[array, "Element_Array", "unit"]).map(str::to_owned);
    for i in &l.0 {
        let special = i.path.iter().any(|p| p == "Special_Constants");
        if !special || !i.path.iter().any(|p| p == array) {
            continue;
        }
        let (Some(name), Some(v)) = (i.path.last(), number(&i.text, Some(kind))) else {
            continue;
        };
        match name.as_str() {
            "valid_minimum" => meaning.valid.0 = v,
            "valid_maximum" => meaning.valid.1 = v,
            _ => meaning.none.push(v),
        }
    }
    let start = l.number(&[array, "offset"]).unwrap_or(0.0);
    ensure!((0.0..1e15).contains(&start), "the place of the image");
    let plain = Plain {
        path: file,
        start: start as u64,
        prefix: 0,
        suffix: 0,
        order,
    };
    let grid = match grid {
        Some(g) => g,
        None => known?,
    };
    Raster::plain(plain, (width, height, bands), grid, meaning)
}
