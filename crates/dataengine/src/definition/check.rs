//! What is wrong with a description, in words for the administrator.

use super::*;
use crate::formats::wms;
use std::collections::BTreeSet;

pub const LANGS: [&str; 3] = ["kk", "ru", "en"];
/// Answer after decompression.
pub const MAX_BYTES: u64 = 100_000_000;
/// The same for a source that says it needs more.
const MOST_BYTES: u64 = 2 * MAX_BYTES;
const GROUPS: [&str; 5] = ["services", "transport", "nature", "live", "other"];
/// Days of pictures kept of one source.
pub const MAX_KEEP: u32 = 200;
const YEAR: u64 = 366 * 86400;

type Check<T = ()> = Result<T, String>;

/// `90s`, `15m`, `6h`, `30d` in seconds.
pub fn seconds(text: &str) -> Option<u64> {
    let unit = match text.chars().last()? {
        's' => 1,
        'm' => 60,
        'h' => 3600,
        'd' => 86400,
        _ => return None,
    };
    let digits = &text[..text.len() - 1];
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u64>().ok()?.checked_mul(unit)
}

pub fn slug(s: &str, max: usize) -> bool {
    (1..=max).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// Of a source: it is a part of addresses and a name of a file.
pub fn source_id(s: &str) -> bool {
    slug(s, 48) && !s.contains('_') && !s.starts_with('-')
}

fn text(what: &str, s: &str, max: usize) -> Check {
    if s.chars().count() > max {
        return Err(format!("{what}: longer than {max} characters"));
    }
    if s.chars().any(|c| c.is_control() && c != '\n') {
        return Err(format!("{what}: control characters"));
    }
    Ok(())
}

fn names(what: &str, n: &Names, max: usize, required: bool, all: bool) -> Check {
    if required && !n.values().any(|v| !v.trim().is_empty()) {
        return Err(format!("{what}: empty"));
    }
    for (lang, v) in n {
        if !slug(lang, 8) {
            return Err(format!("{what}: a wrong language"));
        }
        text(what, v, max)?;
    }
    if all && (required || !n.is_empty()) {
        for l in LANGS {
            if n.get(l).is_none_or(|v| v.trim().is_empty()) {
                return Err(format!("{what}: no text for {l}"));
            }
        }
    }
    Ok(())
}

fn color(what: &str, s: &str) -> Check {
    let ok = s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit());
    ok.then_some(())
        .ok_or_else(|| format!("{what}: not a color like #1c7ed6"))
}

pub fn bbox(b: &[f64; 4]) -> bool {
    let [w, s, e, n] = *b;
    (-180.0..=180.0).contains(&w)
        && (-180.0..=180.0).contains(&e)
        && (-90.0..=90.0).contains(&s)
        && (-90.0..=90.0).contains(&n)
        && w < e
        && s < n
}

/// Host of an address, with the port, in lower case.
pub fn host(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let host = rest.split(['/', '?', '#']).next()?;
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

fn url(u: &str, internal: bool) -> Check {
    if u.len() > 4000 || u.bytes().any(|b| b <= b' ' || b == 0x7f) {
        return Err("address: too long, or has spaces".into());
    }
    if !(u.starts_with("https://") || internal && u.starts_with("http://")) {
        return Err("address: only https; http only for internal sources".into());
    }
    let host = host(u).ok_or("address: no host")?;
    if host.contains(['@', '{', '}', '\\']) {
        return Err("address: a wrong host".into());
    }
    let mut rest = u;
    while let Some(at) = rest.find('{') {
        let tail = &rest[at + 1..];
        let end = tail.find('}').ok_or("address: an unclosed {")?;
        let known = [
            "west", "south", "east", "north", "since", "day", "key", "z", "x", "y", "date", "hour",
            "step", "lat", "lon", "model",
        ];
        if !known.contains(&&tail[..end]) {
            return Err(format!("address: unknown {{{}}}", &tail[..end]));
        }
        rest = &tail[end + 1..];
    }
    Ok(())
}

impl Request {
    /// `fixed`: `{day}` has a value without the window.
    fn check(&self, internal: bool, fixed: bool) -> Check {
        if self.urls.is_empty() || self.urls.len() > 40 {
            return Err("request: from 1 to 40 addresses".into());
        }
        for u in &self.urls {
            url(u, internal)?;
        }
        let since = self.urls.iter().any(|u| moves(u));
        match &self.window {
            Some(w) if seconds(w).is_none_or(|s| s == 0 || s > 10 * YEAR) => {
                return Err("window: not a duration like 30d".into());
            }
            None if since && !fixed => return Err("window: needed for {since} and {day}".into()),
            _ => {}
        }
        if self.headers.len() > 16 {
            return Err("headers: more than 16".into());
        }
        let own = [
            "host",
            "connection",
            "content-length",
            "transfer-encoding",
            "user-agent",
            "accept-encoding",
            "range",
            "if-none-match",
            "if-modified-since",
            "proxy-authorization",
        ];
        for h in self.headers.keys().chain(&self.key_header) {
            let token = (1..=64).contains(&h.len())
                && h.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b));
            if !token || own.contains(&h.to_ascii_lowercase().as_str()) {
                return Err(format!("headers: {h:.64} cannot be set"));
            }
        }
        for v in self.headers.values() {
            if v.len() > 1000 || !v.bytes().all(|b| (b' '..0x7f).contains(&b)) {
                return Err("headers: a wrong value".into());
            }
        }
        if self.format.together() && self.paging.is_some() {
            return Err("paging: not for bulletins".into());
        }
        if let Some(p) = &self.paging {
            let name = (1..=64).contains(&p.param.len())
                && p.param
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.$".contains(&b));
            if !name || p.step == 0 {
                return Err("paging: a wrong parameter or step".into());
            }
            if p.max_pages == 0 || p.max_pages as usize * self.urls.len() > 1000 {
                return Err("paging: from 1 to 1000 requests".into());
            }
        }
        if self.max_bytes.is_some_and(|m| m == 0 || m > MOST_BYTES) {
            return Err("max_bytes: 200 MB is the most".into());
        }
        if let Some(l) = &self.listen {
            if l.topic.is_empty() || l.topic.len() > 200 || l.topic.chars().any(char::is_control) {
                return Err("listen: topic: up to 200 characters".into());
            }
            if seconds(&l.time).is_none_or(|s| !(1..=60).contains(&s)) {
                return Err("listen: time: from 1s to 60s".into());
            }
            if self.format != Format::Json || self.paging.is_some() || !self.headers.is_empty() {
                return Err("listen: only for json, without paging and headers".into());
            }
        }
        Ok(())
    }

    /// Whether the key has a place to go.
    pub fn takes_key(&self) -> bool {
        self.key_header.is_some() || self.urls.iter().any(|u| u.contains("{key}"))
    }
}

impl SameEvent {
    fn check(&self, m: &Mapping, shape: Shape) -> Check {
        if !slug(&self.group, 48) {
            return Err("same_event: group: only a-z, 0-9, - and _".into());
        }
        if shape != Shape::Point {
            return Err("same_event: only for points".into());
        }
        if !(1..=3600).contains(&self.within_seconds) {
            return Err("same_event: within_seconds: from 1 to 3600".into());
        }
        let km = self.within_km;
        if !(km > 0.0 && km <= 500.0) {
            return Err("same_event: within_km: up to 500".into());
        }
        for (prop, by) in &self.within {
            if !m.props.iter().any(|p| p.id == *prop) || !by.is_finite() || *by < 0.0 {
                return Err(format!("same_event: within: {prop:.64}"));
            }
        }
        Ok(())
    }
}

impl Event {
    fn check(&self, m: &Mapping, shape: Shape) -> Check {
        if shape == Shape::Raster {
            return Err("event: pictures have no events".into());
        }
        let Some(s) = &self.severity else {
            return Ok(());
        };
        if !m.props.iter().any(|p| p.id == s.path) {
            return Err(format!("event: severity: no prop {:.64}", s.path));
        }
        let ascending = s
            .steps
            .is_sorted_by(|(a, low), (b, high)| a < b && low < high);
        let ok = (1..=Level::ALL.len()).contains(&s.steps.len())
            && s.steps.iter().all(|(from, _)| from.is_finite())
            && ascending;
        if !ok {
            return Err("event: severity: 1 to 3 steps, values and levels ascending".into());
        }
        let last = s.steps.last().map_or(0.0, |(from, _)| *from);
        if s.below.is_some_and(|end| !end.is_finite() || end <= last) {
            return Err("event: severity: below goes after the last step".into());
        }
        Ok(())
    }
}

impl Grid {
    fn check(&self, internal: bool) -> Check {
        let bad = |s: &str| Err(format!("grid: {s}"));
        if let Some(n) = &self.now {
            n.check(self)?;
        } else {
            self.check_runs(internal)?;
        }
        if self.min_zoom > self.max_zoom || self.max_zoom > 10 {
            return bad("zooms: up to 10");
        }
        if !(1..=16).contains(&self.fields.len()) || !(1..=16).contains(&self.layers.len()) {
            return bad("1 to 16 fields and layers");
        }
        let mut ids = BTreeSet::new();
        for (n, f) in self.fields.iter().enumerate() {
            let before = &self.fields[..n];
            if !slug(&f.id, 32) || !ids.insert(&f.id) {
                return bad("a wrong or repeated field");
            }
            let param = |p: &String| {
                (1..=16).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphanumeric())
            };
            if let Some(of) = &f.derived {
                of.check(f, before)?;
            } else if self.now.is_some() {
                let own = f.params.is_empty() && f.codes.is_empty() && f.or.is_empty();
                if !own || f.lasts() || f.extra {
                    return bad("params: not for one answer with one time");
                }
            } else if ![1, 2].contains(&f.params.len())
                || f.codes.len() != f.params.len()
                || !f.params.iter().chain(&f.or).all(param)
            {
                return bad("params: one or two, each with its code");
            }
            if f.lasts() && f.params.len() != 1 || f.sum && f.peak {
                return bad("sum, peak: one of them, not of a vector");
            }
            if !f.or.is_empty() && f.params.len() != 1 || f.or.len() > 4 {
                return bad("or: up to 4 names, not of a vector");
            }
            text("unit", &f.unit, 16)?;
            let numbers = [f.scale, f.offset, f.precision];
            if numbers.iter().any(|v| !v.is_finite() || v.abs() > 1e9) || f.precision < 1e-6 {
                return bad("scale, offset, precision");
            }
        }
        let mut layers = BTreeSet::new();
        for l in &self.layers {
            if !slug(&l.id, 15) || !layers.insert(&l.id) || !slug(&l.icon, 48) {
                return bad("a wrong or repeated layer");
            }
            if !ids.contains(&l.field) {
                return bad("a layer of no field");
            }
            color("grid", &l.color)?;
            for (_, c) in &l.bands {
                let ends = l.smooth && c.len() == 9 && c.is_ascii();
                let faint = ends && c[7..].bytes().all(|b| b.is_ascii_hexdigit());
                color("grid", if faint { &c[..7] } else { c })?;
            }
            if l.smooth && (l.bands.len() < 2 || l.open || self.now.is_none()) {
                return bad("smooth: from one color to another, and only with now");
            }
            if !(1..=32).contains(&l.bands.len())
                || l.bands.iter().any(|b| !b.0.is_finite())
                || !l.bands.is_sorted_by(|a, b| a.0 < b.0)
            {
                return bad("bands: 1 to 32, ascending");
            }
        }
        Ok(())
    }

    fn check_runs(&self, internal: bool) -> Check {
        let bad = |s: &str| Err(format!("grid: {s}"));
        url(&self.index, internal)?;
        let hours: BTreeSet<_> = self.runs.iter().collect();
        if hours.is_empty() || hours.len() != self.runs.len() || self.runs.iter().any(|h| *h > 23) {
            return bad("runs: different hours of a day");
        }
        if seconds(&self.ready_after).is_none_or(|s| s > 2 * 86400) {
            return bad("ready_after: up to 2d");
        }
        let steps = &self.steps;
        if !(1..=64).contains(&steps.len())
            || !steps.is_sorted_by(|a, b| a < b)
            || steps[0] == 0
            || steps.iter().any(|s| *s > 400)
        {
            return bad("steps: 1 to 64 ascending hours, up to 400");
        }
        if self.hours.is_some_and(|h| h < steps[0]) {
            return bad("hours: before the first step");
        }
        Ok(())
    }

    /// Id of a layer in the catalogue. Ids of sources have no `_`.
    pub fn layer_id(source: &str, layer: &GridLayer) -> String {
        format!("{source}_{}", layer.id)
    }
}

impl GridNow {
    fn check(&self, g: &Grid) -> Check {
        let whole = |v: f64| v.is_finite() && (v - v.round()).abs() < 1e-9;
        let runs = !g.index.is_empty() || !g.runs.is_empty() || !g.steps.is_empty();
        if runs || !g.ready_after.is_empty() || g.hours.is_some() || g.fields.len() != 1 {
            return Err("grid: now: one field, without index, runs and steps".into());
        }
        if !(0.25..=10.0).contains(&self.step) || !whole(180.0 / self.step) {
            return Err("grid: now: step: a part of 180 degrees from 0.25 to 10".into());
        }
        if self.wrong.len() > 8 || self.wrong.iter().any(|[a, b]| a >= b) {
            return Err("grid: now: wrong: up to 8 pairs of latitudes".into());
        }
        for (what, path) in [
            ("records", &self.records),
            ("observed", &self.observed),
            ("at", &self.at),
        ] {
            if path.is_empty() || path.len() > 100 {
                return Err(format!("grid: now: {what}: a name"));
            }
        }
        Ok(())
    }
}

impl Planned {
    fn check(&self, m: &Mapping, categories: &BTreeSet<&str>) -> Check {
        let prop = |id: &String| m.props.iter().any(|p| p.id == *id);
        if !prop(&self.at) || !prop(&self.precision) {
            return Err("planned: at, precision: ids of props".into());
        }
        if self.precisions.is_empty() || self.precisions.len() > 64 {
            return Err("planned: precisions: what the values mean".into());
        }
        if !self.over.iter().all(|c| categories.contains(c.as_str())) {
            return Err("planned: over: categories".into());
        }
        Ok(())
    }
}

impl DerivedField {
    fn check(&self, f: &GridField, before: &[GridField]) -> Check {
        let part = |id: &String| {
            before.iter().any(|b| {
                // Where the parts are not downloaded, this one is not either.
                b.id == *id && b.params.len() == 1 && !b.lasts() && (f.extra || !b.extra)
            })
        };
        let count = match self.rule {
            Rule::RelativeHumidity => 2,
        };
        let own = f.params.is_empty() && f.codes.is_empty() && f.or.is_empty() && !f.lasts();
        if !own || self.of.len() != count || !self.of.iter().all(part) {
            return Err("grid: derived: only of plain fields before it, without params".into());
        }
        Ok(())
    }
}

impl Raster {
    /// `file`: the pictures come only that way, and it has limits of its own.
    fn check(&self, bbox: [f64; 4], file: bool) -> Check {
        text("raster", &self.layer, 500)?;
        text("raster", &self.style, 200)?;
        if self.layer.is_empty() || self.also.len() > 8 {
            return Err("raster: no layer, or more than 8 others".into());
        }
        for l in &self.also {
            text("raster", l, 500)?;
        }
        for (day, read) in [
            (&self.day, self.fixed_day()),
            (&self.since, self.first_day()),
        ] {
            if day.is_some() && read.is_none() {
                return Err("raster: day, since: a date like 2004-08-01".into());
            }
        }
        if self.keep.is_some_and(|k| !(2..=MAX_KEEP).contains(&k)) {
            return Err(format!("raster: keep: 2 to {MAX_KEEP}"));
        }
        if file && self.detail.is_none() {
            if self.min_zoom > self.max_zoom || self.max_zoom > 22 {
                return Err("raster: zooms".into());
            }
            return Ok(());
        }
        wms::tiles(self, bbox).map_err(|e| format!("raster: {e}"))?;
        Ok(())
    }
}

impl Cells {
    fn check(&self, d: &Definition) -> Check {
        let bad = |what: &str| Err(format!("cells: {what}"));
        let all = crate::cells::RESOLUTIONS;
        if !all.contains(&self.resolution) {
            return bad(&format!("resolution: {} to {}", all.start(), all.end()));
        }
        let steady = |r: &Request| {
            r.format == Format::Geopackage
                && r.urls.len() == 1
                && r.paging.is_none()
                && !r.urls.iter().any(|u| u.contains('{'))
        };
        if !d.request.as_ref().is_none_or(steady) {
            return bad("only for one fixed address of the format geopackage");
        }
        if d.shape != Shape::Area || d.kind != Kind::Reference {
            return bad("the shape is area and the kind is reference");
        }
        let m = &d.mapping;
        let path = self.path(d);
        let own = path.is_some() && m.props.len() == 1 && m.props[0].scale.is_none();
        if !own || m.id.is_none() || m.classes.as_ref().is_some_and(|c| Some(&*c.path) != path) {
            return bad("the mapping has an id, one prop without a scale and classes of it");
        }
        // Cells have nothing else, and it would be lost without a word.
        let known = Mapping {
            records: m.records.clone(),
            id: m.id.clone(),
            props: m.props.clone(),
            classes: m.classes.clone(),
            ..Mapping::default()
        };
        if *m != known || d.event.is_some() || d.statistics.is_some() || d.dedupe_metres.is_some() {
            return bad("no names, times, filters, events or statistics");
        }
        Ok(())
    }
}

impl Statistics {
    fn check(&self, d: &Definition, all: bool) -> Check {
        let bad = |what: &str| Err(format!("statistics: {what}"));
        let made = self.territories == Territories::Regions;
        let countries = self.territories == Territories::Countries;
        let (format, key) = match self.territories {
            Territories::Kato => (Format::Xlsx, "kato"),
            Territories::Countries => (Format::Csv, "iso"),
            Territories::Regions => (Format::Geojson, "iso"),
        };
        let r = d.request.as_ref().filter(|r| r.format == format);
        let steady = |r: &&Request| r.paging.is_none() && !r.urls.iter().any(|u| u.contains('{'));
        let addresses = match r.filter(steady) {
            Some(r) if !made => r.urls.len(),
            None if made && d.request.is_none() => self.tables.len(),
            None if made => return bad("regions of the world come as a file"),
            _ => return bad("only for fixed addresses of the format xlsx, of countries csv"),
        };
        if addresses != self.tables.len() || self.derived.len() > 32 {
            return bad("a table for each address");
        }
        if d.shape != Shape::Area || d.kind != Kind::Reference {
            return bad("the shape is area and the kind is reference");
        }
        if (countries || made) && !self.derived.is_empty() {
            return bad("nothing is counted for countries");
        }
        let mut ids = BTreeSet::from([key, "year"]);
        for t in &self.tables {
            let id = &t.id;
            if !ids.insert(id) || !d.mapping.props.iter().any(|p| p.id == *id) {
                return bad(&format!("a repeated table or one without a prop: {id:.64}"));
            }
            text("sheet", &t.sheet, 100)?;
            if !t.page.is_empty() {
                url(&t.page, false)?;
            }
            for s in t.under.iter().chain(&t.row) {
                text("under, row", s, 300)?;
            }
            let fits = match t.layout {
                Layout::Years => true,
                _ if countries || made => false,
                Layout::Across => t.row.is_some(),
                Layout::List => t.under.is_some(),
            };
            if !fits || !(1900..2100).contains(&t.from) || t.decimals > 6 {
                return bad(&format!("a wrong table {id:.64}"));
            }
            names("about", &t.about, 2000, false, all)?;
        }
        for n in &self.derived {
            let table = |id: &str| self.tables.iter().any(|t| t.id == id);
            let people = n.per == Per::Area || table("population");
            if !slug(&n.id, 64) || !ids.insert(&n.id) || !table(&n.of) || !people {
                return bad(&format!("a wrong number {:.64}", n.id));
            }
            if !(n.times.is_finite() && n.times > 0.0) || n.decimals > 6 {
                return bad("times");
            }
            text("unit", &n.unit, 40)?;
            names("names", &n.names, 200, true, all)?;
            names("about", &n.about, 2000, true, all)?;
        }
        Ok(())
    }
}

impl Definition {
    pub fn builtin(name: &str, toml: &str) -> Check<Self> {
        let d: Self = toml::from_str(toml).map_err(|e| e.to_string())?;
        if d.id != name {
            return Err("the name of the file is not the id".into());
        }
        d.check(true)?;
        Ok(d)
    }

    /// Everything but the mapping: enough to look at an answer.
    pub fn check_request(&self) -> Check {
        if !source_id(&self.id) {
            return Err("id: only a-z, 0-9 and -, up to 48".into());
        }
        if !bbox(&self.bbox) {
            return Err("bbox: west, south, east, north in degrees".into());
        }
        if let Some(r) = &self.request {
            let fixed = self.raster.as_ref().is_some_and(|r| r.day.is_some());
            r.check(self.internal, fixed)?;
            let now = self.grid.as_ref().is_some_and(|g| g.now.is_some());
            let whole = now && r.format == Format::Json;
            let pictures = matches!(r.format, Format::Wms | Format::Grib2) || whole;
            if pictures != (self.shape == Shape::Raster) {
                return Err("shape: raster goes with wms and grib2".into());
            }
            if now != whole || (r.format == Format::Grib2) != (self.grid.is_some() && !now) {
                return Err("grid: only and always for grib2, `now` for json".into());
            }
        }
        let drawn = self.raster.is_some() || self.grid.is_some();
        if (self.shape == Shape::Raster) != drawn && self.has_data() {
            return Err("raster: only and always for the shape raster".into());
        }
        if let Some(g) = &self.grid {
            if self.raster.is_some() {
                return Err("raster: not together with grid".into());
            }
            g.check(self.internal)?;
            // The key of the source is sent there too.
            let urls = self.request.iter().flat_map(|r| &r.urls);
            if g.now.is_none()
                && urls.clone().next().is_some()
                && !urls.clone().any(|u| host(u) == host(&g.index))
            {
                return Err("grid: the index is on another host".into());
            }
            // Ids of layers have 64 characters at most.
            if self.id.len() > 48 {
                return Err("id: up to 48 characters for a source of a model".into());
            }
        }
        if let Some(r) = &self.raster {
            r.check(self.bbox, self.request.is_none())?;
        }
        Ok(())
    }

    /// `false` for the records which only explain why there is no source.
    pub fn has_data(&self) -> bool {
        matches!(self.readiness, Readiness::Ready | Readiness::NeedsKey)
    }

    /// `all`: every text in three languages.
    pub fn check(&self, all: bool) -> Check {
        self.check_request()?;
        names("names", &self.names, 200, true, all)?;
        names("about", &self.about, 4000, false, all)?;
        names("nothing", &self.nothing, 200, false, all)?;
        let explain = self.readiness != Readiness::Ready;
        names("reason", &self.reason, 2000, explain, all)?;
        if self.readiness == Readiness::NeedsKey
            && !self.request.as_ref().is_some_and(Request::takes_key)
        {
            return Err("request: no place for the key".into());
        }

        text("license", &self.license.id, 100)?;
        text("license", &self.license.attribution, 1000)?;
        text("license", &self.license.notice, 10_000)?;
        if self.license.id.trim().is_empty() || self.license.attribution.trim().is_empty() {
            return Err("license: id and attribution are needed".into());
        }
        let page = &self.license.url;
        if !page.is_empty() && !page.starts_with("https://") && !page.starts_with("http://") {
            return Err("license: a wrong address".into());
        }

        if !GROUPS.contains(&self.group.as_str()) {
            return Err(format!("group: one of {}", GROUPS.join(", ")));
        }
        if !slug(&self.theme, 48) || !slug(&self.icon, 48) {
            return Err("theme, icon: only a-z, 0-9, - and _".into());
        }
        color("color", &self.color)?;
        if self.min_zoom > 22 {
            return Err("min_zoom: 22 is the most".into());
        }
        if self
            .dedupe_metres
            .is_some_and(|m| !(0.0..=10_000.0).contains(&m))
        {
            return Err("dedupe_metres: from 0 to 10000".into());
        }

        if let Some(p) = &self.page {
            let rest = p.replacen("{id}", "", 1);
            if rest.len() == p.len() || !rest.starts_with("https://") {
                return Err("page: an https address with one {id}".into());
            }
            url(&rest, false).map_err(|_| "page: a wrong address")?;
            if rest.contains('{')
                || !p
                    .split_once("{id}")
                    .is_some_and(|(b, _)| host(b) == host(p))
            {
                return Err("page: {id} only after the host".into());
            }
        }
        if let Some(e) = &self.event {
            e.check(&self.mapping, self.shape)?;
            if self.statistics.is_some() {
                return Err("event: statistics have no events".into());
            }
        }
        if let Some(s) = &self.same_event {
            s.check(&self.mapping, self.shape)?;
        }
        if let Some(c) = &self.cells {
            c.check(self)?;
        }
        // An administrator describes objects; these are read by the program.
        if self.live.is_some() && (!all || self.request.is_none()) {
            return Err("live: only for built-in sources with a request".into());
        }
        if let Some(s) = &self.statistics {
            s.check(self, all)?;
        } else if self
            .request
            .as_ref()
            .is_some_and(|r| r.format == Format::Xlsx)
        {
            return Err("xlsx: only for tables of statistics".into());
        }

        let time = |what: &str, s: &str| match seconds(s) {
            Some(v) if (1..=10 * YEAR).contains(&v) => Ok(v),
            _ => Err(format!("{what}: not a duration like 15m, 6h or 30d")),
        };
        let every = time("every", &self.schedule.every)?;
        time("fresh_for", &self.schedule.fresh_for)?;
        let least = time("at_least", &self.schedule.at_least)?;
        // Our own services may be asked more often than somebody else's.
        let floor = if self.internal { 5 } else { 60 };
        if least < floor {
            return Err(format!("at_least: not less than {floor}s"));
        }
        if every < least {
            return Err("every: less than at_least".into());
        }

        let mut ids = BTreeSet::new();
        for c in &self.categories {
            if !slug(&c.id, 64) || !ids.insert(c.id.as_str()) {
                return Err(format!("categories: a wrong or repeated id {:.64}", c.id));
            }
            names("categories", &c.names, 200, true, all)?;
            if let Some(c) = &c.color {
                color("categories", c)?;
            }
            if c.size.is_some_and(|s| s == 0 || s > 100) {
                return Err("categories: size from 1 to 100".into());
            }
        }
        if ids.len() > 500 || self.legend.len() > 100 {
            return Err("too many categories or legend entries".into());
        }
        for l in &self.legend {
            color("legend", &l.color)?;
            names("legend", &l.names, 200, true, all)?;
        }
        if let Some(g) = &self.grid {
            for f in &g.fields {
                names("grid", &f.names, 200, true, all)?;
            }
            for l in &g.layers {
                names("grid", &l.names, 200, true, all)?;
            }
        }
        if let Some(p) = &self.planned {
            p.check(&self.mapping, &ids)?;
        }
        self.check_mapping(&ids, all)
    }

    fn check_mapping(&self, categories: &BTreeSet<&str>, all: bool) -> Check {
        let m = &self.mapping;
        let known = |c: &str| c == "other" || categories.is_empty() || categories.contains(c);
        let classes = m.classes.iter().flat_map(|c| c.steps.iter().map(|s| &s.1));
        for c in m.category_values.values().chain(classes) {
            if !known(c) {
                return Err(format!("mapping: no category {c:.64}"));
            }
        }
        if let Some(c) = &m.classes
            && (c.steps.is_empty()
                || c.steps.iter().any(|s| !s.0.is_finite())
                || !c.steps.is_sorted_by(|a, b| a.0 < b.0))
        {
            return Err("mapping: classes have to ascend".into());
        }
        let gone = m.gone_after.as_deref();
        if gone.is_some_and(|t| seconds(t).is_none_or(|s| s == 0 || s > YEAR)) {
            return Err("mapping: gone_after: not a duration like 20m".into());
        }
        if m.props.len() > 64 {
            return Err("mapping: more than 64 props".into());
        }
        if m.missing.len() > 16 || m.missing.iter().any(|v| v.len() > 64) {
            return Err("mapping: missing has more than 16 values or a long one".into());
        }
        if m.notable.as_ref().is_some_and(|n| !n.from.is_finite()) {
            return Err("mapping: notable: a wrong number".into());
        }
        if m.simplify.is_some_and(|s| !(1.0..=1000.0).contains(&s)) {
            return Err("mapping: simplify: 1 to 1000 metres".into());
        }
        let mut ids = BTreeSet::new();
        for p in &m.props {
            if !slug(&p.id, 64) || !ids.insert(&p.id) {
                return Err(format!("mapping: a wrong or repeated prop {:.64}", p.id));
            }
            names("props", &p.names, 200, true, all)?;
            if p.scale.is_some_and(|s| !s.is_finite()) {
                return Err("mapping: a wrong scale".into());
            }
        }
        let table = self
            .request
            .as_ref()
            .is_some_and(|r| matches!(r.format, Format::Json | Format::Csv | Format::Xml));
        let place = m.geometry.is_some()
            || m.lat_lon.is_some()
            || m.lon.is_some() && m.lat.is_some()
            || !m.address.is_empty();
        if table
            && self.has_data()
            && !place
            && self.statistics.is_none()
            && self.live.is_none()
            && self.grid.is_none()
        {
            return Err("mapping: no coordinates, geometry or address".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::definition;

    #[test]
    fn durations() {
        assert_eq!(seconds("15m"), Some(900));
        assert_eq!(seconds("30d"), Some(2_592_000));
        for bad in [
            "",
            "m",
            "-1m",
            "1.5h",
            "10",
            "1w",
            "99999999999999999999d",
            "1д",
        ] {
            assert_eq!(seconds(bad), None, "{bad}");
        }
    }

    #[test]
    fn one_language_is_enough_only_for_own_sources() {
        let d = definition("own");
        d.check(false).unwrap();
        assert!(d.check(true).is_err());
    }

    #[test]
    fn events_and_their_levels() {
        let mut d = crate::testing::definition("a");
        let old = serde_json::to_value(&d).unwrap();
        assert!(old.get("event").is_none());
        let prop = d.mapping.props[0].id.clone();
        let step = |v, l| (v, l);
        let event = |path: &str, steps: Vec<(f64, Level)>| Event {
            kind: EventKind::Fire,
            severity: Some(Severity {
                path: path.into(),
                steps,
                below: None,
            }),
        };
        let three = vec![
            step(0.0, Level::Info),
            step(50.0, Level::Warning),
            step(300.0, Level::Critical),
        ];
        let good = event(&prop, three.clone());
        d.event = Some(good.clone());
        d.check(false).unwrap();
        // The end of a scale: a broken instrument, not the worst of days.
        let mut ends = good.clone();
        for (end, fits) in [(999.9, true), (300.0, false), (f64::NAN, false)] {
            ends.severity.as_mut().unwrap().below = Some(end);
            d.event = Some(ends.clone());
            assert_eq!(d.check(false).is_ok(), fits, "{end}");
        }
        ends.severity.as_mut().unwrap().below = Some(999.9);
        assert_eq!(ends.level_of(999.8), Some(Level::Critical));
        assert_eq!(ends.level_of(999.9), None);
        d.event = Some(good.clone());
        for bad in [
            event("nothing", three.clone()),
            event(&prop, vec![]),
            event(&prop, vec![step(f64::NAN, Level::Info)]),
            event(&prop, three.iter().rev().copied().collect()),
            event(&prop, vec![step(1.0, Level::Info), step(2.0, Level::Info)]),
        ] {
            d.event = Some(bad.clone());
            assert!(d.check(false).is_err(), "{bad:?}");
        }
        let mut o = crate::Object {
            id: "a".into(),
            geometry: crate::Shape::Point([1.0, 1.0]),
            names: Names::new(),
            category: None,
            observed: None,
            until: None,
            props: BTreeMap::new(),
        };
        assert_eq!(good.level(&o), None);
        for (value, level) in [
            (serde_json::json!(-1), None),
            (serde_json::json!(0), Some(Level::Info)),
            (serde_json::json!(49.9), Some(Level::Info)),
            (serde_json::json!("50"), Some(Level::Warning)),
            (serde_json::json!(1e9), Some(Level::Critical)),
            (serde_json::json!("many"), None),
            (serde_json::json!("NaN"), None),
        ] {
            o.props.insert(prop.clone(), value.clone());
            assert_eq!(good.level(&o), level, "{value}");
        }
    }

    #[test]
    fn the_same_event_in_other_sources() {
        let mut d = definition("own");
        // Descriptions made before are read, and new ones without it look as before.
        let old = serde_json::to_value(&d).unwrap();
        assert!(old.get("same_event").is_none() && old.get("page").is_none());
        assert_eq!(serde_json::from_value::<Definition>(old).unwrap(), d);

        let prop = d.mapping.props.first().map(|p| p.id.clone());
        let same = SameEvent {
            group: "quakes".into(),
            rank: 1,
            within_seconds: 10,
            within_km: 100.0,
            within: prop.into_iter().map(|p| (p, 1.5)).collect(),
        };
        d.same_event = Some(same.clone());
        d.page = Some("https://example.org/e?id={id}&x=1".into());
        d.check(false).unwrap();
        let change: &[fn(&mut SameEvent)] = &[
            |s| s.group.clear(),
            |s| s.within_seconds = 0,
            |s| s.within_seconds = 86400,
            |s| s.within_km = f64::NAN,
            |s| s.within_km = 0.0,
            |s| s.within = [("nothing".to_owned(), 1.0)].into(),
        ];
        for (n, f) in change.iter().enumerate() {
            let mut s = same.clone();
            f(&mut s);
            d.same_event = Some(s);
            assert!(d.check(false).is_err(), "{n}");
        }
        d.same_event = None;
        for bad in [
            "https://example.org/",
            "http://example.org/{id}",
            "https://{id}.example.org/",
            "https://example.org/{id}/{id}",
            "https://example.org/{id}/{key}",
            "https://a@example.org/{id}",
            "javascript:{id}",
        ] {
            d.page = Some(bad.into());
            assert!(d.check(false).is_err(), "{bad}");
        }
    }

    #[test]
    fn wrong_descriptions() {
        let change: &[fn(&mut Definition)] = &[
            |d| d.id = "../etc".into(),
            |d| d.id = "Big".into(),
            |d| d.bbox = [10.0, 0.0, 5.0, 1.0],
            |d| d.bbox[0] = f64::NAN,
            |d| d.color = "red".into(),
            |d| d.color = "#жж".into(),
            |d| d.names.clear(),
            |d| d.license.attribution.clear(),
            |d| d.schedule.every = "30s".into(),
            |d| d.schedule.at_least = "1s".into(),
            |d| d.mapping.lon = None,
            |d| d.request.as_mut().unwrap().urls[0] = "http://example.org/".into(),
            |d| d.request.as_mut().unwrap().urls[0] = "https://a@example.org/".into(),
            |d| d.request.as_mut().unwrap().urls[0] = "https://{key}.example.org/".into(),
            |d| d.request.as_mut().unwrap().urls[0] = "https://example.org/{user}".into(),
            |d| d.request.as_mut().unwrap().urls[0] = "https://example.org/?t={since}".into(),
            |d| d.request.as_mut().unwrap().urls.clear(),
            |d| d.request.as_mut().unwrap().max_bytes = Some(MOST_BYTES + 1),
            |d| d.request.as_mut().unwrap().key_header = Some("Host".into()),
            |d| {
                let r = d.request.as_mut().unwrap();
                r.headers.insert("X-A".into(), "1\r\nX-B: 2".into());
            },
            |d| {
                d.shape = Shape::Raster;
                d.request.as_mut().unwrap().format = Format::Wms;
                d.raster = Some(Raster {
                    layer: "a".into(),
                    style: String::new(),
                    min_zoom: 0,
                    max_zoom: 12,
                    ..crate::testing::raster("r").raster.unwrap()
                });
            },
        ];
        for (i, f) in change.iter().enumerate() {
            let mut d = definition("own");
            f(&mut d);
            assert!(d.check(false).is_err(), "{i}");
        }
    }
}
