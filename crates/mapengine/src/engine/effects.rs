//! Effects, the Sun and the motion without an end.

use super::Engine;
use crate::effects::{Effect, Profile};
use crate::render::Gpu;
use crate::sun::Sun;

impl Engine {
    /// The effect, made now if it is off. It will be drawn again: ask only
    /// to change it.
    pub fn effect<T: Effect>(&mut self, make: impl FnOnce(&Gpu) -> T) -> &mut T {
        self.edition += 1;
        self.dirty = true;
        let gpu = self.renderer.gpu();
        self.effects.get(|| make(gpu))
    }

    /// Switches an effect off and frees what it has.
    pub fn drop_effect<T: Effect>(&mut self) {
        if self.effects.remove::<T>() {
            self.edition += 1;
            self.dirty = true;
        }
    }

    pub fn has_effect<T: Effect>(&self) -> bool {
        self.effects.has::<T>()
    }

    /// `None`: even light at any time, as at the start.
    pub fn set_sun(&mut self, s: Option<Sun>) {
        if s != self.sun {
            self.sun = s;
            self.edition += 1;
            self.dirty = true;
        }
    }

    pub fn sun(&self) -> Option<Sun> {
        self.sun
    }

    /// Only for effects.
    pub fn set_profile(&mut self, p: Profile) {
        if p != self.profile {
            self.profile = p;
            self.effects_changed();
        }
    }

    pub fn profile(&self) -> Profile {
        self.profile
    }

    /// The host stops the background while nobody sees the map. Its clock
    /// stands, so nothing jumps afterwards.
    pub fn set_background(&mut self, on: bool) {
        // What the turning globe has left behind is caught up with.
        self.dirty |= self.background != on && self.spin != 0.0;
        self.background = on;
    }

    /// The background may move, if there is any.
    pub(super) fn background_runs(&self) -> bool {
        self.background && !self.reduced_motion && self.profile != Profile::Performance
    }

    /// Frames are needed although nothing changes: [`Engine::idle`] does not
    /// know about them.
    pub fn ambient(&self) -> bool {
        self.ambient && self.background_runs() || self.spins()
    }

    pub(super) fn effects_changed(&mut self) {
        self.dirty |= !self.effects.is_empty();
    }
}
