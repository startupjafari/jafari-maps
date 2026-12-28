//! Shadows of buildings, and those that fall into the picture from outside.

use super::Engine;
use super::tiles::Slot;
use crate::camera::View;
use crate::cover::Placement;
use crate::effects::shadow::{Shadow, throwers};

impl Engine {
    /// Shadows and the light on the faces of buildings. They need a Sun
    /// ([`Engine::set_sun`]); without one the usual light stays.
    pub fn set_shadows(&mut self, on: bool) {
        if !on {
            self.drop_effect::<Shadow>();
        } else if !self.has_effect::<Shadow>() {
            self.effect(Shadow::new);
        }
    }

    /// Tiles beside the picture, towards the Sun.
    pub(super) fn casters(&self, view: &View, seen: &[Placement]) -> Vec<Placement> {
        match self.light() {
            Some(sun) if self.has_effect::<Shadow>() && self.growth() > 0.0 => {
                throwers(view, sun, self.profile, &self.data, seen)
            }
            _ => Vec::new(),
        }
    }

    pub(super) fn is_ready(&self, p: &Placement) -> bool {
        matches!(self.tiles.get(&p.id), Some(Slot::Ready(_)))
    }
}
