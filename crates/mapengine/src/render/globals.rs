//! Uniforms: what every shader knows, and what differs between draws.

use super::raised::SLICES;
use super::{Frame, Plot, Renderer};
use crate::cover::{Placement, axis_part, local_rect};
use crate::style::{self, SCENE, Surface, Theme, rgb};
use crate::sun::TWILIGHT;
use bytemuck::{Pod, Zeroable};
use geocore::Class;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct Globals {
    pub(super) matrix: [[f32; 4]; 4],
    pub(super) eye: [f32; 4],
    pub(super) globe: [f32; 4],
    pub(super) misc: [f32; 4],
    pub(super) screen: [f32; 4],
    pub(super) angles: [f32; 4],
    pub(super) land: [f32; 4],
    pub(super) sky: [f32; 4],
    pub(super) space: [f32; 4],
    pub(super) glow: [f32; 4],
    pub(super) graticule: [f32; 4],
    pub(super) wall: [f32; 4],
    pub(super) more: [f32; 4],
    pub(super) cap: [f32; 4],
    pub(super) relief: [f32; 4],
    pub(super) light: [f32; 4],
    pub(super) shade: [f32; 4],
    pub(super) gleam: [f32; 4],
    pub(super) flat_map: [f32; 4],
    pub(super) slices: [[f32; 4]; SLICES],
    pub(super) splits: [f32; 4],
    pub(super) sun: [f32; 4],
    pub(super) sun_globe: [f32; 4],
    pub(super) time: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct DrawData {
    pub(super) offset: [f32; 2],
    pub(super) scale: f32,
    /// Of a picture.
    pub(super) opacity: f32,
    pub(super) clip: [f32; 4],
    pub(super) relief: [f32; 4],
    pub(super) bounds: [f32; 4],
    pub(super) poles: [[f32; 4]; 2],
}

/// No picture has it.
const NO_POLES: [[f32; 4]; 2] = [[-1.0; 4]; 2];

fn c4(hex: u32, a: f32) -> [f32; 4] {
    let [r, g, b] = rgb(hex);
    [r, g, b, a]
}

impl Renderer {
    /// `direct`: strength of the sunlight that throws shadows.
    pub(super) fn globals(&self, f: &Frame, direct: f32) -> Globals {
        let v = f.view;
        let look = f.look;
        let t = look.theme as usize;
        let e = v.eye();
        let (sp, cp) = v.camera.pitch.to_radians().sin_cos();
        let (sb, cb) = v.camera.bearing.to_radians().sin_cos();
        let q = |a: [f64; 4]| a.map(|x| x as f32);
        let r = f.relief.as_ref();
        // From the upper left of the screen: lit from below, relief looks
        // turned inside out.
        let (up, side) = (0.62, -0.5);
        let exact = v.exact();
        // Colours of an application are for the Earth.
        let land = if exact {
            c4(SCENE.dust[t], 1.0)
        } else {
            look.scene(Surface::Land, SCENE.land)
        };
        let light = [cb * side + sb * up, sb * side - cb * up, 0.95];
        let long = light.iter().map(|v| v * v).sum::<f64>().sqrt();
        Globals {
            relief: q([
                v.ground().map_or(0.0, |g| g.base),
                v.rise,
                r.map_or(1.0, |r| f64::from(r.exaggeration)),
                r.map_or(0.0, |r| f64::from(r.shade)),
            ]),
            light: q([
                light[0] / long,
                light[1] / long,
                light[2] / long,
                r.map_or(0.0, |r| f64::from(r.slopes)),
            ]),
            shade: c4(
                if exact { SCENE.dust_shade } else { SCENE.shade }[t],
                SCENE.shade_alpha[t],
            ),
            gleam: c4(
                if exact { SCENE.dust_gleam } else { SCENE.gleam }[t],
                SCENE.gleam_alpha[t],
            ),
            flat_map: [0.0; 4],
            slices: [[0.0; 4]; SLICES],
            splits: [0.0; 4],
            sun: q(f.sun.map_or([0.0, 0.0, 1.0, 1.0], |s| {
                let at = v.camera.center;
                let [x, y, z] = s.local(at);
                [x, y, z, s.daylight(at)]
            })),
            sun_globe: q(f.sun.map_or([0.0; 4], |s| {
                let [x, y, z] = s.globe();
                [x, y, z, TWILIGHT]
            })),
            time: q([f.time, f64::from(f.profile as u8), f64::from(direct), 0.0]),
            matrix: v.matrix(),
            eye: q([e[0], e[1], e[2], v.distance]),
            globe: q([v.globe, v.radius, v.world_size, v.camera.center.y]),
            misc: q([v.sin_lat, v.cos_lat, v.viewport.ratio, f64::from(f.growth)]),
            screen: q([
                v.viewport.width,
                v.viewport.height,
                v.origin[0],
                v.origin[1],
            ]),
            angles: q([sp, cp, sb, cb]),
            land,
            // Without air the sky is black at any time.
            sky: if exact {
                c4(0, 1.0)
            } else {
                look.scene(Surface::Sky, SCENE.sky)
            },
            space: if exact {
                c4(0, 1.0)
            } else {
                look.scene(Surface::Space, SCENE.space)
            },
            glow: c4(
                SCENE.glow[t],
                if look.theme == Theme::Dark { 1.0 } else { 0.7 },
            ),
            graticule: c4(SCENE.graticule[t], 1.0),
            wall: look.scene(Surface::BuildingWall, SCENE.building_wall),
            more: q([
                1.0 / v.meters_per_pixel(),
                (v.camera.center.x - 0.5) * std::f64::consts::TAU,
                if look.theme == Theme::Dark { 1.0 } else { 0.15 },
                match (v.exact(), f.caps) {
                    (false, _) => 0.0,
                    (true, false) => 1.0,
                    (true, true) => 2.0,
                },
            ]),
            cap: {
                let sea =
                    style::row_of(Class::OCEAN).map_or([0.0; 4], |i| f.rows[usize::from(i)].ink);
                [0, 1, 2, 3].map(|i| land[i] + (sea[i] - land[i]) * sea[3])
            },
        }
    }

    /// Uniforms of all pieces: map tiles, the overlay, contours, terrain.
    pub(super) fn slots(f: &Frame) -> Vec<DrawData> {
        // Vertical drop of skirts: more than any step between two tiles.
        let taller = f.view.ground().map_or(1.0, |g| g.lift.max(1.0));
        let drop = |side: f64| (side * 0.08 * taller + 150.0 * f.view.rise) as f32;
        let window = |plot: Option<&Plot>, side: f64| match plot {
            Some(p) if p.tile.is_some() => [p.window[0], p.window[1], p.window[2], drop(side)],
            _ => [0.0, 0.0, 0.0, -drop(side)],
        };
        let data = |place: Placement, clip: [f32; 4], plot: Option<&Plot>| {
            let (o, side) = local_rect(f.view, place);
            DrawData {
                offset: o.map(|v| v as f32),
                scale: (side / 4096.0) as f32,
                opacity: 1.0,
                clip,
                relief: window(plot, side),
                bounds: [0.0; 4],
                poles: NO_POLES,
            }
        };
        let relief = f.relief.as_ref();
        let mut slots: Vec<DrawData> = f
            .pieces
            .iter()
            .enumerate()
            .map(|(i, (p, _))| data(p.place, p.clip, relief.and_then(|r| r.floors.get(i))))
            .collect();
        slots.push(f.overlay.map_or(DrawData::zeroed(), |b| DrawData {
            offset: f.view.local(b.anchor).map(|v| v as f32),
            scale: (f.view.tile_zoom - b.zoom).exp2() as f32,
            opacity: 1.0,
            clip: [f32::MIN, f32::MIN, f32::MAX, f32::MAX],
            relief: [0.0; 4],
            bounds: [0.0; 4],
            poles: NO_POLES,
        }));
        if let Some(r) = relief {
            slots.extend(r.contours.iter().map(|(p, _)| data(p.place, p.clip, None)));
            let whole = |p: &Plot| match f.caps {
                true => axis_part(p.place.id),
                false => [0.0, 0.0, 4096.0, 4096.0],
            };
            let first = slots.len();
            slots.extend(r.plots.iter().map(|p| data(p.place, whole(p), Some(p))));
            if f.raised() && f.view.exact() {
                let coarser = super::draped::coarser(&r.plots);
                for (s, c) in slots[first..].iter_mut().zip(coarser) {
                    s.bounds = c;
                }
            }
        }
        slots.extend(f.sheets.iter().map(|s| {
            let [x, y, share] = s.window;
            DrawData {
                opacity: s.opacity,
                relief: [x, y, share, 1.0 / s.edge],
                clip: match f.caps {
                    true => {
                        let (a, b) = (s.clip, axis_part(s.place.id));
                        [
                            a[0].max(b[0]),
                            a[1].max(b[1]),
                            a[2].min(b[2]),
                            a[3].min(b[3]),
                        ]
                    }
                    false => s.clip,
                },
                bounds: s.bounds,
                poles: s.poles.unwrap_or(NO_POLES),
                ..data(s.place, s.clip, None)
            }
        }));
        slots.extend(
            f.casters
                .iter()
                .map(|(p, _)| data(p.place, [0.0; 4], Some(p))),
        );
        slots
    }
}
