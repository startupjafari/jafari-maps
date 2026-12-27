//! Jafari Routing Engine: a road graph built straight from OpenStreetMap data
//! and exact turn-aware route search in the mapped file. The model, the file
//! layout and measurements are in `docs/ROUTING.md`.

mod border;
mod build;
mod cancel;
mod cells;
#[doc(hidden)]
pub mod check;
mod cost;
mod cut;
mod format;
mod gates;
mod guide;
mod heap;
mod heights;
mod import;
mod matrix;
mod over;
mod pages;
mod phrases;
mod query;
mod reach;
mod roads;
mod route;
mod shut;
mod slope;
mod snap;
mod spread;
mod states;
mod table;
mod tags;
mod track;
mod truck;
mod vehicle;
mod zone;

pub use border::Road;
pub use build::{ProfileStats, Stats, build, build_main_roads};
pub use cancel::Cancel;
pub use gates::Gate;
pub use heights::TerrainStats;
pub use matrix::{MAX_PLACES, Matrix, MatrixRequest};
pub use phrases::Lang;
pub use reach::{Aim, Door, Found, Reach, Spot};
pub use route::{
    Avoid, Leg, MAX_ALTERNATIVES, MAX_POINTS, MAX_SNAP, Maneuver, Modifier, Route, RouteError,
    RouteRequest, RouteResponse, Router, Step, Waypoint,
};
pub use shut::{MAX_AREAS, MAX_CORNERS, free};
pub use track::{Fix, Progress, Status, Tracker};
pub use vehicle::Vehicle;
pub use zone::{Field, MAX_MINUTES, MAX_STATES, MAX_ZONES, Shape, Start, Zone, ZoneRequest};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Profile {
    Car,
    Foot,
    Bicycle,
    Truck,
}

impl Profile {
    /// In the order of their numbers in the file.
    pub const ALL: [Self; 4] = [Self::Car, Self::Foot, Self::Bicycle, Self::Truck];

    pub fn name(self) -> &'static str {
        ["car", "foot", "bicycle", "truck"][self as usize]
    }
}
