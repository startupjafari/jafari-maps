//! One frame: what moves, what is due, and what the renderer gets.

use super::Engine;
use super::tiles::Slot;
use crate::camera::{View, smoothstep};
use crate::cover::Piece;
use crate::effects::Context;
use crate::labels::{Besides, Scene};
use crate::prepare::LabelSource;
use crate::render::{Frame, Plot, ReliefFrame, Seen};
use crate::style::{self, Row};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

/// Labels are placed again at most this often while the map moves, ms.
const PLACE_EVERY: f64 = 180.0;

/// A map that a pointer moves stands when it has not moved for so long, ms.
const HANDLED: f64 = 90.0;

/// Pictures may take this part of the budget, on top of it.
pub(super) const PICTURE_SHARE: usize = 4;

impl Engine {
    /// Identity of everything that lies on the ground, see
    /// [`ReliefFrame::key`].
    fn flat_key(&self, view: &View, pieces: &[Piece], contours: &[Piece], inks: [f32; 2]) -> u64 {
        let mut h = DefaultHasher::new();
        let c = &view.camera;
        let (v, p) = (&view.viewport, &view.viewport.padding);
        for f in [
            c.center.x, c.center.y, c.zoom, c.bearing, c.pitch, v.width, v.height, v.ratio, p.top,
            p.right, p.bottom, p.left, self.base, view.rise,
        ] {
            f.to_bits().hash(&mut h);
        }
        for p in pieces.iter().chain(contours) {
            (p.place, p.clip.map(f32::to_bits)).hash(&mut h);
        }
        (self.edition, self.look.theme as u8).hash(&mut h);
        self.effects.ground().for_each(|v| v.hash(&mut h));
        inks.map(f32::to_bits).hash(&mut h);
        (contours.len(), self.growth() > 0.0).hash(&mut h);
        h.finish().max(1)
    }

    /// True while the camera moves by itself.
    pub fn moving(&self) -> bool {
        self.gliding() || self.spins()
    }

    /// A motion that comes to an end.
    fn gliding(&self) -> bool {
        self.animation.is_some() || self.voyage.is_some() || self.inertia.is_some() || self.led()
    }

    /// False when the picture on the screen is up to date.
    pub fn needs_frame(&self) -> bool {
        self.changing() || self.ambient()
    }

    /// Something else than the background needs the next frame.
    pub fn changing(&self) -> bool {
        self.dirty || self.fading || self.gliding()
    }

    fn advance(&mut self, now: f64, ms: f64) {
        self.turn(ms);
        if let Some(a) = self.animation {
            self.set(a.at(now));
            self.clear();
            if a.finished(now) {
                self.animation = None;
            }
            self.dirty = true;
        }
        if let Some(v) = self.voyage {
            self.arrive(v.at(now));
            self.clear();
            if v.finished(now) {
                self.voyage = None;
            }
            self.dirty = true;
        }
        if let Some(mut i) = self.inertia {
            if let Some((pan, zoom, bearing)) = i.step(now) {
                if pan != [0.0; 2] {
                    self.leave_guide();
                    self.airless.level = None;
                    self.glide(i.anchor, pan);
                }
                if zoom != 0.0 || bearing != 0.0 {
                    self.adjust(i.anchor, zoom, bearing, 0.0);
                }
                self.inertia = Some(i);
            } else {
                self.inertia = None;
            }
        }
    }

    pub(super) fn growth(&self) -> f64 {
        let c = &self.camera;
        smoothstep(14.2, 15.4, c.zoom) * smoothstep(1.0, 24.0, c.pitch) * f64::from(self.raise)
    }

    pub(super) fn rows(&self) -> Vec<Row> {
        style::rows(&self.look, self.camera.zoom as f32)
    }

    /// Draws one frame. `now` is any monotonic clock in milliseconds.
    pub fn frame(&mut self, now: f64, target: &wgpu::TextureView, size: [u32; 2]) {
        let ms = (now - self.last).clamp(0.0, 100.0) as f32;
        self.last = now;
        self.advance(now, f64::from(ms));
        self.settle_frame();
        let light = self.light();
        self.frame += 1;
        self.dirty = false;

        let goal = f32::from(u8::from(self.buildings_3d));
        let step = if self.reduced_motion { 1.0 } else { ms / 350.0 };
        self.raise += (goal - self.raise).clamp(-step, step);
        let mut rising = self.raise != goal;
        rising |= self.step_relief(step, f64::from(ms));

        let view = self.view();
        self.note_motion(now);
        let contours = self.update_relief(&self.seen_from(&view));
        // The ground may have just appeared.
        let view = self.view();
        self.update_shades(&view);
        self.update_company(&view);
        let around = self.seen_from(&view);
        let (mut want, pieces) = self.pieces(&around);
        let mut casters = self.casters(&view, &want);
        want.extend(&casters);
        casters.retain(|p| self.is_ready(p));
        self.update_wanted(&want);
        for id in (pieces.iter().map(|p| p.place.id)).chain(casters.iter().map(|p| p.id)) {
            if let Some(Slot::Ready(t)) = self.tiles.get_mut(&id) {
                t.used = self.frame;
            }
        }
        self.evict();
        self.paint(&pieces);
        let shown_pictures =
            self.pictures
                .update(&around, light, self.frame, self.budget / PICTURE_SHARE);
        let caps = self.tend_other_frame(&view);

        let turning = self.overlays.animate(&view, ms, self.reduced_motion);
        let moved = self.placed_view != Some(self.camera);
        // Names cost a part of a frame: under a pointer not more often than in a flight.
        let moving = self.moving() || now - self.handled < HANDLED;
        let waiting = (self.place_again || moved) && now - self.placed_at < PLACE_EVERY && moving;
        let placing = (self.place_again || moved)
            && now - self.placed_at >= if moving { PLACE_EVERY } else { 60.0 };
        let marks = if placing {
            self.overlays.covered(&view)
        } else {
            Vec::new()
        };
        let scene = Scene {
            view: &view,
            look: &self.look,
            language: self.language,
            marks: &marks,
        };
        if placing {
            let sources: Vec<(Piece, &[Arc<LabelSource>])> = pieces
                .iter()
                .map(|p| (p, &self.tiles))
                .chain(contours.iter().map(|p| (p, &self.contours)))
                .filter_map(|(p, from)| match from.get(&p.place.id) {
                    Some(Slot::Ready(t)) => Some((*p, &t.labels[..])),
                    _ => None,
                })
                .collect();
            let turn = self.planet.as_ref().zip(caps.as_ref());
            let turn = turn.map(|(p, c)| p.caps_turn(c));
            let besides = Besides {
                named: self.overlays.named(&view),
                far: (self.planet.as_ref().zip(caps.as_ref()).zip(turn.as_ref()))
                    .and_then(|((p, c), turn)| p.far_names(c, turn)),
            };
            self.labels.place_with(&scene, &sources, besides);
            self.placed_at = now;
            self.placed_view = Some(self.camera);
            self.place_again = false;
        }
        let fading = self.labels.fade(ms, self.reduced_motion);
        let ambient = if self.background_runs() { ms } else { 0.0 };
        let context = Context {
            view: &view,
            look: &self.look,
            sun: light,
            growth: self.growth() as f32,
            profile: self.profile,
            reduced_motion: self.reduced_motion,
            ambient,
        };
        let (busy, endless) = self.effects.step(&context, ms);
        self.ambient = endless;
        self.ambient_ms += f64::from(ambient);
        // Another frame is due while labels fade or wait for placement.
        let behind = fading || waiting || self.place_again || self.placed_view != Some(self.camera);
        // While the globe turns names come and go all the time.
        self.fading = busy || turning || rising || (behind && !self.spins());

        let still = !self.moving() && !moved;
        let mut quads = self.labels.emit(&scene, still);
        for attempt in 0..2 {
            if attempt > 0 {
                quads = self.labels.emit(&scene, still);
            }
            self.marks.clear();
            self.overlays
                .points(&view, &mut self.labels, &mut self.marks);
            // Sprites found before a restart are stale: lay out again.
            if !std::mem::take(&mut self.labels.atlas.restarted) {
                break;
            }
        }
        if let Some(left) = self.names_left() {
            let m = &mut self.marks;
            let signs = [&mut m.points, &mut m.signs, &mut m.groups];
            let names = [&mut quads.plates, &mut quads.halos, &mut quads.glyphs];
            for q in signs.into_iter().chain(names).flatten() {
                for c in [&mut q.color, &mut q.edge] {
                    c[3] = (f64::from(c[3]) * left) as u8;
                }
            }
        }
        self.renderer.update_atlas(&mut self.labels.atlas);

        if let Some(b) = self.overlays.rebuild(&view, self.built.as_ref()) {
            self.renderer.update_overlay(&b);
            self.built = Some(b);
            self.edition += 1;
        }

        let rows = self.rows();
        let growth = self.growth() as f32;
        let shade = self.shade_strength(&view);
        let slopes = self.slope_strength();
        let exaggeration = self.exaggeration();
        let shown = self.relief_shown();
        let key = self.flat_key(&view, &pieces, &contours, [shade, slopes]);
        let relief = self
            .terrain
            .as_ref()
            .filter(|_| shown)
            .map(|store| ReliefFrame {
                plots: store
                    .places(&around, view.ground().is_some())
                    .into_iter()
                    .map(|p| store.plot(p))
                    .collect(),
                contours: contours
                    .iter()
                    .filter_map(|p| match self.contours.get(&p.place.id) {
                        Some(Slot::Ready(t)) => Some((*p, &t.gpu)),
                        _ => None,
                    })
                    .collect(),
                floors: pieces.iter().map(|p| store.plot(p.place)).collect(),
                shade,
                slopes,
                exaggeration,
                key,
            });
        let tiles = &self.tiles;
        let drawn: Vec<_> = pieces
            .iter()
            .filter_map(|p| match tiles.get(&p.place.id) {
                Some(Slot::Ready(t)) => Some((*p, &t.gpu)),
                _ => None,
            })
            .collect();
        let relief_lines = relief.as_ref().map_or(&[][..], |r| &r.contours[..]);
        let seen = Seen::new(&around, &rows, growth, &drawn, relief_lines);
        let lamp = self.sunlit_body();
        let mut frame = Frame {
            caps: false,
            other: None,
            relief,
            view: &view,
            look: &self.look,
            rows: &rows,
            seen,
            pieces: drawn,
            casters: casters
                .iter()
                .filter_map(|p| {
                    let Some(Slot::Ready(t)) = tiles.get(&p.id) else {
                        return None;
                    };
                    let flat = Plot {
                        place: *p,
                        tile: None,
                        window: [0.0; 3],
                    };
                    let store = self.terrain.as_ref().filter(|_| shown);
                    let plot = store.map(|s| s.plot(*p));
                    // On the raised surface it would stand at a wrong height.
                    let lost =
                        view.ground().is_some() && plot.as_ref().is_none_or(|p| p.tile.is_none());
                    (!lost).then(|| (plot.unwrap_or(flat), &t.gpu))
                })
                .collect(),
            growth,
            overlay: self.built.as_ref().filter(|b| !b.steps.is_empty()),
            quads: &quads,
            sheets: self.pictures.sheets(&shown_pictures),
            compare: self.compare,
            marks: &self.marks,
            sun: light,
            moving: self.airless.moving,
            sunlight: lamp.map(|l| self.airless.sunlight(l, self.terrain.as_ref(), &view)),
            time: self.ambient_ms / 1000.0,
            profile: self.profile,
        };
        frame.other = caps
            .as_ref()
            .zip(self.planet.as_ref())
            .and_then(|(c, p)| Some(Box::new(p.draw_caps(c, &frame)?)));
        self.renderer.draw(&frame, &mut self.effects, target, size);
        self.dirty |= self.renderer.behind();
        // The first time that the whole map is there and stands.
        if !self.warm && self.relief.surface && self.terrain.is_some() && self.idle() {
            self.warm = true;
            self.renderer.warm_raised(&mut self.effects);
        }
    }

    /// True when everything the view needs is loaded and drawn. Motion of the
    /// background does not matter.
    pub fn idle(&self) -> bool {
        !self.changing() && self.complete()
    }

    /// Everything the view of the last frame needs is there, whether the
    /// camera moves or not.
    pub fn complete(&self) -> bool {
        self.wanted.is_empty()
            && self.terrain_wanted.is_empty()
            && self.contours_wanted.is_empty()
            && self.pictures.complete()
            && self.caps_complete()
    }
}
