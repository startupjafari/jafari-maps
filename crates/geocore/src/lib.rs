//! Jafari GeoCore: the shared geographic foundation of Jafari Maps.
//!
//! No I/O and no platform dependencies: the same code runs in the server, in
//! native applications and in the browser (wasm32).

pub mod body;
pub mod coord;
pub mod feature;
pub mod geodesy;
pub mod hilbert;
pub mod mercator;
pub mod schema;
pub mod varint;

pub use body::{Body, Frame};
pub use coord::{BBox, Coord};
pub use feature::{Attrs, Feature, FeatureId, Geometry, Polygon, SourceKind};
pub use mercator::{TileId, WorldPoint};
pub use schema::{Class, Layer};
