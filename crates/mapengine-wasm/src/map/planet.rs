//! Bodies other than the Earth: the sphere, its polar frames and the pictures
//! that lie in them.

use super::{FRAME, Map, error};
use geocore::Frame;
use mapengine::engine::{Engine, PlanetLayer};
use wasm_bindgen::prelude::*;

fn frame(n: u8) -> Result<Frame, JsError> {
    let f = Frame::ALL.get(usize::from(n)).copied();
    f.ok_or_else(|| error("no such frame"))
}

impl Map {
    /// Lists of tiles of all frames, that of the screen first; the zooms tell
    /// the frame, see [`Map::wanted`].
    pub(super) fn in_frames(&mut self, list: impl Fn(&mut Engine) -> Vec<u32>) -> Vec<u32> {
        let here = self.engine.body_frame();
        let mut all: Vec<Frame> = self.engine.frames().collect();
        all.sort_by_key(|f| *f != here);
        let mut out = Vec::new();
        for f in all {
            let mut tiles = self.engine.within(f, &list).unwrap_or_default();
            for t in tiles.as_chunks_mut::<3>().0 {
                t[0] += FRAME * f as u32;
            }
            out.append(&mut tiles);
        }
        out
    }
}

#[wasm_bindgen]
impl Map {
    /// The map is of a sphere of this radius, metres. Before anything else.
    pub fn set_body(&mut self, radius: f64) {
        self.engine.set_body(radius);
    }

    /// Frames: 0 main, 1 north, 2 south. The dataset has tiles in this one.
    pub fn add_frame(&mut self, n: u8, max_zoom: u8) -> Result<(), JsError> {
        self.engine.add_frame(frame(n)?, max_zoom);
        Ok(())
    }

    /// The same for the heights; after `add_frame` and `set_terrain`.
    pub fn add_terrain_frame(&mut self, n: u8, max_zoom: u8) -> Result<(), JsError> {
        self.engine.add_terrain_frame(frame(n)?, max_zoom);
        Ok(())
    }

    /// The frame on the screen now.
    pub fn body_frame(&self) -> u8 {
        self.engine.body_frame() as u8
    }

    /// `zooms`: first and last one in the main, the north and the south frame,
    /// -1 where there is no file. `fresh`: other contents than before.
    pub fn set_planet_layer(
        &mut self,
        id: &str,
        zooms: &[i8],
        opacity: f32,
        order: i32,
        fresh: bool,
    ) -> Result<(), JsError> {
        let &[a, b, c, d, e, f] = zooms else {
            return Err(error("zooms need six numbers"));
        };
        let layer = PlanetLayer {
            zooms: [[a, b], [c, d], [e, f]]
                .map(|[min, max]| Some([u8::try_from(min).ok()?, u8::try_from(max).ok()?])),
            opacity,
            order,
        };
        self.engine.set_planet_layer(id, Some(layer), fresh);
        Ok(())
    }
}
