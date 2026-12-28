//! What an application needs to show places: a camera led along a path, and a
//! divider between two pictures of the same ground.

use super::Engine;
use crate::anim::{Animation, Voyage};
use crate::camera::Camera;

/// The host leads the camera, frame by frame and by a clock of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Guide {
    #[default]
    None,
    /// The camera stands, but the show goes on.
    Resting,
    Moving,
}

impl Engine {
    /// Puts the camera on the flight from one place to another, `k` of the
    /// time from 0 to 1. The map is moving until [`Engine::rest`]; any other
    /// movement of the camera ends the show, see [`Engine::guided`].
    pub fn travel(&mut self, from: Camera, to: Camera, k: f64) {
        self.animation = None;
        self.voyage = None;
        self.inertia = None;
        self.set_spin(0.0);
        self.airless.level = None;
        self.follow = true;
        let k = if k.is_finite() { k } else { 1.0 };
        match self.voyage(from, to) {
            Some((a, b)) => self.arrive(Voyage::fly(a, b, 0.0, self.viewport.width).part(k)),
            None => self.set(self.flight(from, to).part(k)),
        }
        self.clear();
        self.guide = Guide::Moving;
        self.dirty = true;
    }

    /// The camera of a show stops where it is.
    pub fn rest(&mut self) {
        if self.guide == Guide::Moving {
            self.guide = Guide::Resting;
            self.dirty = true;
        }
    }

    /// False when something else has moved or stopped the camera since the
    /// last [`Engine::travel`].
    pub fn guided(&self) -> bool {
        self.guide != Guide::None
    }

    pub(super) fn led(&self) -> bool {
        self.guide == Guide::Moving
    }

    pub(super) fn leave_guide(&mut self) {
        // Names wait for the end of a movement.
        self.dirty |= self.led();
        self.guide = Guide::None;
    }

    /// How long such a flight should take, ms.
    pub fn travel_time(&self, from: Camera, to: Camera) -> f64 {
        if let Some((a, b)) = self.voyage(from, to) {
            return Voyage::fly(a, b, 0.0, self.viewport.width).leisure();
        }
        self.flight(from, to).leisure()
    }

    fn flight(&self, from: Camera, to: Camera) -> Animation {
        let [from, to] = [from, to].map(|c| c.sanitized(&self.viewport, self.space()));
        Animation::fly(from, to, 0.0, self.viewport.width)
    }

    /// Puts a divider at 0..=1 of the width. Pictures of one side end there;
    /// without a divider all of them are on the whole map.
    pub fn set_compare(&mut self, at: Option<f64>) {
        let at = at.filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 1.0));
        if at != self.compare {
            // Where it stands does not change what lies on the ground.
            self.edition += u64::from(at.is_some() != self.compare.is_some());
            self.compare = at;
            self.dirty = true;
        }
    }
}
