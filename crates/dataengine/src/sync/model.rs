//! A run of a numerical model: the newest one that is whole, only the wanted
//! fields of its files.

use super::{Failure, Got, Job, Validators, made_by};
use crate::definition::check::{MAX_BYTES, seconds};
use crate::definition::{Definition, Grid, GridField, GridNow, Rule};
use crate::formats::FormatError;
use crate::formats::grib::{self, Field, GribError, Head};
use crate::grid::{self, Body};
use crate::net::{Get, NetError};
use crate::store::items::Item;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

const HOUR: i64 = 3600;
/// Runs that are looked for before giving up.
const TRIES: usize = 4;
/// Of an index: 40 KB in life.
const MAX_INDEX: u64 = 2_000_000;
/// Longer than any field: 1 MB in life.
const MAX_FIELD: u64 = 8_000_000;
/// If most of a field is needed, the rest of it is taken too.
const MOST: f64 = 0.8;
/// Of one run: 15 days of the whole world with the tiers of clouds are 340 MB.
const MAX_RUN: u64 = 5 * MAX_BYTES;

/// What the administrator wants of a model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wish {
    /// How far ahead; `None`: as the description says.
    #[serde(default)]
    pub hours: Option<u16>,
    /// Also the fields with `extra`.
    #[serde(default)]
    pub extra: bool,
}

/// The description with only what is to be downloaded. What is installed
/// already is read with the whole one.
pub fn wanted(d: &Definition, w: Wish) -> Definition {
    let mut d = d.clone();
    if let Some(g) = &mut d.grid {
        if let Some(h) = w.hours.or(g.hours) {
            g.steps.retain(|s| *s <= h);
        }
        if !w.extra {
            g.fields.retain(|f| !f.extra);
        }
        g.layers
            .retain(|l| g.fields.iter().any(|f| f.id == l.field));
    }
    d
}

/// A field that no file has, from those that were read. Points where one of
/// them has nothing have nothing.
fn derive(f: &GridField, g: &Grid, all: &HashMap<&str, Field>) -> Option<Field> {
    let of = f.derived.as_ref()?;
    let part = |i: usize| {
        let known = g.fields.iter().find(|x| x.id == of.of[i])?;
        let values = &all.get(known.id.as_str())?.values;
        Some(values.iter().map(|v| v * known.scale + known.offset))
    };
    let head = all.get(of.of[0].as_str())?.head.clone();
    let values = match of.rule {
        Rule::RelativeHumidity => part(0)?
            .zip(part(1)?)
            .map(|(t, d)| grid::relative_humidity(t, d))
            .collect(),
    };
    Some(Field { head, values })
}

/// Where a field is in a file, by its name in the index.
type Index = HashMap<String, (u64, u64)>;

/// Lines of JSON, as ECMWF writes them. Only fields of the surface.
fn read_index(data: &[u8], run: i64, step: u16) -> Result<Index, Failure> {
    let bad = || Failure::new("bad_format");
    let start = crate::time::utc(run).ok_or_else(bad)?;
    let (date, hour) = (
        start.strftime("%Y%m%d").to_string(),
        start.strftime("%H%M").to_string(),
    );
    let step = step.to_string();
    let mut out = Index::new();
    for line in data.split(|b| *b == b'\n') {
        if line.trim_ascii().is_empty() {
            continue;
        }
        let v: Value = serde_json::from_slice(line).map_err(|_| bad())?;
        if v["levtype"] != "sfc" {
            continue;
        }
        let (Some(name), Some(from), Some(len)) = (
            v["param"].as_str(),
            v["_offset"].as_u64(),
            v["_length"].as_u64(),
        ) else {
            return Err(bad());
        };
        if v["date"] != date || v["time"] != hour || v["step"] != step {
            return Err(Failure::new("another_run"));
        }
        if !(16..=MAX_FIELD).contains(&len) || from > 1 << 40 {
            return Err(bad());
        }
        out.insert(name.to_owned(), (from, len));
    }
    Ok(out)
}

impl Job<'_> {
    /// Address of a file of a run.
    fn file(&self, template: &str, run: i64, step: u16) -> String {
        let t = crate::time::utc(run).unwrap_or_default();
        self.url(template)
            .replace("{date}", &t.strftime("%Y%m%d").to_string())
            .replace("{hour}", &t.strftime("%H").to_string())
            .replace("{step}", &step.to_string())
    }

    fn index(&self, g: &Grid, run: i64, step: u16, got: &mut Got) -> Result<Index, Failure> {
        let mut get = self.get(self.file(&g.index, run, step), None);
        get.max_bytes = MAX_INDEX;
        let r = self.fetch(&get)?;
        got.bytes += r.transferred;
        read_index(&r.bytes, run, step)
    }

    /// The last run whose last file is there, with the index of that file.
    fn newest(&self, g: &Grid, got: &mut Got) -> Result<(i64, Index), Failure> {
        let last = *g.steps.last().ok_or(Failure::new("bad_mapping"))?;
        let ready = seconds(&g.ready_after).unwrap_or(0) as i64;
        let from = (self.now - ready).div_euclid(HOUR);
        let wanted = |h: &i64| g.runs.iter().any(|r| i64::from(*r) == h.rem_euclid(24));
        let runs = (0..24 * TRIES as i64).map(|n| from - n).filter(wanted);
        for run in runs.take(TRIES).map(|h| h * HOUR) {
            match self.index(g, run, last, got) {
                Err(f) if f.code.as_deref() == Some("http_404") => {}
                other => return Ok((run, other?)),
            }
        }
        Err(NetError::Http(404).into())
    }

    fn field(&self, url: &str, (from, len): (u64, u64), got: &mut Got) -> Result<Field, Failure> {
        let part = |a: u64, b: u64, got: &mut Got| {
            let r = self.fetch(&Get {
                range: Some((from + a, from + b - 1)),
                max_bytes: b - a,
                ..self.get(url.to_owned(), None)
            })?;
            got.bytes += r.transferred;
            if got.bytes > MAX_RUN {
                return Err(Failure::new("too_large"));
            }
            Ok(r.bytes)
        };
        let read = |data: &[u8]| grib::read(data, |h| grid::rows(h.north, h.step[1], self.d.bbox));
        // The rows go from the north, all of about the same length; those of
        // snow are longer there.
        let mut share = (90.0 - self.d.bbox[1]) / 180.0 + 0.05;
        let mut data = Vec::new();
        loop {
            let have = data.len() as u64;
            let to = match share < MOST {
                true => ((len as f64 * share) as u64).clamp(have + 1, len),
                false => len,
            };
            data.extend(part(have, to, got)?);
            match read(&data) {
                Err(GribError::Short) if to < len => share += 0.2,
                field => return field.map_err(|e| FormatError::from(e).into()),
            }
        }
    }

    pub(super) fn model(&self, g: &Grid, old: Option<&str>) -> Result<Got, Failure> {
        let mut got = Got::default();
        let (run, last) = self.newest(g, &mut got)?;
        let mark = Validators {
            made_by: made_by(self.d)?,
            urls: vec![(Some(run.to_string()), None)],
        };
        let mark = serde_json::to_string(&mark).map_err(|_| Failure::new("internal"))?;
        if old == Some(&mark) {
            got.not_modified = true;
            return Ok(got);
        }
        got.observed = Some(run);
        got.validators = Some(mark);
        let mut last = Some(last);
        // Of sums: the values and the time of the step before.
        let mut before: HashMap<&str, (i64, Vec<Vec<f64>>)> = HashMap::new();
        for step in &g.steps {
            let index = match last.take_if(|_| Some(step) == g.steps.last()) {
                Some(i) => i,
                None => self.index(g, run, *step, &mut got)?,
            };
            let at = run + i64::from(*step) * HOUR;
            let template = self.r.urls.first().ok_or(Failure::new("no_request"))?;
            let url = self.file(template, run, *step);
            // Those others are counted from.
            let mut parts: HashMap<&str, Field> = HashMap::new();
            let is_part = |id: &String| {
                let mut of = g.fields.iter().filter_map(|f| f.derived.as_ref());
                of.any(|d| d.of.contains(id))
            };
            for f in &g.fields {
                let mut fields = Vec::new();
                if f.derived.is_some() {
                    let made = derive(f, g, &parts);
                    fields.push(made.ok_or(Failure::new("bad_mapping"))?);
                }
                for (param, code) in f.params.iter().zip(&f.codes) {
                    let place = [param].into_iter().chain(&f.or).find_map(|p| index.get(p));
                    let place = *place.ok_or(Failure::new("no_records"))?;
                    let field = self.field(&url, place, &mut got)?;
                    let h = &field.head;
                    let fits = match h.from {
                        None => !f.lasts(),
                        Some(from) if f.sum => from == run && !h.peak,
                        Some(from) => f.peak && h.peak && (run..at).contains(&from),
                    };
                    if h.code != *code || (h.run, h.at) != (run, at) || !fits {
                        return Err(Failure::new("another_field"));
                    }
                    fields.push(field);
                }
                self.cut(f, (run, at), &fields, &mut before, &mut got)?;
                if is_part(&f.id) {
                    parts.extend(fields.pop().map(|x| (f.id.as_str(), x)));
                }
            }
        }
        Ok(got)
    }

    /// One answer with the whole world at one time.
    pub(super) fn nowcast(&self, g: &Grid, n: &GridNow, old: Option<&str>) -> Result<Got, Failure> {
        let bad = || Failure::new("bad_format");
        let made_by = made_by(self.d)?;
        let old: Option<Validators> = old.and_then(|t| serde_json::from_str(t).ok());
        let old = old.filter(|o| o.made_by == made_by);
        let url = self.r.urls.first().ok_or(Failure::new("no_request"))?;
        let asked = self.get(self.url(url), old.as_ref().and_then(|o| o.urls.first()));
        let r = self.fetch(&asked)?;
        let mut got = Got {
            bytes: r.transferred,
            not_modified: r.not_modified,
            ..Got::default()
        };
        if got.not_modified {
            return Ok(got);
        }
        let v: Value = serde_json::from_slice(&r.bytes).map_err(|_| bad())?;
        let time = |name: &str| v[name].as_str().and_then(crate::time::iso).ok_or_else(bad);
        let (run, at) = (time(&n.observed)?, time(&n.at)?);
        if at < run || run > self.now + HOUR {
            return Err(Failure::new("another_run"));
        }
        let (columns, rows) = (
            (360.0 / n.step).round() as usize,
            (180.0 / n.step).round() as usize + 1,
        );
        let mut values = vec![f64::NAN; columns * rows];
        for p in v[&n.records].as_array().ok_or_else(bad)? {
            let part = |i: usize| p[i].as_f64().ok_or_else(bad);
            let (lon, lat, value) = (part(0)?, part(1)?, part(2)?);
            if !(-180.0..=360.0).contains(&lon) || !(-90.0..=90.0).contains(&lat) {
                return Err(bad());
            }
            let column = ((lon + 180.0) / n.step).round() as usize % columns;
            let row = ((90.0 - lat) / n.step).round() as usize;
            values[row * columns + column] = value;
        }
        // A part of the world would pass for a world without anything in the rest of it.
        if values.iter().any(|v| v.is_nan()) {
            return Err(Failure::new("no_records"));
        }
        for (row, line) in values.chunks_mut(columns).enumerate() {
            let lat = 90.0 - row as f64 * n.step;
            if n.wrong.iter().any(|[a, b]| (*a..=*b).contains(&lat)) {
                line.fill(f64::NAN);
            }
        }
        let field = Field {
            head: Head {
                code: [0; 3],
                run,
                at,
                from: None,
                peak: false,
                columns,
                rows,
                west: -180.0,
                north: 90.0,
                step: [n.step; 2],
            },
            values,
        };
        let f = g.fields.first().ok_or(Failure::new("bad_mapping"))?;
        self.cut(f, (run, at), &[field], &mut HashMap::new(), &mut got)?;
        got.observed = Some(run);
        if r.etag.is_some() || r.last_modified.is_some() {
            let v = Validators {
                made_by,
                urls: vec![(r.etag, r.last_modified)],
            };
            got.validators = serde_json::to_string(&v).ok();
        }
        Ok(got)
    }

    /// Makes the stored parts of a field.
    fn cut<'g>(
        &self,
        f: &'g GridField,
        (run, at): (i64, i64),
        fields: &[Field],
        before: &mut HashMap<&'g str, (i64, Vec<Vec<f64>>)>,
        got: &mut Got,
    ) -> Result<(), Failure> {
        let step = fields.first().map(|x| x.head.step);
        let step = step.ok_or(Failure::new("bad_mapping"))?;
        let mut sums = Vec::new();
        let (from, old) = match before.remove(f.id.as_str()) {
            Some((t, old)) => (t, Some(old)),
            None if f.sum => (run, None),
            None => (fields[0].head.from.unwrap_or(at), None),
        };
        for (n, (part, bbox)) in grid::parts(self.d.bbox).into_iter().enumerate() {
            let windows = fields.iter().map(|x| grid::window(x, bbox));
            let mut windows = windows
                .collect::<Option<Vec<_>>>()
                .ok_or(Failure::new("outside"))?;
            let w = &mut windows[0];
            let (west, north, columns, rows) = (w.west, w.north, w.columns, w.rows);
            if f.sum {
                let now = w.values.clone();
                if let Some(old) = old.as_ref().and_then(|o| o.get(n)) {
                    // Rounded each by itself: a sum may seem to grow less.
                    let grown = w.values.iter_mut().zip(old);
                    grown.for_each(|(v, o)| *v = if v.is_nan() { *v } else { (*v - o).max(0.0) });
                }
                sums.push(now);
            }
            if windows
                .iter()
                .any(|w| (w.columns, w.rows) != (columns, rows))
            {
                return Err(Failure::new("another_field"));
            }
            let body = Body {
                run,
                at,
                from,
                west,
                north,
                step,
                columns,
                rows,
                precision: f.precision,
                planes: windows.iter().map(|w| grid::pack(&w.values, f)).collect(),
            };
            got.tiles.push(Item {
                id: grid::item_id(&f.id, at, part),
                category: None,
                until: None,
                bounds: body.bounds(),
                names: grid::MEDIA.into(),
                body: body.encode(),
            });
            got.read += 1;
        }
        if f.sum {
            before.insert(&f.id, (at, sums));
        }
        Ok(())
    }

    /// The first field of the newest run: enough to see that it can be read.
    pub(super) fn try_model(&self, g: &Grid) -> Result<Got, Failure> {
        let mut got = Got::default();
        let (run, index) = self.newest(g, &mut got)?;
        let template = self.r.urls.first().ok_or(Failure::new("no_request"))?;
        let step = g.steps.last().copied().unwrap_or_default();
        let param = g.fields.first().and_then(|f| f.params.first());
        let place = param.and_then(|p| index.get(p));
        let place = *place.ok_or(Failure::new("no_records"))?;
        self.field(&self.file(template, run, step), place, &mut got)?;
        got.read = 1;
        Ok(got)
    }
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
