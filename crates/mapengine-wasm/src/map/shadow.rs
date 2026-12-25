//! Shadows, and buildings that stand out.

use super::{Map, error, id_of};
use mapengine::engine::HeightColors;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
impl Map {
    /// Seen while the Sun of `set_sun` shines.
    pub fn set_shadows(&mut self, on: bool) {
        self.engine.set_shadows(on);
    }

    /// Ids as `query` gives them.
    pub fn set_selected(&mut self, ids: Vec<String>) -> Result<(), JsError> {
        let ids: Option<_> = ids.iter().map(|i| id_of(i)).collect();
        self.engine
            .set_selected(ids.ok_or_else(|| error("not the id of an object"))?);
        Ok(())
    }

    /// `from`: decimetres, ascending, with a colour `0xRRGGBB` each. Nothing in
    /// them: the colours of the style.
    pub fn set_height_colors(&mut self, from: &[u32], colors: &[u32], unknown: u32) {
        let steps: Vec<_> = from.iter().copied().zip(colors.iter().copied()).collect();
        self.engine
            .set_height_colors((!steps.is_empty()).then_some(HeightColors { steps, unknown }));
    }
}
