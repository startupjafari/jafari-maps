//! Browser bindings of Jafari Map Engine. Plain numbers and typed arrays
//! cross the border; `@jafari/maps` turns them into its public types.
#![cfg(target_arch = "wasm32")]

use wasm_bindgen::prelude::*;

fn error(e: impl std::fmt::Display) -> JsError {
    JsError::new(&e.to_string())
}

/// Decodes and prepares a tile blob; the result goes to `Map::tile_ready`.
#[cfg(feature = "worker")]
#[wasm_bindgen]
pub fn prepare_tile(zoom: u8, blob: &[u8]) -> Result<Vec<u8>, JsError> {
    mapengine::prepare::prepare_blob(zoom, blob)
        .map(|p| p.to_bytes())
        .map_err(error)
}

/// Decodes a terrain blob; the result goes to `Map::tile_ready` as well. The
/// slopes are those on a sphere of `radius` metres, 0: on the Earth.
#[cfg(feature = "worker")]
#[wasm_bindgen]
pub fn prepare_terrain(
    z: u8,
    x: u32,
    y: u32,
    radius: f64,
    blob: &[u8],
) -> Result<Vec<u8>, JsError> {
    let id = geocore::TileId::new(z, x, y).ok_or_else(|| error("no such tile"))?;
    let circumference = match radius > 0.0 {
        true => std::f64::consts::TAU * radius,
        false => mapengine::camera::EQUATOR,
    };
    mapengine::terrain::prepare_terrain_on(circumference, id, blob)
        .map(|t| t.to_bytes())
        .map_err(error)
}

/// Contour lines of a tile from the blob of the terrain tile of zoom `source`
/// that contains it.
#[cfg(feature = "worker")]
#[wasm_bindgen]
pub fn prepare_contours(
    z: u8,
    x: u32,
    y: u32,
    source: u8,
    blob: &[u8],
) -> Result<Vec<u8>, JsError> {
    let id = geocore::TileId::new(z, x, y).ok_or_else(|| error("no such tile"))?;
    mapengine::contour::prepare_contours(id, source, blob)
        .map(|p| p.to_bytes())
        .map_err(error)
}

#[cfg(feature = "map")]
mod map;
