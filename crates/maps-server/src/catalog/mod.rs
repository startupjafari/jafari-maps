//! The catalogue of thematic layers: objects of the map and of sources, in
//! one form for the client.
//!
//! A layer of the map is a selection of classes and kinds from the table
//! ([`table`]) or from a theme of an administrator; a layer of a source is
//! what the data engine keeps. Who may see what is decided in
//! [`crate::shown`] before anything here.

pub mod index;
pub mod marks;
pub mod near;
pub mod overview;
mod packed;
pub mod same;
mod shapes;
pub mod table;

use crate::data::{Dataset, Source};
use crate::store::Theme;
use dataengine::definition::{Definition, Grid, GridLayer, Names, Readiness, Shape};
use dataengine::{Engine, Place, SourceState, Status};
use geocore::mercator::WorldPoint;
use geocore::{Class, Coord, Geometry, Polygon};
use index::{Columns, LayerIndex, WorldBox, intersects};
use marks::{Drawn, Group, Grouper, MAX_SHAPES, MAX_VERTICES, Window, draw};
use overview::Overview;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use table::{CategoryDef, LAYERS, LayerDef, Names3};

pub const LANGS: [&str; 3] = ["kk", "ru", "en"];
/// The map is told to be stale when its extract is older.
const MAP_FRESH_FOR: i64 = 90 * 24 * 3600;
/// Objects of a source read for one window.
const SOURCE_LIMIT: usize = 500_000;

/// Category of a kind in [`View`]: not in the layer.
const OUT: u8 = u8::MAX;
/// In the layer, without a category.
const PLAIN: u8 = u8::MAX - 1;

fn names(n: &Names3) -> Names {
    let pairs = LANGS.iter().zip(n);
    pairs.map(|(l, n)| ((*l).into(), (*n).into())).collect()
}

/// The name in a language, else in any.
fn pick(n: &Names, lang: usize) -> Option<&str> {
    let order = [LANGS[lang.min(2)], "ru", "en", "kk"];
    let known = order.iter().find_map(|l| n.get(*l));
    known.or_else(|| n.values().next()).map(String::as_str)
}

// ---------------------------------------------------------------- the map --

/// A layer of the map applied to the kinds of one dataset.
pub struct View {
    /// For each class the category of every kind.
    classes: Vec<(Class, Vec<u8>)>,
    categories: Vec<&'static CategoryDef>,
    geometry: table::Geometry,
    shape_zoom: u8,
}

fn view_of<'a>(
    categories: impl Iterator<Item = &'a CategoryDef>,
    kinds: &[String],
) -> BTreeMap<Class, Vec<u8>> {
    let mut out: BTreeMap<Class, Vec<u8>> = BTreeMap::new();
    let mut exact = Vec::new();
    for (n, c) in categories.enumerate() {
        for (class, only) in c.rules {
            let all = out.entry(*class).or_insert_with(|| vec![OUT; kinds.len()]);
            if only.is_empty() {
                all.fill(n as u8);
            } else {
                exact.push((n as u8, *class, *only));
            }
        }
    }
    for (n, class, only) in exact {
        if let Some(all) = out.get_mut(&class) {
            for (of, kind) in all.iter_mut().zip(kinds) {
                if only.contains(&kind.as_str()) {
                    *of = n;
                }
            }
        }
    }
    out
}

impl View {
    pub fn builtin(l: &LayerDef, kinds: &[String]) -> Self {
        Self {
            classes: view_of(l.categories.iter(), kinds).into_iter().collect(),
            categories: l.categories.iter().collect(),
            geometry: l.geometry,
            shape_zoom: l.shape_zoom,
        }
    }

    /// The categories of a theme are those of the table its objects are in.
    pub fn theme(t: &Theme, names: &[String]) -> Self {
        let wanted: Vec<Class> = t
            .classes
            .iter()
            .filter_map(|c| Class::by_name(c))
            .filter(|c| table::indexed(*c))
            .collect();
        let touches = |c: &&CategoryDef| c.rules.iter().any(|r| wanted.contains(&r.0));
        let categories: Vec<&'static CategoryDef> = LAYERS
            .iter()
            .flat_map(|l| l.categories)
            .filter(touches)
            .collect();
        let mut by_class = view_of(categories.iter().copied(), names);
        let classes: Vec<(Class, Vec<u8>)> = wanted
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .map(|class| {
                let known = by_class.remove(class);
                let mut kinds = known.unwrap_or_else(|| vec![OUT; names.len()]);
                for (of, kind) in kinds.iter_mut().zip(names) {
                    if !t.filter.kind.is_empty() && !t.filter.kind.contains(kind) {
                        *of = OUT;
                    } else if *of == OUT {
                        *of = PLAIN;
                    }
                }
                (*class, kinds)
            })
            .collect();
        let shaped = LAYERS.iter().filter(|l| {
            let mut rules = l.categories.iter().flat_map(|c| c.rules);
            l.geometry != table::Geometry::Point && rules.any(|r| wanted.contains(&r.0))
        });
        let shaped = shaped.max_by_key(|l| l.shape_zoom);
        Self {
            classes,
            categories,
            geometry: shaped.map_or(table::Geometry::Point, |l| l.geometry),
            shape_zoom: shaped.map_or(0, |l| l.shape_zoom),
        }
    }

    fn has(&self, class: Class) -> bool {
        self.classes.binary_search_by_key(&class, |c| c.0).is_ok()
    }

    /// Calls `f` with every object of the layer in these boxes and its
    /// category.
    fn each(
        &self,
        index: &LayerIndex,
        c: &Columns,
        window: Option<WorldBox>,
        mut f: impl FnMut(usize, u8),
    ) {
        let shaped = self.geometry != table::Geometry::Point;
        let classes = self.classes.iter().map(|k| k.0);
        index.runs_ahead(c, classes, window, shaped && window.is_some());
        for (class, kinds) in &self.classes {
            for i in index.runs(*class, window).flatten() {
                let category = kinds[usize::from(c.kind(i))];
                // An area whose named point is in the layer too is one object.
                if category != OUT && !(c.twin(i) != 0 && self.has(Class(c.twin(i)))) {
                    f(i, category);
                }
            }
        }
    }

    /// The same with the cells of an overview.
    fn each_far(
        &self,
        o: &Overview,
        zoom: u32,
        mut f: impl FnMut(overview::Row, u8),
    ) -> geoformat::Result<()> {
        for (class, kinds) in &self.classes {
            for r in o.rows(*class, zoom)? {
                let category = kinds[usize::from(r.kind)];
                if category != OUT && !(r.twin != 0 && self.has(Class(r.twin))) {
                    f(r, category);
                }
            }
        }
        Ok(())
    }

    /// All objects, and by category.
    fn counts(&self, of: &Known) -> geoformat::Result<(u64, Vec<u64>)> {
        let mut by = vec![0; self.categories.len()];
        let mut all = 0;
        let mut add = |n: u64, category: u8| {
            all += n;
            if let Some(sum) = by.get_mut(usize::from(category)) {
                *sum += n;
            }
        };
        match of {
            Known::Near(i) => self.each(i, &i.columns()?, None, |_, c| add(1, c)),
            Known::Far(o) => self.each_far(o, 0, |r, c| add(r.n.into(), c))?,
        }
        Ok((all, by))
    }

    /// Tells whether a category is among the chosen ones; none chosen: all.
    fn wanted(&self, categories: &[String]) -> impl Fn(u8) -> bool + use<> {
        let all = categories.is_empty();
        let known: Vec<bool> = (self.categories.iter())
            .map(|c| all || categories.iter().any(|a| a == c.id))
            .collect();
        move |c| known.get(usize::from(c)).copied().unwrap_or(all)
    }

    fn shapes_at(&self, w: &Window) -> bool {
        self.geometry != table::Geometry::Point && w.zoom >= self.shape_zoom.into()
    }
}

/// What tells the numbers of a dataset.
#[derive(Clone, Copy)]
pub enum Known<'a> {
    Near(&'a LayerIndex),
    Far(&'a Overview),
}

impl<'a> Known<'a> {
    pub fn kinds(&self) -> &'a [String] {
        match self {
            Self::Near(i) => i.kinds(),
            Self::Far(o) => o.kinds(),
        }
    }

    /// Sources other than OSM that have objects of these classes.
    fn sources(&self, has: impl Fn(Class) -> bool) -> Vec<&'a str> {
        let list = match self {
            Self::Near(i) => i.merged(),
            Self::Far(o) => o.merged(),
        };
        list.iter()
            .filter(|(_, c)| c.iter().any(|c| has(Class(*c))))
            .map(|(s, _)| s.as_str())
            .collect()
    }
}

/// What is asked about one layer.
pub struct Ask<'a> {
    pub window: &'a Window,
    /// Empty: all.
    pub categories: &'a [String],
    /// Folded words that have to be in one name.
    pub words: &'a [String],
    pub lang: usize,
}

#[derive(Serialize)]
pub struct Mark {
    at: [f64; 2],
    n: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bounds: Option<[f64; 4]>,
    /// Objects of a group by category; those without one are left out.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    by: BTreeMap<String, u32>,
}

impl Mark {
    fn group(g: &Group, by: BTreeMap<String, u32>) -> Self {
        Self {
            at: g.at(),
            n: g.n,
            id: None,
            name: None,
            category: None,
            color: None,
            size: None,
            bounds: g.bounds(),
            by,
        }
    }
}

#[derive(Serialize)]
pub struct Drawing {
    id: String,
    #[serde(flatten)]
    drawn: Drawn,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    color: Option<String>,
}

#[derive(Serialize, Default)]
pub struct Marks {
    /// In the window itself.
    total: u64,
    /// There are more than could be sent.
    truncated: bool,
    /// Events in the window that another layer on the map already shows:
    /// they are not in `total`.
    #[serde(skip_serializing_if = "nothing")]
    repeated: u64,
    /// The same in the whole layer.
    #[serde(skip_serializing_if = "nothing")]
    pub repeated_all: u64,
    /// How many objects of a source were read for this.
    #[serde(skip)]
    pub read: u64,
    marks: Vec<Mark>,
    shapes: Vec<Drawing>,
}

fn nothing(n: &u64) -> bool {
    *n == 0
}

/// Names of the dataset that match, computed once for all layers.
pub type Matching = Option<Vec<bool>>;

pub fn matching(index: &LayerIndex, words: &[String]) -> geoformat::Result<Matching> {
    if words.is_empty() {
        return Ok(None);
    }
    let c = index.columns()?;
    index.text_ahead(&c);
    Ok(Some(c.matching(words)))
}

/// One dataset of those a layer of the map is made of.
pub struct Part<'a> {
    pub index: &'a LayerIndex,
    pub view: View,
    pub names: &'a Matching,
    /// Neighbours have the same objects near a border: only those are taken
    /// for which this says yes. `None`: all.
    pub own: Option<Box<dyn Fn(WorldPoint) -> bool + 'a>>,
}

impl Part<'_> {
    /// Calls `f` with every object that is asked for in these boxes: its
    /// number, category and place. The boxes are larger than the window.
    pub fn each(
        &self,
        c: &Columns,
        categories: &[String],
        window: WorldBox,
        mut f: impl FnMut(usize, u8, WorldPoint),
    ) {
        let wanted = self.view.wanted(categories);
        self.view.each(self.index, c, Some(window), |i, category| {
            if !wanted(category) || self.names.as_ref().is_some_and(|m| !m[c.named(i) as usize]) {
                return;
            }
            let at = c.at(i);
            if self.own.as_ref().is_none_or(|own| own(at)) {
                f(i, category, at);
            }
        });
    }
}

/// `far`: datasets whose overviews are enough for the window. They have no
/// words to look for and no shapes.
pub fn map_marks(parts: &[Part], far: &[(&Overview, View)], ask: &Ask) -> geoformat::Result<Marks> {
    /// A lone object of a group: its part and its number there.
    const PART: u32 = 40;
    let columns = parts
        .iter()
        .map(|p| p.index.columns())
        .collect::<geoformat::Result<Vec<_>>>()?;
    let w = ask.window;
    let mut total = 0;
    let mut grouper = Grouper::new(w);
    let mut drawn: Vec<(u32, usize, usize)> = Vec::new();
    for (n, (p, c)) in parts.iter().zip(&columns).enumerate() {
        let view = &p.view;
        let shapes = view.shapes_at(w);
        p.each(c, ask.categories, w.cells, |i, category, at| {
            let extent = match view.geometry {
                table::Geometry::Point => None,
                _ => c.extent(i),
            };
            let inside = extent.map_or_else(|| w.has(at), |e| intersects(&e, &w.exact));
            total += u64::from(inside);
            match extent.filter(|e| shapes && marks::shows(e, w.zoom)) {
                Some(e) if inside => drawn.push(((e[2] - e[0]).max(e[3] - e[1]), n, i)),
                Some(_) => {}
                None if intersects(&w.cells, &[at.x, at.y, at.x, at.y]) => {
                    // Categories of a layer are the same in every dataset.
                    let known = usize::from(category) < view.categories.len();
                    grouper.add(at, n << PART | i, known.then_some(category.into()));
                }
                None => {}
            }
        });
    }
    // A lone object of an overview: its number and its category.
    let mut lone: Vec<(usize, usize, u8)> = Vec::new();
    for (n, (o, view)) in far.iter().enumerate() {
        let wanted = view.wanted(ask.categories);
        view.each_far(o, w.zoom, |r, category| {
            let p = r.at;
            if !wanted(category) || !intersects(&w.cells, &[p.x, p.y, p.x, p.y]) {
                return;
            }
            if w.has(p) {
                total += u64::from(r.n);
            }
            let known = usize::from(category) < view.categories.len();
            let first = if r.n == 1 {
                lone.push((n, r.lone, category));
                parts.len() << PART | (lone.len() - 1)
            } else {
                usize::MAX
            };
            grouper.add_many(r.n, p, r.bounds, first, known.then_some(category.into()));
        })?;
    }
    let category_of = |n: usize, i: usize| {
        let (p, c) = (&parts[n], &columns[n]);
        let class = p.index.class_of(i)?;
        let k = p.view.classes.binary_search_by_key(&class, |c| c.0).ok()?;
        let category = p.view.classes[k].1[usize::from(c.kind(i))];
        let all = &p.view.categories;
        all.get(usize::from(category)).map(|c| c.id.to_owned())
    };
    let name_of = |n: usize, i: usize| {
        let c = &columns[n];
        c.name(c.named(i), ask.lang).map(str::to_owned)
    };
    let id_of = |n: usize, i: usize| crate::features::format_id(columns[n].id(i));
    let groups = grouper.finish();
    let mut truncated = groups.more;
    for (n, (p, c)) in parts.iter().zip(&columns).enumerate() {
        let alone = groups
            .list
            .iter()
            .filter(|g| g.n == 1 && g.first >> PART == n);
        let alone: Vec<usize> = alone.map(|g| g.first & ((1 << PART) - 1)).collect();
        p.index.names_ahead(c, &alone);
    }
    let views = parts
        .iter()
        .map(|p| &p.view)
        .chain(far.iter().map(|f| &f.1));
    let all = views.map(|v| &v.categories[..]).next().unwrap_or(&[]);
    let marks: geoformat::Result<Vec<Mark>> = groups
        .list
        .iter()
        .map(|g| {
            let by = groups.by(g);
            let by = by.filter_map(|(c, n)| Some((all.get(usize::from(c))?.id.to_owned(), n)));
            let mut m = Mark::group(g, by.collect());
            if g.n == 1 {
                let (n, i) = (g.first >> PART, g.first & ((1 << PART) - 1));
                if n == parts.len() {
                    let (n, i, category) = lone[i];
                    let (id, name) = far[n].0.lone(i, ask.lang)?;
                    m.id = Some(crate::features::format_id(id));
                    m.name = name.map(str::to_owned);
                    m.category = all.get(usize::from(category)).map(|c| c.id.to_owned());
                    return Ok(m);
                }
                m.id = Some(id_of(n, i));
                m.name = name_of(n, i);
                m.category = category_of(n, i);
            }
            Ok(m)
        })
        .collect();
    let marks = marks?;
    drawn.sort_unstable_by_key(|(size, n, i)| (std::cmp::Reverse(*size), *n, *i));
    truncated |= drawn.len() > MAX_SHAPES;
    drawn.truncate(MAX_SHAPES);
    let (mut out, mut room) = (Vec::new(), MAX_VERTICES);
    for (n, p) in parts.iter().enumerate() {
        let order: Vec<usize> = drawn.iter().filter(|d| d.1 == n).map(|d| d.2).collect();
        if order.is_empty() {
            continue;
        }
        p.index.names_ahead(&columns[n], &order);
        p.index.shapes(&order, w.zoom, |k, g| {
            let Some((d, vertices)) = draw(g, w) else {
                return true;
            };
            if vertices > room {
                truncated = true;
                return false;
            }
            room -= vertices;
            let i = order[k];
            out.push(Drawing {
                id: id_of(n, i),
                drawn: d,
                name: name_of(n, i),
                category: category_of(n, i),
                color: None,
            });
            true
        })?;
    }
    Ok(Marks {
        total,
        truncated,
        marks,
        shapes: out,
        ..Marks::default()
    })
}

/// The layers of the same datasets together: their objects are counted
/// together, and the data are as old as the oldest of them.
pub fn add_layers(all: &mut Vec<Value>, more: Vec<Value>) {
    for l in more {
        let Some(old) = all.iter_mut().find(|o| o["id"] == l["id"]) else {
            all.push(l);
            continue;
        };
        let sum = |a: &Value, b: &Value| json!(a.as_u64().unwrap_or(0) + b.as_u64().unwrap_or(0));
        old["count"] = sum(&old["count"], &l["count"]);
        for c in l["categories"].as_array().into_iter().flatten() {
            let list = old["categories"].as_array_mut();
            let Some(list) = list else { continue };
            match list.iter_mut().find(|o| o["id"] == c["id"]) {
                Some(o) => o["count"] = sum(&o["count"], &c["count"]),
                None => list.push(c.clone()),
            }
        }
        for (key, by) in [("name", ", "), ("license", "; "), ("attribution", ", ")] {
            let (Some(a), Some(b)) = (old["source"][key].as_str(), l["source"][key].as_str())
            else {
                continue;
            };
            let known: Vec<&str> = a.split(by).collect();
            let new = b.split(by).filter(|b| !known.contains(b));
            let all: Vec<&str> = known.iter().copied().chain(new).collect();
            old["source"][key] = json!(all.join(by));
        }
        for key in ["observed", "fetched"] {
            let (a, b) = (&old["time"][key], &l["time"][key]);
            if let (Some(x), Some(y)) = (a.as_str(), b.as_str())
                && y < x
            {
                old["time"][key] = json!(y);
                old["status"] = l["status"].clone();
            }
        }
    }
    // In the order of the table; the themes stay behind it.
    let place = |v: &Value| LAYERS.iter().position(|l| v["id"] == l.id);
    all.sort_by_key(|v| place(v).unwrap_or(usize::MAX));
}

// ------------------------------------------------------------ the sources --

/// Whether a source is a layer of the catalogue. Without data and switched
/// off it is only a line in the administration; what cannot be had at all
/// stays here with the reason.
pub fn listed(s: &SourceState) -> bool {
    // What flies has a place of its own on the map.
    s.definition.live.is_none() && (s.enabled || s.current.is_some() || unattainable(&s.definition))
}

fn unattainable(d: &Definition) -> bool {
    matches!(
        d.readiness,
        Readiness::NeedsAgreement | Readiness::Unavailable
    )
}

fn geometry_of(s: &dataengine::Shape) -> Geometry {
    use dataengine::Shape as S;
    let line = |l: &[[f64; 2]]| -> Vec<Coord> {
        l.iter().map(|p| Coord::from_degrees(p[0], p[1])).collect()
    };
    let polygon = |rings: &[Vec<[f64; 2]>]| {
        // Ours are open.
        let mut rings = rings.iter().map(|r| {
            let mut r = line(r);
            if r.len() > 1 && r.first() == r.last() {
                r.pop();
            }
            r
        });
        Polygon {
            outer: rings.next().unwrap_or_default(),
            holes: rings.collect(),
        }
    };
    match s {
        S::Point(p) => Geometry::Points(line(&[*p])),
        S::LineString(l) => Geometry::Lines(vec![line(l)]),
        S::MultiLineString(l) => Geometry::Lines(l.iter().map(|l| line(l)).collect()),
        S::Polygon(p) => Geometry::Polygons(vec![polygon(p)]),
        S::MultiPolygon(p) => Geometry::Polygons(p.iter().map(|p| polygon(p)).collect()),
    }
}

/// The asked categories of a theme that shows `only` some; an empty list means
/// all. `None`: nothing is left.
pub fn chosen(only: &[String], asked: &[String]) -> Option<Vec<String>> {
    match (only, asked) {
        ([], asked) => Some(asked.to_vec()),
        (only, []) => Some(only.to_vec()),
        (only, asked) => {
            let both: Vec<_> = asked.iter().filter(|c| only.contains(c)).cloned().collect();
            (!both.is_empty()).then_some(both)
        }
    }
}

/// Objects of a source in a box that are asked for, and how many there are:
/// only so many are taken into one answer.
pub fn source_places(
    engine: &Engine,
    source: &str,
    bbox: [f64; 4],
    categories: Vec<String>,
    words: &[String],
) -> dataengine::Result<(Vec<Place>, u64)> {
    let asked = dataengine::Query {
        bbox: Some(bbox),
        categories,
        text: (!words.is_empty()).then(|| words.join(" ")),
        limit: 0,
    };
    let mut places = engine.places(source, &asked)?;
    // Such a source does not come from the network; a file may be one.
    let read = places.len() as u64;
    places.truncate(SOURCE_LIMIT);
    Ok((places, read))
}

/// Where the mark of an object of a source is.
pub fn middle(p: &Place) -> Coord {
    let [west, south, east, north] = p.bounds;
    Coord::from_degrees((west + east) / 2.0, (south + north) / 2.0)
}

/// `only` is the selection of a theme; `repeats` tells the objects that
/// another layer on the map shows.
pub fn source_marks(
    engine: &Engine,
    d: &Definition,
    only: &[String],
    ask: &Ask,
    repeats: impl Fn(&str) -> bool,
) -> dataengine::Result<Marks> {
    let w = ask.window;
    let Some(categories) = chosen(only, ask.categories) else {
        return Ok(Marks::default());
    };
    let (places, read) = source_places(engine, &d.id, w.cells_bbox(), categories, ask.words)?;
    let mut truncated = places.len() as u64 != read;
    let numbers: HashMap<&str, u16> = d.categories.iter().map(|c| &*c.id).zip(0..).collect();
    let part = |c: &Option<Box<str>>| {
        let id = c.as_deref();
        d.categories.iter().any(|c| c.part && Some(&*c.id) == id)
    };
    let (mut total, mut repeated) = (0, 0);
    let mut grouper = Grouper::new(w);
    let mut drawn = Vec::new();
    for (i, p) in places.iter().enumerate() {
        let [west, south, east, north] = p.bounds;
        let b = index::world_box(&geocore::BBox {
            min: Coord::from_degrees(west, south),
            max: Coord::from_degrees(east, north),
        });
        let inside = intersects(&b, &w.exact);
        if repeats(&p.id) {
            repeated += u64::from(inside);
            continue;
        }
        total += u64::from(inside && !part(&p.category));
        if !marks::shows(&b, w.zoom) {
            // The way of a storm goes with its mark.
            if part(&p.category) {
                continue;
            }
            let at = WorldPoint::from_coord(middle(p));
            if intersects(&w.cells, &[at.x, at.y, at.x, at.y]) {
                let category = p.category.as_ref().and_then(|c| numbers.get(&**c));
                grouper.add(at, i, category.copied());
            }
        } else if inside {
            drawn.push(((b[2] - b[0]).max(b[3] - b[1]), i));
        }
    }
    let look = |category: &Option<String>| {
        let id = category.as_ref()?;
        d.categories.iter().find(|c| c.id == *id)
    };
    let color = |c: &Option<String>| look(c).and_then(|c| c.color.clone());
    let name = |n: &Names| pick(n, ask.lang).map(str::to_owned);

    // The largest first: what does not fit is the least seen.
    drawn.sort_unstable_by_key(|(size, i)| (std::cmp::Reverse(*size), *i));
    truncated |= drawn.len() > MAX_SHAPES;
    drawn.truncate(MAX_SHAPES);
    let wanted: Vec<_> = drawn.iter().map(|d| &places[d.1]).collect();
    let (mut shapes, mut room) = (Vec::new(), MAX_VERTICES);
    for o in engine.objects_at(&d.id, &wanted)?.into_iter().flatten() {
        let Some((drawn, vertices)) = draw(&geometry_of(&o.geometry), w) else {
            continue;
        };
        if vertices > room {
            truncated = true;
            continue;
        }
        room -= vertices;
        shapes.push(Drawing {
            drawn,
            name: name(&o.names),
            color: color(&o.category),
            category: o.category,
            id: o.id,
        });
    }
    let groups = grouper.finish();
    let single: Vec<_> = groups.list.iter().filter(|g| g.n == 1).collect();
    let wanted: Vec<_> = single.iter().map(|g| &places[g.first]).collect();
    let mut single = engine.objects_at(&d.id, &wanted)?.into_iter();
    let mut next = planned_next(engine, d, &places, &groups.list)?;
    let marks = groups.list.iter().map(|g| {
        let by = groups.by(g);
        let by = by.map(|(c, n)| (d.categories[usize::from(c)].id.clone(), n));
        let mut m = Mark::group(g, by.collect());
        if g.n == 1
            && let Some(o) = single.next().flatten()
        {
            m.name = name(&o.names);
            m.color = color(&o.category);
            m.size = look(&o.category).and_then(|c| c.size);
            m.category = o.category;
            m.id = Some(o.id);
        } else {
            m.id = next.remove(&g.first);
        }
        m
    });
    Ok(Marks {
        total,
        truncated: truncated || groups.more,
        repeated,
        repeated_all: 0,
        read,
        marks: marks.collect(),
        shapes,
    })
}

/// Launches from one pad never fall apart, however close one comes: such a
/// group has the id of the one that is next, whose card has the others. By
/// the first object of the group.
fn planned_next(
    engine: &Engine,
    d: &Definition,
    places: &[Place],
    groups: &[Group],
) -> dataengine::Result<HashMap<usize, String>> {
    let mut out = HashMap::new();
    let Some(p) = &d.planned else { return Ok(out) };
    for g in groups.iter().filter(|g| g.in_one_place()) {
        let at = places[g.first].bounds;
        let same: Vec<&Place> = places.iter().filter(|x| x.bounds == at).collect();
        let all = engine.objects_at(&d.id, &same)?;
        let soonest = all.iter().flatten().min_by_key(|o| {
            let at = p.of(o).map_or(i64::MAX, |t| t.0);
            // Of those that are over the last one.
            (p.is_over(o), if p.is_over(o) { -at } else { at })
        });
        out.extend(soonest.map(|o| (g.first, o.id.clone())));
    }
    Ok(out)
}

// ---------------------------------------------------------- the catalogue --

fn time(t: i64) -> String {
    crate::api::time(t)
}

/// What a theme changes in the layer it is made of.
fn dress(layer: &mut Value, t: &Theme) {
    layer["id"] = json!(t.id);
    layer["group"] = json!(t.group);
    layer["names"] = json!(t.names);
    layer["color"] = json!(t.color);
    layer["icon"] = json!(t.icon);
    layer["min_zoom"] = json!(t.min_zoom);
    layer["custom"] = json!(true);
}

/// Name, licence and attribution of the objects of a layer: OSM and whatever
/// was merged into it.
fn map_source(d: &Dataset, of: &Known, view: &View) -> Value {
    let merged = of.sources(|c| view.has(c));
    let used: Vec<&Source> = d
        .manifest
        .sources
        .iter()
        .filter(|s| s.id == "osm" || merged.contains(&s.id.as_str()))
        .collect();
    let title = |s: &Source| match s.id.as_str() {
        "osm" => "OpenStreetMap".to_owned(),
        "overture" => "Overture Maps".into(),
        id => id.to_owned(),
    };
    let join = |f: &dyn Fn(&Source) -> String, by: &str| {
        let all: Vec<String> = used.iter().map(|s| f(s)).collect();
        all.join(by)
    };
    json!({
        "id": "osm",
        "name": join(&title, ", "),
        "license": join(&|s| s.license.clone(), "; "),
        "attribution": join(&|s| s.attribution.clone(), ", "),
        "url": used.first().map_or("", |s| s.url.as_str()),
    })
}

/// `None` when the dataset has nothing for it.
fn map_layer(d: &Dataset, of: &Known, view: &View, now: i64) -> geoformat::Result<Option<Value>> {
    let (count, by) = view.counts(of)?;
    if count == 0 {
        return Ok(None);
    }
    let categories: Vec<Value> = view
        .categories
        .iter()
        .zip(by)
        .filter(|(_, n)| *n > 0)
        .map(|(c, n)| json!({"id": c.id, "names": names(&c.names), "count": n, "color": null}))
        .collect();
    let classes = view.classes.iter().filter_map(|c| c.0.info());
    let osm = d.manifest.sources.iter().find(|s| s.id == "osm");
    let observed = osm.and_then(|s| s.timestamp);
    let created = d.manifest.created.parse::<jiff::Timestamp>();
    let fetched = created.ok().map(|t| t.as_second());
    let stale = observed
        .or(fetched)
        .is_some_and(|t| now - t > MAP_FRESH_FOR);
    Ok(Some(json!({
        "origin": "map",
        "geometry": match view.geometry {
            table::Geometry::Point => "point",
            table::Geometry::Line => "line",
            table::Geometry::Area => "area",
        },
        "count": count,
        "classes": classes.map(|c| c.name).collect::<Vec<_>>(),
        "categories": categories,
        "source": map_source(d, of, view),
        "time": observed.or(fetched).map(|_| json!({
            "kind": "reference",
            "observed": observed.map(time),
            "fetched": fetched.map(time),
            "fresh_for": MAP_FRESH_FOR,
        })),
        "status": if stale { Status::Stale } else { Status::Local },
        "version": d.manifest.version,
        "raster": null,
        "legend": [],
    })))
}

/// The layers of the table and the themes over the map, in that order.
pub fn map_layers(
    d: &Dataset,
    of: &Known,
    themes: &[&Theme],
    now: i64,
) -> geoformat::Result<Vec<Value>> {
    let mut out = Vec::new();
    for l in LAYERS {
        if let Some(mut v) = map_layer(d, of, &View::builtin(l, of.kinds()), now)? {
            v["id"] = json!(l.id);
            v["group"] = json!(l.group);
            v["names"] = json!(names(&l.names));
            v["color"] = json!(l.color);
            v["icon"] = json!(l.icon);
            v["min_zoom"] = json!(l.min_zoom);
            out.push(v);
        }
    }
    for t in themes {
        if let Some(mut v) = map_layer(d, of, &View::theme(t, of.kinds()), now)? {
            dress(&mut v, t);
            out.push(v);
        }
    }
    Ok(out)
}

pub fn source_layer(s: &SourceState, theme: Option<&Theme>) -> Value {
    let license = s.license(crate::store::now());
    let d = &s.definition;
    let only = theme.map_or(&[][..], |t| &t.filter.categories);
    let shown = |id: &String| only.is_empty() || only.contains(id);
    let current = s.current.as_ref();
    let categories = d.categories.iter().filter(|c| shown(&c.id));
    let count = match only {
        [] => {
            let parts = d.categories.iter().filter(|c| c.part);
            let parts: u64 = parts.filter_map(|c| s.by_category.get(&c.id)).sum();
            current.map_or(0, |v| v.objects).saturating_sub(parts)
        }
        only => only.iter().filter_map(|c| s.by_category.get(c)).sum(),
    };
    let legend: Vec<Value> = if d.legend.is_empty() {
        let colored = categories.clone().filter(|c| c.color.is_some());
        colored
            .map(|c| json!({"color": c.color, "size": c.size, "names": c.names}))
            .collect()
    } else {
        let all = d.legend.iter();
        all.map(|l| json!({"color": l.color, "size": null, "names": l.names}))
            .collect()
    };
    let known = table::GROUPS.iter().any(|g| g.0 == d.group);
    let mut v = json!({
        "id": d.id,
        "group": if known { d.group.as_str() } else { "other" },
        "names": d.names,
        "about": d.about,
        "nothing": d.nothing,
        "theme": d.theme,
        "origin": "source",
        "geometry": d.shape,
        "color": d.color,
        "icon": d.icon,
        "min_zoom": d.min_zoom,
        "count": count,
        "categories": categories.map(|c| json!({
            "id": c.id, "names": c.names, "color": c.color, "size": c.size,
            "count": s.by_category.get(&c.id).copied().unwrap_or(0), "dashed": c.dashed,
        })).collect::<Vec<_>>(),
        "source": {
            "id": d.id,
            "name": pick(&d.names, 2).unwrap_or(&d.id),
            // `names` of the layer are those of a theme, if it is one.
            "names": d.names,
            "license": license.id,
            "attribution": license.attribution,
            "url": license.url,
            "notice": license.notice,
        },
        "time": current.map(|c| json!({
            "kind": d.kind,
            "observed": c.observed.map(time),
            "fetched": time(c.fetched),
            "fresh_for": s.fresh_for,
        })),
        "status": s.status,
        // Layers with the same word may have records of the same events.
        "same_event": same::group(s),
        // To be asked for as values by territories, not as marks.
        "statistics": d.statistics.is_some(),
        "territories": d.statistics.as_ref().map(|s| s.territories),
        "version": current.map(|c| c.version.to_string()),
        "raster": match (&d.raster, current) {
            (Some(r), Some(c)) if d.shape == Shape::Raster => json!({
                "version": c.version, "min_zoom": r.min_zoom, "max_zoom": r.max_zoom, "bbox": d.bbox,
            }),
            _ => Value::Null,
        },
        "legend": legend,
    });
    if let Some(r) = d.raster.as_ref().filter(|_| v["raster"].is_object())
        && let Some(mut detail) = dataengine::formats::wms::detail(r, d.bbox)
    {
        // The others come when the map asks for them.
        if s.anywhere {
            detail.bbox = d.bbox;
        }
        v["raster"]["detail"] = json!(detail);
    }
    // Of a file: what it has. The map must not ask for more.
    if let Some(z) = s.days.iter().find(|x| x.current).and_then(|x| x.zoom) {
        v["raster"]["max_zoom"] = json!(z);
    }
    // Of a picture without a known day there is nothing to choose.
    if let Some(r) = d.raster.as_ref().filter(|_| !s.days.is_empty())
        && let Some(v) = v["raster"].as_object_mut()
    {
        let day = |x: &dataengine::Day| {
            json!({
                "version": x.version, "at": dataengine::time::date(x.at), "current": x.current,
            })
        };
        v.insert("dated".into(), json!(r.dated));
        v.insert("places".into(), json!(r.places));
        v.insert("versions".into(), s.days.iter().map(day).collect());
    }
    if unattainable(d) {
        v["readiness"] = json!(d.readiness);
        v["reason"] = json!(d.reason);
    }
    if let Some(t) = theme {
        dress(&mut v, t);
    }
    v
}

/// The layers of a model: one source, a layer for each picture of it.
pub fn model_layers(s: &SourceState) -> Vec<Value> {
    let Some(g) = &s.definition.grid else {
        return Vec::new();
    };
    let current = s.current.as_ref();
    let run = current.and_then(|c| c.observed);
    let mut base = source_layer(s, None);
    if let Some(t) = base["time"].as_object_mut() {
        t.insert("issued".into(), json!(run.map(time)));
    }
    let one = |l: &GridLayer| {
        let mut v = base.clone();
        v["id"] = json!(Grid::layer_id(&s.definition.id, l));
        v["names"] = json!(l.names);
        v["color"] = json!(l.color);
        v["icon"] = json!(l.icon);
        let legend = dataengine::grid::legend(g, l);
        let legend = legend.iter();
        v["legend"] = legend
            .map(|e| json!({"color": e.color, "size": null, "names": e.names}))
            .collect();
        let times = s.fields.get(&l.field);
        if let (Some(c), Some(times)) = (current, times) {
            v["raster"] = json!({
                "version": c.version, "min_zoom": g.min_zoom, "max_zoom": g.max_zoom,
                "bbox": s.definition.bbox, "layer": l.id,
                "field": l.field, "now": g.now.is_some(),
                "times": times.iter().map(|(at, from)| json!({
                    "at": time(*at), "since": (from < at).then(|| time(*from)),
                })).collect::<Vec<_>>(),
            });
        }
        v
    };
    // What the installed run does not have, or nobody asks for, is no layer.
    let extra = s.model.is_some_and(|m| m.extra);
    let there = |l: &&GridLayer| match current {
        Some(_) => s.fields.contains_key(&l.field),
        None => extra || !g.fields.iter().any(|f| f.id == l.field && f.extra),
    };
    g.layers.iter().filter(there).map(one).collect()
}

/// Groups in their order, only those with layers.
pub fn groups(layers: &[Value]) -> Vec<Value> {
    let used = |id: &str| layers.iter().any(|l| l["group"] == id);
    let known = table::GROUPS.iter().filter(|g| used(g.0));
    known
        .map(|(id, n)| json!({"id": id, "names": names(n)}))
        .collect()
}
