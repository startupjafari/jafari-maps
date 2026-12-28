//! Additions to the picture that can be switched on and off: the sky, shadows,
//! wind, flows. Each is a file here with a shader of its own; the map knows
//! them only as [`Effect`]. See "Эффекты" in `docs/MAP_ENGINE.md`.

// One line per effect, in alphabetical order.
pub mod flow;
pub mod flyers;
pub mod heat;
pub mod hexes;
pub mod moments;
pub mod orb;
pub mod shadow;
pub mod sky;
pub mod solids;
pub mod wind;
pub mod world;

mod parts;
pub use parts::{Hit, Layered};

use crate::camera::View;
use crate::render::{Frame, Gpu, Lit};
use crate::style::Look;
use crate::sun::Sun;
use std::any::{Any, type_name};

/// One addition to the picture, with its own pipelines, buffers and group 2.
///
/// It is made when it is first switched on and dropped when it is switched
/// off, see [`Engine::effect`](crate::engine::Engine::effect).
pub trait Effect: Any {
    /// Effects of one stage are drawn from the lowest rank to the highest.
    fn rank(&self) -> i32;

    /// `ms` have passed since the last frame. Finite changes go by them, the
    /// endless motion only by [`Context::ambient`].
    fn step(&mut self, c: &Context, ms: f32) -> Pulse;

    /// Changes whenever the effect looks different at [`Stage::Ground`]: the
    /// pictures that cover the raised surface are redrawn only then.
    fn ground(&self) -> u64 {
        0
    }

    /// Uploads, and passes that come before the main one. Group 0 is
    /// [`Gpu::group`] with [`Gpu::slot`].
    fn prepare(&mut self, _gpu: &Gpu, _encoder: &mut wgpu::CommandEncoder, _f: &Frame) {}

    /// The map stands and the ground will be raised at some time: what that
    /// needs may be made now.
    fn warm(&mut self, _gpu: &Gpu) {}

    /// Called for every stage of every frame. Groups 0 and 1 are set and must
    /// stay; `draw` of group 0 means nothing here.
    fn draw(&self, stage: Stage, pass: &mut wgpu::RenderPass, f: &Frame);

    /// Buildings are drawn with this instead of their usual light. Of the
    /// first effect that has one.
    fn lit(&self) -> Option<&Lit> {
        None
    }

    /// Strength of the light that throws shadows, `time.z` of the shaders.
    fn direct(&self) -> f32 {
        0.0
    }

    /// On the GPU, now.
    fn bytes(&self) -> usize;
}

/// What an effect needs after a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pulse {
    Still,
    /// A change that comes to an end: the map is not idle before that.
    Busy,
    /// Motion without an end: more frames, but the map may be idle.
    Ambient,
}

/// Places in the main pass, from the lowest to the highest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Over the background, under the map.
    Sky,
    /// On all layers of the map, under raised buildings and what the application
    /// draws. `slice`: into the pictures that cover the raised surface, with
    /// other targets than the screen; then nothing is drawn on the screen.
    Ground { slice: bool },
    /// After the buildings, whose depth is still there.
    Solid,
    /// Over everything but labels and marks.
    Above,
    /// Over those as well.
    Top,
}

/// How much the map may cost.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Profile {
    /// Nothing moves without an end.
    Performance,
    #[default]
    Balanced,
    Ultra,
}

/// What a step depends on.
pub struct Context<'a> {
    pub view: &'a View,
    pub look: &'a Look,
    /// `None`: the usual even light.
    pub sun: Option<Sun>,
    /// 0 = flat buildings, 1 = full height.
    pub growth: f32,
    pub profile: Profile,
    pub reduced_motion: bool,
    /// Milliseconds the background has moved on; 0 while it stands still.
    pub ambient: f32,
}

/// Those that are switched on, by rank.
#[derive(Default)]
pub struct Effects {
    list: Vec<(i32, &'static str, Box<dyn Effect>)>,
}

impl Effects {
    fn find<T: Effect>(&self) -> Option<usize> {
        self.list.iter().position(|e| {
            let e: &dyn Any = &*e.2;
            e.is::<T>()
        })
    }

    pub(crate) fn has<T: Effect>(&self) -> bool {
        self.find::<T>().is_some()
    }

    pub(crate) fn peek<T: Effect>(&self) -> Option<&T> {
        let e: &dyn Any = &*self.list[self.find::<T>()?].2;
        e.downcast_ref()
    }

    /// To tell it something that by itself changes nothing on the screen.
    pub(crate) fn tell<T: Effect>(&mut self) -> Option<&mut T> {
        let i = self.find::<T>()?;
        let e: &mut dyn Any = &mut *self.list[i].2;
        e.downcast_mut()
    }

    pub(crate) fn get<T: Effect>(&mut self, make: impl FnOnce() -> T) -> &mut T {
        let i = self.find::<T>().unwrap_or_else(|| {
            let e = make();
            // The name settles the order of equal ranks: it must not depend
            // on what was switched on first.
            let key = (e.rank(), type_name::<T>());
            let i = self.list.partition_point(|e| (e.0, e.1) < key);
            self.list.insert(i, (key.0, key.1, Box::new(e)));
            i
        });
        let e: &mut dyn Any = &mut *self.list[i].2;
        e.downcast_mut().expect("found by its type")
    }

    pub(crate) fn remove<T: Effect>(&mut self) -> bool {
        let found = self.find::<T>();
        if let Some(i) = found {
            self.list.remove(i);
        }
        found.is_some()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// Whether any is busy, and whether any moves without an end.
    pub(crate) fn step(&mut self, c: &Context, ms: f32) -> (bool, bool) {
        let (mut busy, mut ambient) = (false, false);
        for e in &mut self.list {
            match e.2.step(c, ms) {
                Pulse::Still => {}
                Pulse::Busy => busy = true,
                Pulse::Ambient => ambient = true,
            }
        }
        (busy, ambient)
    }

    pub(crate) fn ground(&self) -> impl Iterator<Item = u64> {
        self.list.iter().map(|e| e.2.ground())
    }

    pub(crate) fn prepare(&mut self, gpu: &Gpu, encoder: &mut wgpu::CommandEncoder, f: &Frame) {
        for e in &mut self.list {
            e.2.prepare(gpu, encoder, f);
        }
    }

    pub(crate) fn warm(&mut self, gpu: &Gpu) {
        for e in &mut self.list {
            e.2.warm(gpu);
        }
    }

    pub(crate) fn lit(&self) -> Option<&Lit> {
        self.list.iter().find_map(|e| e.2.lit())
    }

    pub(crate) fn direct(&self) -> f32 {
        self.list.iter().map(|e| e.2.direct()).fold(0.0, f32::max)
    }

    /// `group` is group 0 of this pass; `drape` lays shadows on the ground of
    /// a slice.
    pub(crate) fn draw(
        &self,
        stage: Stage,
        gpu: &Gpu,
        group: &wgpu::BindGroup,
        pass: &mut wgpu::RenderPass,
        f: &Frame,
        drape: &dyn Fn(&mut wgpu::RenderPass, &Lit),
    ) {
        for e in &self.list {
            pass.set_bind_group(0, group, &[0]);
            pass.set_bind_group(1, &gpu.nothing, &[]);
            e.2.draw(stage, pass, f);
            if let (Stage::Ground { slice: true }, Some(lit)) = (stage, e.2.lit()) {
                drape(pass, lit);
            }
        }
    }

    pub(crate) fn bytes(&self) -> usize {
        self.list.iter().map(|e| e.2.bytes()).sum()
    }
}
