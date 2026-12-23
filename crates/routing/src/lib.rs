//! Jafari Routing Engine: a road graph built straight from OpenStreetMap data
//! and exact turn-aware route search in the mapped file. The model, the file
//! layout and measurements are in `docs/ROUTING.md`.

mod build;
#[doc(hidden)]
pub mod check;
mod contract;
mod cost;
mod format;
mod guide;
mod heap;
mod heights;
mod import;
mod phrases;
mod query;
mod route;
mod slope;
mod snap;
mod states;
mod tags;

pub use build::{ProfileStats, Stats, build};
pub use heights::TerrainStats;
pub use phrases::Lang;
pub use route::{
    Avoid, Leg, MAX_ALTERNATIVES, MAX_POINTS, MAX_SNAP, Maneuver, Modifier, Route, RouteError,
    RouteRequest, RouteResponse, Router, Step, Waypoint,
};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Profile {
    Car,
    Foot,
    Bicycle,
}

impl Profile {
    /// In the order of their numbers in the file.
    pub const ALL: [Self; 3] = [Self::Car, Self::Foot, Self::Bicycle];

    pub fn name(self) -> &'static str {
        ["car", "foot", "bicycle"][self as usize]
    }
}
