//! Requests and answers: from points on the map to finished routes.

use crate::Profile;
use crate::cancel::Cancel;
use crate::cells::{Level, Map, Net};
use crate::cost::{self, FOOT};
use crate::format::{self, Damaged, Hierarchy, NONE, View, flag, phase, snap_bit};
use crate::guide;
use crate::over;
use crate::phrases::Lang;
use crate::query::{self, Halt, Path, Seed, Space};
use crate::roads::Rules;
use crate::roads::{Roads, phase_of};
use crate::shut::{self, OPEN, Shut};
use crate::snap::{self, Snap};
use crate::spread::spread;
use crate::vehicle::{Load, Vehicle};
use geocore::{Coord, geodesy};
use geoformat::{Container, FileKind};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;

/// Points in one request.
pub const MAX_POINTS: usize = 25;
pub const MAX_ALTERNATIVES: usize = 3;
/// A point farther than this from every road has no route, metres.
pub const MAX_SNAP: f64 = 5000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Avoid {
    Motorway,
    Unpaved,
    Ferry,
    /// Booths where one pays, as far as the map shows them.
    Toll,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)] // As in `Vehicle`: a misspelt limit must not pass unnoticed.
pub struct RouteRequest {
    pub profile: Profile,
    /// `[longitude, latitude]`.
    pub points: Vec<[f64; 2]>,
    /// How many alternatives are welcome; only for two points.
    #[serde(default)]
    pub alternatives: usize,
    #[serde(default)]
    pub lang: Lang,
    #[serde(default)]
    pub avoid: Vec<Avoid>,
    /// Direction of travel at the first point, degrees clockwise from north.
    #[serde(default)]
    pub depart_bearing: Option<f64>,
    /// Only for [`Profile::Truck`]; without it the usual truck is meant.
    #[serde(default)]
    pub vehicle: Option<Vehicle>,
    /// Areas not to come into: rings of `[longitude, latitude]`.
    #[serde(default)]
    pub avoid_areas: Vec<Vec<[f64; 2]>>,
    /// Toll booths that are to be gone round, found on the way.
    #[serde(skip)]
    pub booths: Vec<[f64; 2]>,
}

impl RouteRequest {
    /// Road kinds not to use, see `Seg::kinds`.
    pub(crate) fn avoided(&self) -> u32 {
        Self::mask(&self.avoid)
    }

    pub(crate) fn mask(avoid: &[Avoid]) -> u32 {
        avoid.iter().fold(0, |m, a| {
            m | match a {
                Avoid::Unpaved => 1,
                Avoid::Ferry => 2,
                Avoid::Motorway => 4,
                Avoid::Toll => 0,
            }
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RouteResponse {
    pub routes: Vec<Route>,
    pub waypoints: Vec<Waypoint>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Route {
    pub distance: f64,
    pub duration: f64,
    pub geometry: Vec<[f64; 2]>,
    pub bbox: [f64; 4],
    pub legs: Vec<Leg>,
    /// Bridges and tunnels: first and last index in `geometry`, ascending,
    /// not overlapping. Not a part of the answer: heights along a route need
    /// them. Empty when the graph is built without heights.
    #[serde(skip)]
    pub structures: Vec<(u32, u32)>,
    /// Toll booths on the way. Roads that are paid for without a booth are
    /// not known.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tolls: Vec<[f64; 2]>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Leg {
    pub distance: f64,
    pub duration: f64,
    pub steps: Vec<Step>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Maneuver {
    Depart,
    Arrive,
    Turn,
    Continue,
    Roundabout,
    Merge,
    Ramp,
    Uturn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Modifier {
    Left,
    Right,
    SlightLeft,
    SlightRight,
    SharpLeft,
    SharpRight,
    Straight,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub maneuver: Maneuver,
    pub modifier: Option<Modifier>,
    pub exit: Option<u32>,
    pub name: String,
    #[serde(rename = "ref")]
    pub reference: String,
    pub distance: f64,
    pub duration: f64,
    pub position: [f64; 2],
    /// Index of the point in the geometry of the route.
    pub geometry_index: usize,
    pub bearing_after: u16,
    pub instruction: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Waypoint {
    pub position: [f64; 2],
    /// Metres between the requested point and the road.
    pub distance: f64,
    pub name: String,
}

#[derive(Debug, thiserror::Error)]
pub enum RouteError {
    #[error("at least two points are needed")]
    TooFewPoints,
    #[error("at most {MAX_POINTS} points are allowed")]
    TooManyPoints,
    #[error("at most {} points are allowed", crate::matrix::MAX_PLACES)]
    TooManyPlaces,
    #[error("point {0} is not a valid position")]
    BadPoint(usize),
    #[error("depart_bearing must be between 0 and 360")]
    BadBearing,
    #[error("point {0} is too far from any road of this kind")]
    PointTooFar(usize),
    #[error("there is no route between these points")]
    NoRoute,
    #[error("the vehicle is impossible, or the profile is not a truck")]
    BadVehicle,
    #[error("the graph has no profile `{}`", .0.name())]
    NoProfile(Profile),
    #[error(
        "at most {} areas of 3 to {} corners are allowed, and not as large as a country",
        crate::shut::MAX_AREAS,
        crate::shut::MAX_CORNERS
    )]
    BadArea,
    #[error("the calculation was stopped")]
    Timeout,
    #[error(
        "1 to {} times of 1 to {} minutes are allowed",
        crate::zone::MAX_ZONES,
        crate::zone::MAX_MINUTES
    )]
    BadMinutes,
    #[error("too many roads can be reached in this time")]
    TooWide,
    #[error(transparent)]
    Damaged(#[from] Damaged),
    #[error(transparent)]
    File(#[from] geoformat::Error),
}

impl From<Halt> for RouteError {
    fn from(h: Halt) -> Self {
        match h {
            Halt::Damaged => Damaged.into(),
            Halt::Stopped => Self::Timeout,
        }
    }
}

impl RouteError {
    /// Stable code for the API.
    pub fn code(&self) -> &'static str {
        match self {
            Self::TooFewPoints => "too_few_points",
            Self::TooManyPoints | Self::TooManyPlaces => "too_many_points",
            Self::BadPoint(_) => "bad_point",
            Self::BadBearing => "bad_bearing",
            Self::PointTooFar(_) => "point_too_far",
            Self::NoRoute => "no_route",
            Self::BadVehicle => "bad_vehicle",
            Self::NoProfile(_) => "no_profile",
            Self::Timeout => "timeout",
            Self::BadMinutes => "bad_minutes",
            Self::BadArea => "bad_area",
            Self::TooWide => "too_wide",
            Self::Damaged(_) | Self::File(_) => "data_damaged",
        }
    }

    /// Suitable HTTP status.
    pub fn status(&self) -> u16 {
        match self {
            Self::PointTooFar(_) | Self::NoRoute | Self::NoProfile(_) => 404,
            Self::Timeout => 503,
            Self::Damaged(_) | Self::File(_) => 500,
            _ => 400,
        }
    }

    pub fn message(&self, lang: Lang) -> String {
        let text = |kk: &str, ru: &str, en: &str| match lang {
            Lang::Kk => kk.to_owned(),
            Lang::Ru => ru.to_owned(),
            Lang::En => en.to_owned(),
        };
        match self {
            Self::TooFewPoints => text(
                "Кемінде екі нүкте қажет",
                "Нужны хотя бы две точки",
                "At least two points are needed",
            ),
            Self::TooManyPoints => text(
                "Нүктелер тым көп: ең көбі 25",
                "Слишком много точек: не больше 25",
                "Too many points: 25 at most",
            ),
            Self::TooManyPlaces => text(
                "Нүктелер тым көп: ең көбі 30",
                "Слишком много точек: не больше 30",
                "Too many points: 30 at most",
            ),
            Self::BadPoint(_) => text(
                "Нүктенің координаттары қате",
                "Неверные координаты точки",
                "A point has invalid coordinates",
            ),
            Self::BadBearing => text(
                "Бастапқы бағыт қате",
                "Неверное начальное направление",
                "The starting direction is invalid",
            ),
            Self::PointTooFar(i) => {
                let n = i + 1;
                match lang {
                    Lang::Kk => format!("{n}-нүкте жолдан тым алыс"),
                    Lang::Ru => format!("Точка {n} слишком далеко от дороги"),
                    Lang::En => format!("Point {n} is too far from a road"),
                }
            }
            Self::NoRoute => text(
                "Бұл нүктелердің арасында маршрут табылмады",
                "Маршрут между этими точками не найден",
                "No route was found between these points",
            ),
            Self::BadVehicle => text(
                "Көліктің өлшемдері қате немесе профиль жүк көлігіне арналмаған",
                "Неверные размеры машины, или профиль не грузовой",
                "The vehicle size is invalid, or the profile is not a truck",
            ),
            Self::NoProfile(_) => text(
                "Бұл картада мұндай көлік түріне арналған маршруттар жоқ",
                "На этой карте нет маршрутов для такого вида транспорта",
                "This map has no routes for this way of travelling",
            ),
            Self::Timeout => text(
                "Маршрут уақытында есептелмеді, қайталап көріңіз",
                "Маршрут не успел рассчитаться, попробуйте ещё раз",
                "The route was not calculated in time, please try again",
            ),
            Self::BadArea => text(
                "Айналып өтетін аймақ қате немесе тым үлкен",
                "Область объезда задана неверно или слишком велика",
                "The area to go round is invalid or too large",
            ),
            Self::BadMinutes => text(
                "Уақыт 1 минуттан 120 минутқа дейін болуы керек",
                "Время должно быть от 1 до 120 минут",
                "The time must be 1 to 120 minutes",
            ),
            Self::TooWide => text(
                "Бұл уақытта тым көп жолға жетуге болады, уақытты азайтыңыз",
                "За это время можно доехать до слишком многих дорог, возьмите меньше времени",
                "Too many roads can be reached in this time, please take less",
            ),
            Self::Damaged(_) | Self::File(_) => text(
                "Маршрут деректері бүлінген",
                "Данные маршрутов повреждены",
                "The routing data is damaged",
            ),
        }
    }
}

/// Where a piece of a route is cut inside a segment.
#[derive(Clone, Copy, Debug)]
pub struct Cut {
    /// Share of the length along the geometry of the segment.
    share: f64,
    vertex: usize,
    position: [f64; 2],
}

impl Cut {
    pub(crate) fn of(s: &Snap) -> Self {
        Self {
            share: s.share,
            vertex: s.vertex,
            position: s.position,
        }
    }

    pub(crate) fn along(&self, d: u32) -> f64 {
        if d & 1 == 0 {
            self.share
        } else {
            1.0 - self.share
        }
    }
}

/// A directed segment, or a part of it, as travelled.
#[derive(Clone, Copy, Debug)]
pub struct Piece {
    pub segment: u32,
    start: Option<Cut>,
    end: Option<Cut>,
    /// Weight of the junction passed with this piece.
    junction: u32,
}

impl Piece {
    pub(crate) fn new(segment: u32, start: Option<Cut>, end: Option<Cut>, junction: u32) -> Self {
        Self {
            segment,
            start,
            end,
            junction,
        }
    }

    pub(crate) fn finish(&mut self, end: Cut) {
        self.end = Some(end);
    }

    pub(crate) fn part(&self) -> f64 {
        let a = self.start.map_or(0.0, |c| c.along(self.segment));
        let b = self.end.map_or(1.0, |c| c.along(self.segment));
        (b - a).max(0.0)
    }
}

/// A routing graph opened for queries. All methods take `&self`; the working
/// memory belongs to the calling thread, so requests never wait for others.
pub struct Router {
    file: Container,
    meta: serde_json::Value,
    /// By profile; empty for files with hierarchies.
    rules: Vec<Rules>,
}

thread_local! {
    pub(crate) static SPACE: RefCell<Space> = RefCell::default();
}

pub(crate) struct Engine<'a> {
    pub view: View<'a>,
    pub profile: usize,
    pub graph: Graph<'a>,
    /// The truck; `None` for everyone else.
    load: Option<Load>,
    /// Whether it fits, by the number of limits.
    fits: Vec<bool>,
    pub shut: Shut,
}

/// What the file has to search in.
pub(crate) enum Graph<'a> {
    Hierarchy(Hierarchy<'a>),
    Cells {
        rules: &'a Rules,
        map: Map<'a>,
        levels: Vec<Level<'a>>,
    },
}

pub(crate) enum Search<'a> {
    Hierarchy(query::Search<'a>),
    Cells(over::Search<'a>),
}

impl Search<'_> {
    pub fn shortest(
        &self,
        space: &mut Space,
        from: &[Seed],
        to: &[Seed],
        cycle_at: Option<u32>,
    ) -> Result<Option<Path>, Halt> {
        match self {
            Self::Hierarchy(s) => s.shortest(space, from, to, cycle_at),
            Self::Cells(s) => s.shortest(space, from, to, cycle_at),
        }
    }

    fn with_alternatives(
        &self,
        space: &mut Space,
        from: &[Seed],
        to: &[Seed],
        more: usize,
    ) -> Result<Vec<Path>, Halt> {
        match self {
            Self::Hierarchy(s) => s.with_alternatives(space, from, to, more),
            Self::Cells(s) => s.with_alternatives(space, from, to, more),
        }
    }
}

impl Router {
    pub fn open(path: &std::path::Path) -> Result<Self, RouteError> {
        Self::check(Container::open(path, FileKind::Graph)?)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, RouteError> {
        Self::check(Container::from_bytes(bytes, FileKind::Graph)?)
    }

    fn check(file: Container) -> Result<Self, RouteError> {
        let meta: serde_json::Value =
            serde_json::from_slice(&file.section(format::tag::META)?).map_err(|_| Damaged)?;
        let known = match meta["schema"].as_u64() {
            Some(v) if v == u64::from(format::SCHEMA) => !file.has(format::tag::GRADES),
            Some(v) if v == u64::from(format::SCHEMA_TERRAIN) => file.has(format::tag::GRADES),
            Some(v) if v == u64::from(format::SCHEMA_PACKED) => {
                file.has(format::tag::ATTRS)
                    && file.has(format::tag::LIMITS)
                    && !file.has(format::tag::CELLS)
            }
            Some(v) if v == u64::from(format::SCHEMA_CELLS) => file.has(format::tag::CELLS),
            _ => false,
        };
        if !known {
            return Err(geoformat::Error::Invalid("unknown version of the routing graph").into());
        }
        let mut rules = Vec::new();
        if file.has(format::tag::CELLS) {
            for p in Profile::ALL {
                rules.push(format::rules(&file, p as usize)?);
            }
        }
        let router = Self { file, meta, rules };
        for p in router.profiles() {
            router.engine(p, None)?;
        }
        Ok(router)
    }

    /// Profiles this file can answer for: older graphs have no trucks.
    pub fn profiles(&self) -> Vec<Profile> {
        Profile::ALL.into_iter().filter(|p| self.has(*p)).collect()
    }

    pub(crate) fn has_cells(&self) -> bool {
        !self.rules.is_empty()
    }

    fn has(&self, p: Profile) -> bool {
        // The first three are in every graph; a file without one of them is
        // damaged and must not open.
        p != Profile::Truck
            || !self.rules.is_empty()
            || self.file.has(format::tag::hierarchy(p as usize, b'M'))
    }

    pub(crate) fn view(&self) -> Result<View<'_>, RouteError> {
        Ok(View::new(&self.file)?)
    }

    pub(crate) fn file(&self) -> &Container {
        &self.file
    }

    /// What the file says about itself: source, bounds, statistics.
    pub fn meta(&self) -> &serde_json::Value {
        &self.meta
    }

    /// Do times of this profile take slopes into account?
    pub fn uses_relief(&self, profile: Profile) -> bool {
        matches!(profile, Profile::Foot | Profile::Bicycle) && self.file.has(format::tag::GRADES)
    }

    /// Stored sections and their sizes.
    pub fn sections(&self) -> Vec<(String, usize)> {
        self.file
            .sections()
            .map(|(t, n)| (String::from_utf8_lossy(&t).into_owned(), n))
            .collect()
    }

    /// Reads the whole file and checks every checksum. Do it once after the
    /// file is copied; queries survive damage, but may answer wrongly.
    pub fn verify(&self) -> Result<(), RouteError> {
        Ok(self.file.verify()?)
    }

    /// `vehicle` is ignored unless the profile is a truck.
    pub(crate) fn engine(
        &self,
        profile: Profile,
        vehicle: Option<Vehicle>,
    ) -> Result<Engine<'_>, RouteError> {
        let view = View::new(&self.file)?;
        let load = match profile {
            Profile::Truck => {
                let v = vehicle.unwrap_or_default();
                Some(v.load().ok_or(RouteError::BadVehicle)?)
            }
            _ => None,
        };
        let graph = match self.rules.get(profile as usize) {
            Some(rules) => {
                let map = format::cells(&self.file)?;
                Graph::Cells {
                    rules,
                    map,
                    levels: format::costs(&self.file, profile as usize, map.levels())?,
                }
            }
            None => Graph::Hierarchy(format::hierarchy(&self.file, profile as usize)?),
        };
        Ok(Engine {
            profile: profile as usize,
            graph,
            fits: load.map_or_else(Vec::new, |v| {
                view.limits.iter().map(|l| l.lets(&v)).collect()
            }),
            load,
            view,
            shut: Shut::default(),
        })
    }

    /// The same for what a client has asked for.
    pub(crate) fn asked(
        &self,
        profile: Profile,
        vehicle: Option<Vehicle>,
    ) -> Result<Engine<'_>, RouteError> {
        if vehicle.is_some_and(|v| profile != Profile::Truck || v.load().is_none()) {
            return Err(RouteError::BadVehicle);
        }
        if !self.has(profile) {
            return Err(RouteError::NoProfile(profile));
        }
        self.engine(profile, vehicle)
    }

    pub fn route(&self, r: &RouteRequest) -> Result<RouteResponse, RouteError> {
        self.route_with(r, &Cancel::default())
    }

    /// The same, but gives up with [`RouteError::Timeout`] when told to.
    pub fn route_with(
        &self,
        r: &RouteRequest,
        cancel: &Cancel,
    ) -> Result<RouteResponse, RouteError> {
        if r.points.len() < 2 {
            return Err(RouteError::TooFewPoints);
        }
        if r.points.len() > MAX_POINTS {
            return Err(RouteError::TooManyPoints);
        }
        for (i, [lon, lat]) in r.points.iter().enumerate() {
            // Written so that NaN fails too.
            if !(lon.abs() <= 180.0 && lat.abs() <= 90.0) {
                return Err(RouteError::BadPoint(i));
            }
        }
        if r.depart_bearing
            .is_some_and(|b| !(0.0..=360.0).contains(&b))
        {
            return Err(RouteError::BadBearing);
        }
        let once = |r: &RouteRequest| {
            let mut engine = self.asked(r.profile, r.vehicle)?;
            engine.shut = self.shut(&r.avoid_areas, &r.booths)?;
            if cancel.is_cancelled() {
                return Err(RouteError::Timeout);
            }
            SPACE.with_borrow_mut(|space| engine.route(space, r, cancel))
        };
        shut::free(r, once, |found| &mut found.routes[..])
    }
}

impl Engine<'_> {
    pub(crate) fn search<'a>(&'a self, avoid: u32, cancel: &'a Cancel) -> Search<'a> {
        match &self.graph {
            Graph::Hierarchy(h) => Search::Hierarchy(query::Search {
                graph: *h,
                avoid,
                by_junction: self.profile == FOOT,
                fits: &self.fits,
                view: self.view,
                cancel,
            }),
            Graph::Cells { rules, map, levels } => Search::Cells(over::Search {
                net: Net {
                    roads: Roads {
                        view: self.view,
                        profile: self.profile,
                        rules,
                        avoid,
                        fits: &self.fits,
                        shut: &self.shut,
                    },
                    map: *map,
                    levels: levels.clone(),
                    heavy: self.load.is_some_and(|l| l.is_usual_or_larger()),
                },
                cancel,
            }),
        }
    }

    /// States of a key with their phases, the starting one first.
    pub(crate) fn states(&self, key: u32) -> Result<Vec<(u32, u32)>, Damaged> {
        match &self.graph {
            Graph::Hierarchy(h) => Ok(h.states(key).collect()),
            Graph::Cells { rules, .. } => {
                let roads = Roads {
                    view: self.view,
                    profile: self.profile,
                    rules,
                    avoid: 0,
                    fits: &[],
                    shut: &OPEN,
                };
                let list = roads.states(key)?;
                Ok(list.into_iter().map(|s| (phase_of(s), s)).collect())
            }
        }
    }

    pub(crate) fn weight(&self, d: u32) -> Result<u32, Damaged> {
        let s = &self.view.seg(d)?;
        let grade = self.view.grade(d, self.profile)?;
        cost::weight(s, self.profile, (d & 1) as usize, grade).ok_or(Damaged)
    }

    pub(crate) fn open(&self, d: u32) -> bool {
        self.view
            .seg(d)
            .is_ok_and(|s| s.speed[self.profile * 2 + (d & 1) as usize] > 0)
    }

    /// Can this vehicle be on the segment at all?
    pub(crate) fn passable(&self, d: u32) -> bool {
        self.open(d)
            && !self.shut.has(d / 2)
            && (self.load.is_none()
                || self.view.seg(d).is_ok_and(|s| {
                    let l = s.limit[(d & 1) as usize] as usize;
                    l == 0 || self.fits.get(l) == Some(&true)
                }))
    }

    /// Directions in which a snapped point can be left (`end == 0`) or
    /// reached (`end == 1`).
    pub(crate) fn directions(&self, segment: u32, end: usize, islands: bool) -> Vec<u32> {
        let bits = self.view.snap(segment);
        (0..2)
            .filter(|&dir| {
                let connected = bits & snap_bit(self.profile, dir, end) != 0;
                self.passable(segment * 2 + dir as u32) && (islands || connected)
            })
            .map(|dir| segment * 2 + dir as u32)
            .collect()
    }

    pub(crate) fn snap(
        &self,
        p: [f64; 2],
        ends: &[usize],
        islands: bool,
        avoid: u32,
        cancel: &Cancel,
    ) -> Result<Option<Snap>, RouteError> {
        let allowed = |s: u32| {
            let kinds = self.view.segs.get(s as usize).map_or(7, |s| s.kinds());
            kinds & avoid == 0
                && ends
                    .iter()
                    .all(|e| !self.directions(s, *e, islands).is_empty())
        };
        let p = Coord::from_degrees(p[0], p[1]);
        Ok(snap::nearest(&self.view, p, MAX_SNAP, cancel, allowed)?)
    }

    /// Does a directed segment go this way at a place, more or less?
    pub(crate) fn heads(&self, at: &Snap, d: u32, bearing: f64) -> Result<bool, Damaged> {
        let line = self.line(at.segment)?;
        let ahead = geodesy::bearing(line[at.vertex], line[at.vertex + 1]);
        let own = ahead + f64::from(d & 1) * 180.0;
        Ok(crate::import::normalize(own - bearing).abs() <= 90.0)
    }

    /// Roads where a way may begin (`end == 0`) or finish (`end == 1`), the
    /// directions there and how much farther than the nearest they are,
    /// metres. A road cut off from the network of its graph may lead into
    /// another graph, so it does not hide the network behind it.
    pub(crate) fn near(
        &self,
        p: [f64; 2],
        end: usize,
        avoid: u32,
        cancel: &Cancel,
    ) -> Result<Vec<(Snap, Vec<u32>, f64)>, RouteError> {
        let ends: &[usize] = if end == 0 { &[0] } else { &[1] };
        let mut out: Vec<(Snap, Vec<u32>, f64)> = Vec::new();
        for (islands, avoid) in [(true, 0), (false, 0), (false, avoid)] {
            let known = out.iter().any(|(s, ..)| {
                let good = self.view.seg(s.segment * 2);
                (islands || !self.directions(s.segment, end, false).is_empty())
                    && good.is_ok_and(|g| g.kinds() & avoid == 0)
            });
            if known {
                continue;
            }
            if let Some(s) = self.snap(p, ends, islands, avoid, cancel)? {
                let dirs = self.directions(s.segment, end, islands);
                let first = out.first().map_or(s.distance, |f| f.0.distance);
                out.push((s, dirs, s.distance - first));
            }
        }
        Ok(out)
    }

    fn route(
        &self,
        space: &mut Space,
        r: &RouteRequest,
        cancel: &Cancel,
    ) -> Result<RouteResponse, RouteError> {
        let last = r.points.len() - 1;
        let ends = |i: usize| -> &'static [usize] {
            match i {
                0 => &[0],
                i if i == last => &[1],
                _ => &[0, 1],
            }
        };
        let mut snaps = Vec::new();
        let mut near = Vec::new();
        let mut far = None;
        for (i, p) in r.points.iter().enumerate() {
            let any = self.snap(*p, ends(i), true, 0, cancel)?;
            let main = match any {
                Some(s)
                    if ends(i)
                        .iter()
                        .all(|e| !self.directions(s.segment, *e, false).is_empty()) =>
                {
                    Some(s)
                }
                _ => self.snap(*p, ends(i), false, 0, cancel)?,
            };
            if main.is_none() {
                far = far.or(Some(i));
            }
            near.extend(any);
            snaps.extend(main);
        }
        // Points on roads that are cut off from the network may still have a
        // route between them; try that when all of them are such.
        let cut_off = near.len() == r.points.len()
            && near.iter().enumerate().all(|(i, n)| {
                snaps.len() < r.points.len() || snaps[i].distance > n.distance + 20.0
            });
        if cut_off {
            match self.through(space, r, &near, true, cancel) {
                Err(RouteError::NoRoute) => {}
                done => return done,
            }
        }
        if let Some(i) = far {
            return Err(RouteError::PointTooFar(i));
        }
        self.through(space, r, &snaps, false, cancel)
    }

    fn through(
        &self,
        space: &mut Space,
        r: &RouteRequest,
        snaps: &[Snap],
        islands: bool,
        cancel: &Cancel,
    ) -> Result<RouteResponse, RouteError> {
        let avoid = r.avoided();
        let more = if snaps.len() == 2 {
            r.alternatives.min(MAX_ALTERNATIVES)
        } else {
            0
        };
        let mut routes: Vec<Vec<Vec<Piece>>> = Vec::new();
        for (i, pair) in snaps.windows(2).enumerate() {
            let mut from = self.directions(pair[0].segment, 0, islands);
            let to = self.directions(pair[1].segment, 1, islands);
            if let (0, Some(bearing)) = (i, r.depart_bearing) {
                let mut good = from.clone();
                for d in &from {
                    if !self.heads(&pair[0], *d, bearing)? {
                        good.retain(|g| g != d);
                    }
                }
                if !good.is_empty() {
                    from = good;
                }
            }
            let mut found = self.leg(
                space,
                &self.search(avoid, cancel),
                &pair[0],
                &from,
                &pair[1],
                &to,
                more,
            )?;
            if found.is_empty() && avoid != 0 {
                found = self.around(space, avoid, r, i, pair, &from, &to, islands, cancel)?;
            }
            if found.is_empty() {
                return Err(RouteError::NoRoute);
            }
            if i == 0 {
                routes = found.into_iter().map(|l| vec![l]).collect();
            } else {
                routes[0].extend(found.into_iter().next());
            }
        }
        let mut out = Vec::with_capacity(routes.len());
        let gates = self.gates(&routes[0])?;
        for (i, legs) in routes.iter().enumerate() {
            // A private gate is a reason not to go there, but its weight is
            // not in the time: such a route would look better than it is.
            if i == 0 || self.gates(legs)? <= gates {
                out.push(self.assemble(r, legs, snaps, cancel)?);
            }
        }
        // The search orders by weight, which on foot and by bicycle includes
        // the dislike of busy roads. People see the time.
        out.sort_by(|a, b| a.duration.total_cmp(&b.duration));
        let waypoints = snaps
            .iter()
            .map(|s| {
                let name = self.view.name(self.view.seg(s.segment * 2)?.name)?;
                Ok(Waypoint {
                    position: s.position,
                    distance: round(s.distance),
                    name: guide::localized(&name, r.lang).to_owned(),
                })
            })
            .collect::<Result<_, Damaged>>()?;
        Ok(RouteResponse {
            routes: out,
            waypoints,
        })
    }

    /// When a point itself stands on an avoided road: the shortest way out to
    /// the nearest suitable road, then a route without avoided roads.
    #[allow(clippy::too_many_arguments)]
    fn around(
        &self,
        space: &mut Space,
        avoid: u32,
        r: &RouteRequest,
        i: usize,
        pair: &[Snap],
        from: &[u32],
        to: &[u32],
        islands: bool,
        cancel: &Cancel,
    ) -> Result<Vec<Vec<Piece>>, RouteError> {
        let bad = |s: &Snap| self.view.seg(s.segment * 2).map(|s| s.kinds() & avoid != 0);
        let mut chain: Vec<(Snap, u32)> = vec![(pair[0], avoid)];
        if bad(&pair[0])? {
            let Some(s) = self.snap(r.points[i], &[0, 1], islands, avoid, cancel)? else {
                return Ok(Vec::new());
            };
            chain[0].1 = 0;
            chain.push((s, avoid));
        }
        if bad(&pair[1])? {
            let Some(s) = self.snap(r.points[i + 1], &[0, 1], islands, avoid, cancel)? else {
                return Ok(Vec::new());
            };
            chain.push((s, 0));
        }
        if chain.len() == 1 {
            return Ok(Vec::new());
        }
        chain.push((pair[1], 0));
        let mut all: Vec<Piece> = Vec::new();
        for w in chain.windows(2) {
            let ((a, avoid), (b, _)) = (w[0], w[1]);
            // Keep going in the direction of arrival.
            let start = match all.last() {
                Some(p) => vec![p.segment],
                None => from.to_vec(),
            };
            let end = if b.segment == pair[1].segment && b.vertex == pair[1].vertex {
                to.to_vec()
            } else {
                self.directions(b.segment, 1, islands)
            };
            let mut found =
                self.leg(space, &self.search(avoid, cancel), &a, &start, &b, &end, 0)?;
            let Some(mut next) = found.pop() else {
                return Ok(Vec::new());
            };
            if let (Some(l), Some(f)) = (all.last_mut(), next.first())
                && l.segment == f.segment
            {
                l.end = f.end;
                next.remove(0);
            }
            all.extend(next);
        }
        Ok(vec![all])
    }

    /// Routes between two snapped points, best first.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn leg(
        &self,
        space: &mut Space,
        search: &Search,
        a: &Snap,
        from: &[u32],
        b: &Snap,
        to: &[u32],
        more: usize,
    ) -> Result<Vec<Vec<Piece>>, RouteError> {
        let (a, b) = (Cut::of(a), Cut::of(b));
        let part = |d: u32, share: f64| -> Result<u32, Damaged> {
            Ok((f64::from(self.weight(d)?) * share).round() as u32)
        };
        let piece = |d: u32| Piece {
            segment: d,
            start: None,
            end: None,
            junction: 0,
        };
        // (state, cost, directed segment)
        let (mut starts, mut goals) = (Vec::new(), Vec::new());
        let mut direct: Option<(u32, Piece)> = None;
        let same = |d: &u32| to.contains(d) && a.along(*d) <= b.along(*d);
        // Along one road there is nothing to choose from.
        let more = if from.iter().any(same) { 0 } else { more };
        let paths = if self.profile == FOOT {
            for &d in from {
                let s = self.view.seg(d)?;
                let first = if s.restricted(FOOT) {
                    phase::START
                } else {
                    phase::OPEN
                };
                let left = part(d, 1.0 - a.along(d))?;
                for (p, state) in self.states(self.view.ends(d)?.1)? {
                    if p == first {
                        starts.push((state, left, d));
                    }
                }
                if same(&d) {
                    let cost = part(d, b.along(d) - a.along(d))?;
                    direct = Some((
                        cost,
                        Piece {
                            start: Some(a),
                            end: Some(b),
                            ..piece(d)
                        },
                    ));
                }
            }
            for &d in to {
                let closed = self.view.seg(d)?.restricted(FOOT);
                let done = part(d, b.along(d))?;
                for (p, state) in self.states(self.view.ends(d)?.0)? {
                    if closed == (p != phase::OPEN) {
                        goals.push((state, done, d));
                    }
                }
            }
            let (f, g) = (seeds(&starts), seeds(&goals));
            let paths = search.with_alternatives(space, &f, &g, more)?;
            match direct {
                Some((c, p)) if paths.first().is_none_or(|b| c <= b.cost) => {
                    return Ok(vec![vec![p]]);
                }
                _ => paths,
            }
        } else {
            // A state means "at the end of the segment", so the way that is
            // not travelled at the finish is subtracted. `shift` keeps the
            // numbers positive.
            let mut shift = 0;
            for &d in to {
                shift = shift.max(part(d, 1.0 - b.along(d))?);
            }
            for &d in from {
                let state = self.states(d)?.first().ok_or(Damaged)?.1;
                starts.push((state, part(d, 1.0 - a.along(d))?, d));
            }
            for &d in to {
                let rest = shift - part(d, 1.0 - b.along(d))?;
                goals.extend(self.states(d)?.into_iter().map(|(_, s)| (s, rest, d)));
            }
            if from.iter().any(|d| to.contains(d) && !same(d)) {
                // The finish is behind the start on the same segment. That
                // breaks the rule "arriving later costs more", so every pair
                // gets a search of its own.
                let mut best: Option<Path> = None;
                for s in &starts {
                    for g in &goals {
                        let behind = (s.0 == g.0 && !same(&s.2)).then_some(s.0);
                        let p = search.shortest(space, &[(s.0, s.1)], &[(g.0, g.1)], behind)?;
                        if let Some(p) = p
                            && best.as_ref().is_none_or(|b| p.cost < b.cost)
                        {
                            best = Some(p);
                        }
                    }
                }
                Vec::from_iter(best)
            } else {
                let (f, g) = (seeds(&starts), seeds(&goals));
                search.with_alternatives(space, &f, &g, more)?
            }
        };
        let pick = |list: &[(u32, u32, u32)], state: u32| {
            list.iter()
                .filter(|s| s.0 == state)
                .min_by_key(|s| s.1)
                .map(|s| s.2)
                .ok_or(Damaged)
        };
        let mut out = Vec::with_capacity(paths.len());
        for p in &paths {
            let mut pieces = vec![Piece {
                start: Some(a),
                ..piece(pick(&starts, p.first)?)
            }];
            for h in p.hops.iter().filter(|h| h.segment != NONE) {
                pieces.push(Piece {
                    junction: h.weight.saturating_sub(self.weight(h.segment)?),
                    ..piece(h.segment)
                });
            }
            if self.profile == FOOT {
                pieces.push(piece(pick(&goals, p.last)?));
            }
            if let Some(l) = pieces.last_mut() {
                l.end = Some(b);
            }
            out.push(pieces);
        }
        Ok(out)
    }

    fn line(&self, segment: u32) -> Result<Vec<Coord>, Damaged> {
        let mut line = Vec::new();
        self.view.points(segment, &mut line)?;
        Ok(line)
    }

    pub(crate) fn seconds(&self, p: &Piece) -> Result<f64, Damaged> {
        let s = &self.view.seg(p.segment)?;
        let grade = self.view.grade(p.segment, self.profile)?;
        let dir = (p.segment & 1) as usize;
        let whole = cost::duration(s, self.profile, dir, grade).ok_or(Damaged)?;
        // Private gates weigh more than they last.
        let junction = p.junction.saturating_sub(self.gate(p)?);
        Ok(whole * p.part() + f64::from(junction) / 10.0)
    }

    /// Weight of the private gate passed with this piece.
    fn gate(&self, p: &Piece) -> Result<u32, Damaged> {
        if p.junction == 0 {
            return Ok(0);
        }
        let (from, to) = self.view.ends(p.segment)?;
        let n = if self.profile == FOOT { to } else { from };
        let flags = self.view.flags(n)?;
        Ok(cost::gate_weight(flags, self.profile))
    }

    fn gates(&self, legs: &[Vec<Piece>]) -> Result<u32, Damaged> {
        legs.iter().flatten().map(|p| self.gate(p)).sum()
    }

    /// Reads what [`Engine::assemble`] is going to need: many places of the
    /// file at once, not one by one.
    fn warm(&self, pieces: &[Piece]) -> Result<(), Damaged> {
        let parts: Vec<&[Piece]> = pieces.chunks(16).collect();
        spread(&parts, &mut Vec::new(), |line, part| {
            for p in *part {
                self.view.points(p.segment / 2, line)?;
                self.view.name(self.view.seg(p.segment)?.name)?;
                for d in self.view.leaving(self.view.ends(p.segment)?.1)? {
                    self.view.bearing(d)?;
                }
            }
            Ok(())
        })?;
        Ok(())
    }

    pub(crate) fn assemble(
        &self,
        r: &RouteRequest,
        legs: &[Vec<Piece>],
        snaps: &[Snap],
        cancel: &Cancel,
    ) -> Result<Route, RouteError> {
        let mut geometry: Vec<[f64; 2]> = Vec::new();
        let mut line = Vec::new();
        let mut out = Vec::new();
        let mut structures: Vec<(u32, u32)> = Vec::new();
        let mut tolls = Vec::new();
        // The last piece, if it is on a structure.
        let mut bridge = NONE;
        for (i, pieces) in legs.iter().enumerate() {
            // A point exactly at a junction leaves an empty piece.
            let mut kept: Vec<Piece> = pieces.clone();
            kept.retain(|p| {
                let len = self.view.seg(p.segment).map_or(0.0, |s| s.metres());
                p.part() * len > 0.05 || (p.start.is_none() && p.end.is_none())
            });
            if kept.is_empty() {
                kept.extend(pieces.first());
            }
            if cancel.is_cancelled() {
                return Err(RouteError::Timeout);
            }
            self.warm(&kept)?;
            tolls.extend(shut::booths(&self.view, self.profile, &kept)?);
            let mut travelled = Vec::with_capacity(kept.len());
            let start = geometry.len().saturating_sub(1);
            if geometry.is_empty() {
                geometry.push(snaps[i].position);
            }
            for p in &kept {
                let index = geometry.len() - 1;
                self.view.points(p.segment / 2, &mut line)?;
                self.draw(p, &line, &mut geometry)?;
                let span = (index as u32, geometry.len() as u32 - 1);
                if self.view.seg(p.segment)?.flags & flag::STRUCTURE == 0 {
                    bridge = NONE;
                } else if span.0 < span.1 {
                    match structures.last_mut() {
                        // Turning back starts a new stretch.
                        Some(s) if bridge != NONE && bridge != p.segment ^ 1 => s.1 = span.1,
                        _ => structures.push(span),
                    }
                    bridge = p.segment;
                }
                travelled.push(guide::Travel {
                    segment: p.segment,
                    index,
                    distance: self.view.seg(p.segment)?.metres() * p.part(),
                    duration: self.seconds(p)?,
                });
            }
            let end = snaps[i + 1].position;
            if geometry.last() != Some(&end) {
                geometry.push(end);
            }
            if geometry.len() == start + 1 {
                geometry.push(end); // A line needs two points.
            }
            let side = guide::Arrival {
                wanted: r.points[i + 1],
                snapped: end,
                off: snaps[i + 1].distance,
                last: i + 1 == legs.len(),
            };
            let steps = guide::steps(self, &travelled, &geometry, start, &side, r.lang)?;
            out.push(Leg {
                distance: round(travelled.iter().map(|t| t.distance).sum()),
                duration: round(travelled.iter().map(|t| t.duration).sum()),
                steps,
            });
        }
        let mut bbox = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for p in &geometry {
            for k in 0..2 {
                bbox[k] = bbox[k].min(p[k]);
                bbox[k + 2] = bbox[k + 2].max(p[k]);
            }
        }
        Ok(Route {
            distance: round(out.iter().map(|l| l.distance).sum()),
            duration: round(out.iter().map(|l| l.duration).sum()),
            geometry,
            bbox,
            legs: out,
            structures,
            tolls,
        })
    }

    fn draw(&self, p: &Piece, line: &[Coord], out: &mut Vec<[f64; 2]>) -> Result<(), Damaged> {
        let mut push = |p: [f64; 2]| {
            if out.last() != Some(&p) {
                out.push(p);
            }
        };
        let deg = |c: &Coord| [c.lon_deg(), c.lat_deg()];
        let n = line.len();
        let (vertex, forward) = (|c: &Cut| c.vertex + 1, p.segment & 1 == 0);
        // Vertices strictly inside the travelled part, and the cuts.
        let (lo, hi) = if forward {
            (
                p.start.as_ref().map_or(0, vertex),
                p.end.as_ref().map_or(n, vertex),
            )
        } else {
            (
                p.end.as_ref().map_or(0, vertex),
                p.start.as_ref().map_or(n, vertex),
            )
        };
        if let Some(c) = &p.start {
            push(c.position);
        }
        if lo < hi {
            let inner = line.get(lo..hi).ok_or(Damaged)?;
            if forward {
                inner.iter().map(deg).for_each(&mut push);
            } else {
                inner.iter().rev().map(deg).for_each(&mut push);
            }
        }
        if let Some(c) = &p.end {
            push(c.position);
        }
        Ok(())
    }
}

fn seeds(list: &[(u32, u32, u32)]) -> Vec<Seed> {
    list.iter().map(|s| (s.0, s.1)).collect()
}

/// Centimetres and hundredths of a second are enough for people.
pub fn round(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
