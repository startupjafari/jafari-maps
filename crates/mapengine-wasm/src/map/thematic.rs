//! Wind, flows, cells, heat and events. The SDK has checked the data before; here
//! only what would not fit together is an error.

use super::{Map, error};
use mapengine::effects::Hit;
use mapengine::effects::flow::Flows;
use mapengine::effects::heat::Points;
use mapengine::effects::hexes::{Cell, Cells};
use mapengine::effects::moments::{Moment, Moments};
use mapengine::effects::solids::Body;
use mapengine::effects::wind::Field;
use wasm_bindgen::prelude::*;

fn pairs(all: &[f64]) -> Vec<[f64; 2]> {
    all.as_chunks().0.to_vec()
}

fn parse(cells: &str) -> Result<Vec<Cell>, JsError> {
    let all: Option<_> = cells.split_ascii_whitespace().map(Cell::parse).collect();
    all.ok_or_else(|| error("not a cell of H3"))
}

fn outline(color: &[f32], width: f32) -> Option<([f32; 4], f32)> {
    Some((color.try_into().ok()?, width))
}

#[wasm_bindgen]
impl Map {
    /// `bounds` is west, south, east, north; speeds are in m/s, rows from the
    /// north. Without a `color` that of the theme. The old field turns into
    /// this one in `ms`.
    #[expect(clippy::too_many_arguments)]
    pub fn set_wind(
        &mut self,
        bounds: &[f64],
        columns: usize,
        rows: usize,
        east: &[f32],
        north: &[f32],
        color: &[f32],
        density: f64,
        ms: f32,
    ) -> Result<(), JsError> {
        let field = bounds
            .try_into()
            .ok()
            .and_then(|b| Field::new(b, columns, rows, east, north))
            .ok_or_else(|| error("not a field of wind"))?;
        let color = color.try_into().ok();
        self.engine.set_wind(Some(field), color, density, ms);
        Ok(())
    }

    pub fn remove_wind(&mut self) {
        self.engine.set_wind(None, None, 1.0, 0.0);
    }

    /// `coords` are lng, lat of all lines, `ends` say where each of them ends.
    /// The other lists have one entry for every line. No `outline`: none.
    #[expect(clippy::too_many_arguments)]
    pub fn set_flows(
        &mut self,
        id: &str,
        coords: &[f64],
        ends: &[u32],
        arc: bool,
        height: f64,
        widths: Vec<f32>,
        colors: &[u8],
        speeds: Vec<f32>,
        outline_color: &[f32],
        outline_width: f32,
        order: i32,
    ) -> Result<(), JsError> {
        let all = pairs(coords);
        let mut lines = Vec::with_capacity(ends.len());
        let mut from = 0;
        for end in ends {
            let to = *end as usize;
            let line = all.get(from..to).ok_or_else(|| error("not lines"))?;
            lines.push(line.to_vec());
            from = to;
        }
        let colors = colors.as_chunks().0.to_vec();
        if [widths.len(), colors.len(), speeds.len()] != [lines.len(); 3] {
            return Err(error("not lines"));
        }
        let data = Flows {
            lines,
            arc,
            height,
            widths,
            colors,
            speeds,
            outline: outline(outline_color, outline_width),
            order,
        };
        self.engine.set_flows(id, Some(data));
        Ok(())
    }

    /// `cells` are indexes of H3 with a space between them. `heights` is empty
    /// or has one entry for every cell, like `colors`.
    #[expect(clippy::too_many_arguments)]
    pub fn set_hexes(
        &mut self,
        id: &str,
        cells: &str,
        colors: &[u8],
        heights: Vec<f32>,
        outline_color: &[f32],
        outline_width: f32,
        order: i32,
    ) -> Result<(), JsError> {
        let cells = parse(cells)?;
        let colors = colors.as_chunks().0.to_vec();
        if colors.len() != cells.len() || !heights.is_empty() && heights.len() != cells.len() {
            return Err(error("not cells"));
        }
        let data = Cells {
            cells,
            colors,
            heights,
            outline: outline(outline_color, outline_width),
            order,
        };
        self.engine.set_hexes(id, Some(data));
        Ok(())
    }

    /// Points are `coords` or, if there are any, the middles of `cells`.
    /// `ramp` are colours of 4 numbers from the coldest to the hottest.
    #[expect(clippy::too_many_arguments)]
    pub fn set_heat(
        &mut self,
        id: &str,
        coords: &[f64],
        cells: &str,
        weights: Vec<f32>,
        radius: f64,
        ramp: &[f32],
        order: i32,
    ) -> Result<(), JsError> {
        let mut points = pairs(coords);
        if !cells.is_empty() {
            let center = |c: Cell| [c.center().lon_deg(), c.center().lat_deg()];
            points = parse(cells)?.into_iter().map(center).collect();
        }
        let data = Points {
            points,
            weights,
            radius,
            ramp: ramp.as_chunks().0.to_vec(),
            order,
        };
        self.engine.set_heat(id, Some(data));
        Ok(())
    }

    /// Events in time: `coords` are lng, lat; the other lists have one entry
    /// for every point, `times` in any unit from any start.
    #[expect(clippy::too_many_arguments)]
    pub fn set_moments(
        &mut self,
        id: &str,
        coords: &[f64],
        times: Vec<f32>,
        widths: Vec<f32>,
        flares: Vec<f32>,
        colors: &[u8],
        order: i32,
    ) -> Result<(), JsError> {
        let data = Moments {
            points: pairs(coords),
            times,
            widths,
            flares,
            colors: colors.as_chunks().0.to_vec(),
            order,
        };
        let n = data.points.len();
        let lists = [data.times.len(), data.widths.len(), data.flares.len()];
        if lists != [n; 3] || data.colors.len() != n {
            return Err(error("not events"));
        }
        self.engine.set_moments(id, Some(&data));
        Ok(())
    }

    /// Triangles: `coords` are lng, lat of three corners each, `heights` metres
    /// above the ground for every corner, `colors` four bytes for every triangle.
    pub fn set_solids(
        &mut self,
        id: &str,
        coords: &[f64],
        heights: Vec<f32>,
        colors: &[u8],
        order: i32,
    ) -> Result<(), JsError> {
        let data = Body {
            corners: pairs(coords),
            heights,
            colors: colors.as_chunks().0.to_vec(),
            order,
        };
        let n = data.colors.len() * 3;
        if [data.corners.len(), data.heights.len()] != [n; 2] {
            return Err(error("not triangles"));
        }
        self.engine.set_solids(id, Some(data));
        Ok(())
    }

    /// What has happened by `at`; `flare` is how long an event flares up in
    /// the same unit, `rest` what is left of its colour later.
    pub fn show_moment(&mut self, id: &str, at: f32, flare: f32, rest: f32) {
        self.engine.show_moment(id, Moment { at, flare, rest });
    }

    /// Flows, cells, heat, bodies or events with this id.
    pub fn remove_thematic(&mut self, id: &str) {
        self.engine.set_flows(id, None);
        self.engine.set_hexes(id, None);
        self.engine.set_heat(id, None);
        self.engine.set_moments(id, None);
        self.engine.set_solids(id, None);
    }

    pub fn set_thematic_opacity(&mut self, id: &str, opacity: f32) {
        self.engine.set_thematic_opacity(id, opacity);
    }

    /// The same twelve values as of `query_overlays` for every hit; kind 3 is a
    /// flow, 4 a cell. Flows come first.
    pub fn query_thematic(&self, x: f64, y: f64, radius: f64) -> js_sys::Array {
        let out = js_sys::Array::new();
        let (flows, cells) = self.engine.thematic_at([x, y], radius);
        let kinds = flows
            .iter()
            .map(|h| (3.0, h))
            .chain(cells.iter().map(|h| (4.0, h)));
        for (kind, h) in kinds {
            let Hit {
                overlay,
                index,
                at,
                min,
                max,
            } = h;
            let (lng, lat) = self.engine.lnglat(*at);
            let [w, s, e, n] = self.engine.bounds(*min, *max);
            // Lines are followed over the 180th meridian: back into the world.
            let turn = |v: f64| ((v + 180.0) / 360.0).floor() * 360.0;
            let (lng, shift) = (lng - turn(lng), turn(w));
            out.push(&overlay.into());
            for v in [
                kind,
                1.0,
                f64::from(*index),
                -1.0,
                lng,
                lat,
                w - shift,
                s,
                e - shift,
                n,
            ] {
                out.push(&v.into());
            }
            out.push(&js_sys::Uint32Array::new_with_length(0).into());
        }
        out
    }
}
