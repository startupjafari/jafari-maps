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

#[cfg(feature = "map")]
mod map;
