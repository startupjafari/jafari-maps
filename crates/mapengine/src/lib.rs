//! Jafari Map Engine: turns GeoFormat tiles into pictures with wgpu.
//!
//! No platform dependencies: the host owns the window or canvas, the network
//! and the clock. See `docs/MAP_ENGINE.md`.

pub mod anim;
#[cfg(feature = "render")]
pub mod axes;
pub mod camera;
pub mod cells;
pub mod cluster;
pub mod contour;
pub mod cover;
#[cfg(feature = "render")]
pub mod effects;
#[cfg(feature = "render")]
pub mod engine;
pub mod icons;
pub mod labels;
pub mod overlay;
pub mod pick;
#[cfg(feature = "render")]
pub mod picture;
pub mod prepare;
#[cfg(feature = "render")]
pub mod relief;
#[cfg(feature = "render")]
pub mod render;
pub mod rings;
pub mod sdf;
#[cfg(feature = "render")]
pub mod shade;
#[cfg(feature = "render")]
pub mod shaders;
pub mod style;
#[cfg(feature = "render")]
pub mod sun;
pub mod terrain;
pub mod text;
pub mod triangulate;
#[cfg(feature = "render")]
pub mod worlds;

#[cfg(feature = "render")]
pub use wgpu;
