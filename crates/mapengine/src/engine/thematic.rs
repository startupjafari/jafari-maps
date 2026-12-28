//! Data of the application drawn by effects: wind, flows, cells, heat, events.

use super::Engine;
use crate::effects::flow::{Flow, Flows};
use crate::effects::heat::{Heat, Points};
use crate::effects::hexes::{Cells, Hexes};
use crate::effects::moments::{Moment, Moments, Timed};
use crate::effects::solids::{Body, Solids};
use crate::effects::wind::{Field, Wind};
use crate::effects::{Effect, Hit, Layered};

impl Engine {
    /// Another field takes the place of the old one in `ms`; `None`: no wind.
    /// The colour of the theme if there is none. `density`: 1 is usual.
    pub fn set_wind(
        &mut self,
        field: Option<Field>,
        color: Option<[f32; 4]>,
        density: f64,
        ms: f32,
    ) {
        let Some(field) = field else {
            return self.drop_effect::<Wind>();
        };
        if let Some(w) = self.there::<Wind>() {
            w.change(field, ms);
            w.look(color, density);
        } else {
            self.effect(|gpu| Wind::new(gpu, field))
                .look(color, density);
        }
    }

    /// Colour and density alone; the field stays.
    pub fn restyle_wind(&mut self, color: Option<[f32; 4]>, density: f64) {
        if let Some(w) = self.there::<Wind>() {
            w.look(color, density);
        }
    }

    /// The same id again replaces the lines; `None` removes them.
    pub fn set_flows(&mut self, id: &str, data: Option<Flows>) {
        match data {
            Some(d) => {
                // Found by the pointer before the next frame.
                let view = self.view();
                self.effect(Flow::new).set(&view, id, d);
            }
            None => self.take::<Flow>(id),
        }
    }

    pub fn set_hexes(&mut self, id: &str, data: Option<Cells>) {
        match data {
            Some(d) => self.effect(Hexes::new).set(id, d),
            None => self.take::<Hexes>(id),
        }
    }

    pub fn set_heat(&mut self, id: &str, data: Option<Points>) {
        match data {
            Some(d) => self.effect(Heat::new).set(id, d),
            None => self.take::<Heat>(id),
        }
    }

    /// A planned building or a model on the ground.
    pub fn set_solids(&mut self, id: &str, data: Option<Body>) {
        match data {
            Some(d) => self.effect(Solids::new).set(id, d),
            None => self.take::<Solids>(id),
        }
    }

    pub fn set_moments(&mut self, id: &str, data: Option<&Moments>) {
        let Some(d) = data else {
            return self.take::<Timed>(id);
        };
        self.dirty = true;
        let gpu = self.renderer.gpu();
        self.effects.get(|| Timed::new(gpu)).set(gpu, id, d);
    }

    /// Called for every frame of a history: the ground stays as it is drawn.
    pub fn show_moment(&mut self, id: &str, m: Moment) {
        if let Some(e) = self.effects.tell::<Timed>() {
            self.dirty |= e.show(id, m);
        }
    }

    /// An effect without data is off.
    fn take<T: Layered>(&mut self, id: &str) {
        if let Some(e) = self.there::<T>() {
            e.remove(id);
            if e.is_empty() {
                self.drop_effect::<T>();
            }
        }
    }

    /// An effect that is on, to be changed.
    fn there<T: Effect>(&mut self) -> Option<&mut T> {
        self.has_effect::<T>()
            .then(|| self.effect(|_| unreachable!("it is there")))
    }

    /// 0..=1, of flows, cells, heat and events with this id.
    pub fn set_thematic_opacity(&mut self, id: &str, opacity: f32) {
        if let Some(e) = self.there::<Flow>() {
            e.set_opacity(id, opacity);
        }
        if let Some(e) = self.there::<Hexes>() {
            e.set_opacity(id, opacity);
        }
        if let Some(e) = self.there::<Heat>() {
            e.set_opacity(id, opacity);
        }
        if let Some(e) = self.there::<Solids>() {
            e.set_opacity(id, opacity);
        }
        if let Some(e) = self.there::<Timed>() {
            e.set_opacity(id, opacity);
        }
    }

    /// Flows near a place of the screen and cells at it, the topmost first.
    pub fn thematic_at(&self, at: [f64; 2], radius: f64) -> (Vec<Hit>, Vec<Hit>) {
        let view = self.view();
        let flows = self.effects.peek::<Flow>();
        let hexes = self.effects.peek::<Hexes>();
        (
            flows.map_or_else(Vec::new, |e| e.at(&view, at, radius)),
            hexes.map_or_else(Vec::new, |e| e.at(&view, at)),
        )
    }
}
