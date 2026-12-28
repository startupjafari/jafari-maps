mod body_light;
mod company;
mod flyers;
mod planet;
mod scene;
mod shadow;
mod sky;
mod thematic;

use super::error;
use geocore::schema::CLASSES;
use geocore::{Class, FeatureId, Frame, SourceKind, TileId};
use mapengine::camera::{Padding, Place, Projection, Viewport, World};
use mapengine::cluster::Clustering;
use mapengine::cover::Coverage;
use mapengine::engine::Engine;
use mapengine::icons::Icon;
use mapengine::labels::Language;
use mapengine::overlay::{Overlay, OverlayKind, Styles};
use mapengine::picture::{Picture, Side};
use mapengine::prepare::Prepared;
use mapengine::relief::Relief;
use mapengine::render::Renderer;
use mapengine::rings::Rings;
use mapengine::style::{Group, Palette, Part, Theme};
use mapengine::terrain::Terrain;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;
use wgpu::{CurrentSurfaceTexture, SurfaceConfiguration};

thread_local! {
    // A device-lost callback must be `Send` and a JS function is not, so the
    // callback carries a number and the functions stay here.
    static LOST: RefCell<HashMap<u32, js_sys::Function>> = RefCell::default();
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console, js_name = error)]
    fn log(text: &str);
}

#[wasm_bindgen(start)]
fn start() {
    // Without this a panic is only "unreachable executed".
    std::panic::set_hook(Box::new(|info| log(&info.to_string())));
}

#[wasm_bindgen]
pub struct Map {
    engine: Engine,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: SurfaceConfiguration,
    max_side: u32,
    id: u32,
    /// Frames the GPU has not finished yet.
    pending: Arc<AtomicU32>,
    /// When the last frame was drawn, ms.
    drawn: f64,
}

/// Browsers let a page submit frames faster than a slow GPU draws them. The
/// queue then grows without limit and the whole tab stands still.
const MAX_PENDING: u32 = 2;
/// Draws anyway after this time, ms: a lost signal must not stop the map.
const PATIENCE: f64 = 3000.0;

/// Kinds of tiles are told apart by multiples of this in their zoom.
const KIND: u32 = 32;
/// Above the kind stands the frame of another body: 1 north, 2 south.
const FRAME: u32 = 4 * KIND;

fn tile(z: u32, x: u32, y: u32) -> Option<(Frame, u32, TileId)> {
    let frame = *Frame::ALL.get((z / FRAME) as usize)?;
    let id = TileId::new((z % KIND) as u8, x, y)?;
    Some((frame, z % FRAME / KIND, id))
}

fn id_text(id: FeatureId) -> String {
    let kind = match id.kind() {
        SourceKind::Node => 'n',
        SourceKind::Way => 'w',
        SourceKind::Relation => 'r',
        SourceKind::Other => 'o',
    };
    format!("{kind}{}", id.source_id())
}

fn id_of(text: &str) -> Option<FeatureId> {
    let mut rest = text.chars();
    let kind = match rest.next()? {
        'n' => SourceKind::Node,
        'w' => SourceKind::Way,
        'r' => SourceKind::Relation,
        'o' => SourceKind::Other,
        _ => return None,
    };
    let n: u64 = rest.as_str().parse().ok()?;
    (n <= u64::MAX >> 2).then(|| FeatureId::new(kind, n))
}

#[wasm_bindgen]
impl Map {
    #[expect(clippy::too_many_arguments)]
    /// `bbox` is west, south, east, north. Fails when the browser cannot give
    /// a device of the kind this file was built for. `lost` is called once,
    /// with a message, if the device goes away later. `samples` is 1 or 4.
    pub async fn create(
        canvas: HtmlCanvasElement,
        width: f64,
        height: f64,
        ratio: f64,
        bbox: Vec<f64>,
        min_zoom: u8,
        max_zoom: u8,
        lost: js_sys::Function,
        samples: u32,
    ) -> Result<Map, JsError> {
        let backends = if cfg!(feature = "webgpu") {
            wgpu::Backends::BROWSER_WEBGPU
        } else {
            wgpu::Backends::GL
        };
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let surface = instance
            .create_surface(wgpu::SurfaceTarget::Canvas(canvas))
            .map_err(error)?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .map_err(error)?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                required_limits: Renderer::limits(&adapter),
                ..Default::default()
            })
            .await
            .map_err(error)?;
        let id = LOST.with_borrow_mut(|all| {
            let id = all.keys().max().map_or(0, |n| n + 1);
            all.insert(id, lost);
            id
        });
        device.set_device_lost_callback(move |_, message| {
            if let Some(f) = LOST.with_borrow_mut(|all| all.remove(&id)) {
                let _ = f.call1(&JsValue::NULL, &message.into());
            }
        });
        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.has_srgb_suffix() && f.components() == 4)
            .ok_or_else(|| error("no usable canvas format"))?;
        let mut config = surface
            .get_default_config(&adapter, 1, 1)
            .ok_or_else(|| error("the canvas is not supported"))?;
        config.format = format;
        config.view_formats.clear();
        config.present_mode = wgpu::PresentMode::Fifo;
        let [w, s, e, n] = bbox[..] else {
            return Err(error("bbox needs four numbers"));
        };
        let data = Coverage {
            min: World::from_lnglat(w, n),
            max: World::from_lnglat(e, s),
            min_zoom: min_zoom.min(max_zoom),
            max_zoom: max_zoom.min(geocore::mercator::MAX_ZOOM),
        };
        let viewport = Viewport {
            width: 1.0,
            height: 1.0,
            ratio: 1.0,
            padding: Padding::default(),
        };
        let renderer = {
            let samples = if samples > 1 { 4 } else { 1 };
            Renderer::new(device.clone(), queue.clone(), format, samples)
        };
        let mut map = Self {
            engine: Engine::new(renderer, viewport, data),
            surface,
            max_side: device.limits().max_texture_dimension_2d,
            device,
            queue,
            config,
            id,
            pending: Arc::default(),
            drawn: f64::NEG_INFINITY,
        };
        map.resize(width, height, ratio);
        Ok(map)
    }

    pub fn resize(&mut self, width: f64, height: f64, ratio: f64) {
        let side = |v: f64| ((v * ratio).round() as u32).clamp(1, self.max_side);
        (self.config.width, self.config.height) = (side(width), side(height));
        self.surface.configure(&self.device, &self.config);
        // The canvas is blank now: its next frame must not wait for old ones.
        self.pending = Arc::default();
        self.engine.resize(width, height, ratio);
    }

    pub fn needs_frame(&self) -> bool {
        self.engine.needs_frame()
    }

    /// Draws one frame; false when the canvas could not be drawn to or the
    /// GPU is still busy with earlier frames: try again at the next one.
    pub fn frame(&mut self, now: f64) -> bool {
        // WebGL learns only here what is finished; WebGPU needs no asking.
        let _ = self.device.poll(wgpu::PollType::Poll);
        if self.pending.load(Ordering::Relaxed) >= MAX_PENDING && now - self.drawn < PATIENCE {
            return false;
        }
        let texture = match self.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(t) | CurrentSurfaceTexture::Suboptimal(t) => t,
            CurrentSurfaceTexture::Outdated | CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.device, &self.config);
                return false;
            }
            _ => return false,
        };
        let view = texture.texture.create_view(&Default::default());
        self.engine.set_flyers_clock(flyers::now());
        self.engine
            .frame(now, &view, [self.config.width, self.config.height]);
        self.queue.present(texture);
        self.drawn = now;
        self.pending.fetch_add(1, Ordering::Relaxed);
        let pending = self.pending.clone();
        self.queue.on_submitted_work_done(move || {
            pending.fetch_sub(1, Ordering::Relaxed);
        });
        true
    }

    pub fn moving(&self) -> bool {
        self.engine.moving()
    }

    pub fn idle(&self) -> bool {
        self.engine.idle()
    }

    /// Everything the view needs is loaded, whether something moves or not.
    pub fn complete(&self) -> bool {
        self.engine.complete()
    }

    // ------------------------------------------------------------ camera --

    /// lng, lat, zoom, bearing, pitch.
    pub fn camera(&self) -> Vec<f64> {
        numbers(self.engine.place())
    }

    /// The camera at the end of a running animation.
    pub fn target(&self) -> Vec<f64> {
        numbers(self.engine.target_place())
    }

    pub fn jump(&mut self, lng: f64, lat: f64, zoom: f64, bearing: f64, pitch: f64) {
        self.engine.jump_to(place(lng, lat, zoom, bearing, pitch));
    }

    #[expect(clippy::too_many_arguments)]
    pub fn ease(
        &mut self,
        lng: f64,
        lat: f64,
        zoom: f64,
        bearing: f64,
        pitch: f64,
        now: f64,
        ms: f64,
    ) {
        self.engine
            .ease_to(place(lng, lat, zoom, bearing, pitch), now, ms);
    }

    pub fn fly(&mut self, lng: f64, lat: f64, zoom: f64, bearing: f64, pitch: f64, now: f64) {
        self.engine
            .fly_to(place(lng, lat, zoom, bearing, pitch), now);
    }

    pub fn stop(&mut self) {
        self.engine.stop();
    }

    pub fn drag(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        self.engine.drag([x0, y0], [x1, y1]);
    }

    /// Moves the map by CSS pixels from where it is going, for example by a key.
    pub fn pan(&mut self, x: f64, y: f64, now: f64, ms: f64) {
        self.engine.pan([x, y], now, ms);
    }

    /// Adds to zoom, bearing and pitch around a screen point.
    pub fn adjust(&mut self, x: f64, y: f64, zoom: f64, bearing: f64, pitch: f64) {
        self.engine.adjust([x, y], zoom, bearing, pitch);
    }

    #[expect(clippy::too_many_arguments)]
    pub fn fling(&mut self, vx: f64, vy: f64, zoom: f64, bearing: f64, x: f64, y: f64, now: f64) {
        self.engine.fling([vx, vy], zoom, bearing, [x, y], now);
    }

    /// Camera that shows west, south, east, north.
    #[expect(clippy::too_many_arguments)]
    pub fn fit(
        &self,
        w: f64,
        s: f64,
        e: f64,
        n: f64,
        top: f64,
        right: f64,
        bottom: f64,
        left: f64,
        max_zoom: f64,
    ) -> Vec<f64> {
        let extra = Padding {
            top,
            right,
            bottom,
            left,
        };
        let to = self.engine.fit_box([w, s, e, n], extra, max_zoom);
        numbers(self.engine.place_of(to))
    }

    pub fn set_padding(&mut self, top: f64, right: f64, bottom: f64, left: f64) {
        self.engine.set_padding(Padding {
            top,
            right,
            bottom,
            left,
        });
    }

    /// Screen position; far outside the screen for places out of sight.
    pub fn project(&self, lng: f64, lat: f64) -> Vec<f64> {
        self.engine
            .view()
            .project_any(self.engine.at_most(lng, lat))
            .to_vec()
    }

    pub fn unproject(&self, x: f64, y: f64) -> Vec<f64> {
        let (lng, lat) = self.engine.lnglat(self.engine.world_at([x, y]));
        vec![(lng + 180.0).rem_euclid(360.0) - 180.0, lat]
    }

    // ------------------------------------------------------------- tiles --

    /// z, x, y of the tiles to load, the most important first. The zoom also
    /// tells the kind of the tile: plus 32 terrain, plus 64 contour lines. The
    /// coarse tiles that no view needs yet come last, but the one of the whole
    /// world first of all. Plus 128 north, plus 256 south: tiles of the polar
    /// frames of another body.
    pub fn wanted(&mut self) -> Vec<u32> {
        self.in_frames(wanted_here)
    }

    pub fn tile_ready(
        &mut self,
        z: u32,
        x: u32,
        y: u32,
        prepared: &[u8],
        blob: Vec<u8>,
    ) -> Result<(), JsError> {
        let (frame, kind, id) = tile(z, x, y).ok_or_else(|| error("no such tile"))?;
        if kind == 1 {
            let t = Terrain::from_bytes(prepared).map_err(error)?;
            self.engine.within(frame, |e| e.terrain_ready(id, Some(t)));
            return Ok(());
        }
        let p = Prepared::from_bytes(prepared).map_err(error)?;
        self.engine.within(frame, |e| match kind {
            0 => e.tile_ready(id, p, blob),
            _ => e.contours_ready(id, Some(p)),
        });
        Ok(())
    }

    pub fn tile_empty(&mut self, z: u32, x: u32, y: u32) {
        let Some((frame, kind, id)) = tile(z, x, y) else {
            return;
        };
        self.engine.within(frame, |e| match kind {
            0 => e.tile_empty(id),
            1 => e.terrain_ready(id, None),
            _ => e.contours_ready(id, None),
        });
    }

    pub fn tile_broken(&mut self, z: u32, x: u32, y: u32) {
        match tile(z, x, y) {
            Some((frame, 0, id)) => {
                self.engine.within(frame, |e| e.tile_broken(id));
            }
            _ => self.tile_empty(z, x, y),
        }
    }

    /// The dataset has heights inside west, south, east, north.
    pub fn set_terrain(&mut self, bbox: &[f64], max_zoom: u8) -> Result<(), JsError> {
        let &[w, s, e, n] = bbox else {
            return Err(error("bbox needs four numbers"));
        };
        self.engine
            .set_terrain(World::from_lnglat(w, n), World::from_lnglat(e, s), max_zoom);
        Ok(())
    }

    pub fn set_relief(&mut self, shading: bool, contours: bool, surface: bool) {
        self.engine.set_relief(Relief {
            shading,
            contours,
            surface,
        });
    }

    /// Metres above the sea; NaN when no loaded tile knows.
    pub fn elevation(&self, lng: f64, lat: f64) -> f64 {
        self.engine.elevation_at(lng, lat).unwrap_or(f64::NAN)
    }

    pub fn set_budget(&mut self, bytes: f64) {
        self.engine.budget = bytes as usize;
    }

    // -------------------------------------------------------- appearance --

    pub fn set_theme(&mut self, light: bool) {
        self.engine
            .set_theme(if light { Theme::Light } else { Theme::Dark });
    }

    pub fn set_language(&mut self, l: &str) {
        self.engine.set_language(match l {
            "kk" => Language::Kk,
            "en" => Language::En,
            _ => Language::Ru,
        });
    }

    pub fn set_visible(&mut self, group: &str, on: bool) -> Result<(), JsError> {
        self.engine.set_visible(named(group)?, on);
        Ok(())
    }

    pub fn set_opacity(&mut self, group: &str, opacity: f32) -> Result<(), JsError> {
        self.engine.set_opacity(named(group)?, opacity);
        Ok(())
    }

    /// Classes by their names; the map stays as it is when one is unknown.
    pub fn set_class_opacity(&mut self, names: Vec<String>, opacity: f32) -> Result<(), JsError> {
        let classes: Option<Vec<Class>> = names.iter().map(|n| Class::by_name(n)).collect();
        for c in classes.ok_or_else(|| error("unknown class"))? {
            self.engine.set_class_opacity(c, opacity);
        }
        Ok(())
    }

    /// Replaces all colours of one theme. `parts`: 0 colour, 1 outline,
    /// 2 label. The map stays as it is when a name is unknown.
    pub fn set_palette(
        &mut self,
        light: bool,
        names: Vec<String>,
        parts: &[u8],
        colors: &[u32],
    ) -> Result<(), JsError> {
        let mut p = Palette::default();
        for ((name, part), rgb) in names.iter().zip(parts).zip(colors) {
            let part = [Part::Color, Part::Outline, Part::Label]
                .get(usize::from(*part))
                .ok_or_else(|| error("unknown part"))?;
            if !p.set(name, *part, *rgb) {
                return Err(error(format!("nothing to colour: {name}")));
            }
        }
        let theme = if light { Theme::Light } else { Theme::Dark };
        self.engine.set_palette(theme, p);
        Ok(())
    }

    pub fn set_buildings_3d(&mut self, on: bool) {
        self.engine.set_buildings_3d(on);
    }

    pub fn set_disputed_dashed(&mut self, on: bool) {
        self.engine.set_disputed_dashed(on);
    }

    pub fn set_globe(&mut self, on: bool) {
        self.engine.set_projection(if on {
            Projection::Globe
        } else {
            Projection::Mercator
        });
    }

    pub fn set_reduced_motion(&mut self, on: bool) {
        self.engine.set_reduced_motion(on);
    }

    /// `kind`: 0 line, 1 fill, 2 points. `coords` is lng, lat, …; `parts` the
    /// number of positions in every part; `polygons` the rings per polygon.
    #[expect(clippy::too_many_arguments)]
    pub fn set_overlay(
        &mut self,
        id: &str,
        kind: u8,
        coords: &[f64],
        parts: &[u32],
        polygons: &[u32],
        color: &[f32],
        width: f32,
        outline_color: &[f32],
        outline: f32,
        order: i32,
    ) -> Result<(), JsError> {
        let rgba =
            |c: &[f32]| <[f32; 4]>::try_from(c).map_err(|_| error("a colour needs four numbers"));
        let mut rest = coords;
        let mut list = Vec::with_capacity(parts.len());
        for n in parts {
            let n = *n as usize * 2;
            if n > rest.len() {
                return Err(error("not enough coordinates"));
            }
            let (head, tail) = rest.split_at(n);
            rest = tail;
            if head.iter().any(|v| !v.is_finite()) {
                return Err(error("a coordinate is not a number"));
            }
            let places = head.as_chunks::<2>().0.iter();
            list.push(if kind > 1 {
                places.map(|c| self.engine.at(c[0], c[1])).collect()
            } else {
                self.engine.path(places.map(|c| (c[0], c[1])))
            });
        }
        let overlay = Overlay {
            kind: match kind {
                0 => OverlayKind::Line,
                1 => OverlayKind::Fill,
                _ => OverlayKind::Points,
            },
            parts: list,
            polygons: polygons.iter().map(|n| *n as usize).collect(),
            color: rgba(color)?,
            width: width.clamp(0.0, 512.0),
            outline_color: rgba(outline_color)?,
            outline: outline.clamp(0.0, 256.0),
            order,
        };
        self.engine.set_overlay(id, Some(overlay));
        Ok(())
    }

    /// Looks of single points, lines or polygons of an overlay already set.
    /// `colors` is RGBA; `icons` counts from 1 in `names`, 0 is no icon.
    #[expect(clippy::too_many_arguments)]
    pub fn style_overlay(
        &mut self,
        id: &str,
        counts: Vec<u32>,
        colors: &[u8],
        widths: Vec<f32>,
        icons: &[u8],
        names: Vec<String>,
        ink: &[f32],
        inks: &[u8],
    ) -> Result<(), JsError> {
        let ink = ink
            .try_into()
            .map_err(|_| error("a colour needs four numbers"))?;
        let signs: Vec<Option<Icon>> = names.iter().map(|n| Icon::named(n)).collect();
        let sign = |i: &u8| *signs.get(usize::from(*i).checked_sub(1)?)?;
        let paint = |c: &[u8]| -> Vec<[f32; 4]> {
            let c = c.as_chunks::<4>().0.iter();
            c.map(|c| c.map(|v| f32::from(v) / 255.0)).collect()
        };
        let styles = Styles {
            counts,
            colors: paint(colors),
            widths: widths.iter().map(|w| w.clamp(0.0, 512.0)).collect(),
            icons: icons.iter().map(sign).collect(),
            ink,
            inks: paint(inks),
        };
        self.engine.style_overlay(id, styles);
        Ok(())
    }

    // ---------------------------------------------------------- pictures --

    /// `bbox` is west, south, east, north. `night`: lights where the Sun is
    /// down. `poles`: red, green, blue
    /// and opacity of the north and the south one, or nothing. `side` of the divider: 1 left, 2 right, else both. `detail`: west,
    /// south, east, north and the last zoom of a part with deeper tiles, or
    /// nothing. `fade`: the zooms where it is not there and where it is whole,
    /// or nothing. `fresh`: other contents than before.
    #[expect(clippy::too_many_arguments)]
    pub fn set_picture(
        &mut self,
        id: &str,
        bbox: &[f64],
        min_zoom: u8,
        max_zoom: u8,
        opacity: f32,
        order: i32,
        night: bool,
        poles: &[f32],
        side: u8,
        detail: &[f64],
        fade: &[f64],
        fresh: bool,
    ) -> Result<(), JsError> {
        let &[w, s, e, n] = bbox else {
            return Err(error("bbox needs four numbers"));
        };
        let part = |[w, s, e, n]: [f64; 4], min: u8, max: u8| Coverage {
            min: World::from_lnglat(w, n),
            max: World::from_lnglat(e, s),
            min_zoom: min.min(max),
            max_zoom: max.min(geocore::mercator::MAX_ZOOM),
        };
        let p = Picture {
            data: part([w, s, e, n], min_zoom, max_zoom),
            detail: match *detail {
                [w, s, e, n, last] => Some(part([w, s, e, n], min_zoom, last as u8)),
                _ => None,
            },
            opacity,
            fade: match *fade {
                [none, all] => Some([none, all]),
                _ => None,
            },
            order,
            night,
            poles: match *poles {
                [r, g, b, a, r2, g2, b2, a2] => Some(
                    [[r, g, b, a], [r2, g2, b2, a2]].map(|[r, g, b, a]| [r * a, g * a, b * a, a]),
                ),
                _ => None,
            },
            side: match side {
                1 => Side::Left,
                2 => Side::Right,
                _ => Side::Both,
            },
        };
        self.engine.set_picture(id, Some(p), fresh);
        Ok(())
    }

    pub fn remove_picture(&mut self, id: &str) {
        self.engine.set_planet_layer(id, None, false);
    }

    pub fn expire_picture(&mut self, id: &str) {
        for f in self.engine.frames().collect::<Vec<_>>() {
            self.engine.within(f, |e| e.expire_picture(id));
        }
    }

    /// z, x, y of the tiles to load, the most important first; see
    /// [`Map::wanted`] for those that no view needs yet.
    pub fn picture_wanted(&mut self, id: &str) -> Vec<u32> {
        self.in_frames(|e| {
            let (first, last): (Vec<&TileId>, Vec<&TileId>) =
                (e.picture_ahead(id).iter()).partition(|t| t.z == 0);
            let seen = e.picture_wanted(id).iter();
            let list = first.into_iter().chain(seen).chain(last);
            list.flat_map(|t| [u32::from(t.z), t.x, t.y]).collect()
        })
    }

    /// `rgba` is a square, straight alpha; empty: nothing here.
    pub fn picture_ready(
        &mut self,
        id: &str,
        z: u32,
        x: u32,
        y: u32,
        rgba: Vec<u8>,
    ) -> Result<(), JsError> {
        let (frame, _, tile) = tile(z, x, y).ok_or_else(|| error("no such tile"))?;
        let rgba = (!rgba.is_empty()).then_some(rgba);
        let good = self
            .engine
            .within(frame, |e| e.picture_ready(id, tile, rgba));
        if good != Some(false) {
            Ok(())
        } else {
            Err(error("a picture is not a square of up to 1024 pixels"))
        }
    }

    pub fn remove_overlay(&mut self, id: &str) {
        self.engine.set_overlay(id, None);
    }

    /// Names beside the points of an overlay already set, one for every point.
    /// `ink` is empty for the colour of the names of the map.
    pub fn name_overlay(
        &mut self,
        id: &str,
        names: Vec<String>,
        ink: &[f32],
    ) -> Result<(), JsError> {
        let ink = match ink {
            [] => None,
            c => Some(
                c.try_into()
                    .map_err(|_| error("a colour needs four numbers"))?,
            ),
        };
        self.engine.name_overlay(id, names, ink);
        Ok(())
    }

    /// Groups crowded points of an overlay that is already set.
    pub fn cluster_overlay(
        &mut self,
        id: &str,
        radius: f64,
        max_zoom: u8,
        min_points: u32,
        text_color: &[f32],
    ) -> Result<(), JsError> {
        let text_color = text_color
            .try_into()
            .map_err(|_| error("a colour needs four numbers"))?;
        let c = Clustering {
            radius: radius.clamp(1.0, 512.0),
            max_zoom: max_zoom.min(22),
            min_points,
            text_color,
        };
        self.engine.cluster_overlay(id, c);
        Ok(())
    }

    /// Draws the ready groups of an overlay that is already there as rings.
    #[expect(clippy::too_many_arguments)]
    pub fn ring_overlay(
        &mut self,
        id: &str,
        ends: Vec<u32>,
        part_colors: &[u8],
        part_counts: &[u32],
        colors: &[u8],
        background: &[f32],
        track: &[f32],
    ) -> Result<(), JsError> {
        let color = |c: &[f32]| {
            c.try_into()
                .map_err(|_| error("a colour needs four numbers"))
        };
        let colors = colors.as_chunks::<4>().0.iter();
        let rings = Rings {
            ends,
            parts: (part_colors.iter().copied())
                .zip(part_counts.iter().copied())
                .collect(),
            colors: colors.map(|c| c.map(|v| f32::from(v) / 255.0)).collect(),
            background: color(background)?,
            track: color(track)?,
        };
        self.engine.ring_overlay(id, rings);
        Ok(())
    }

    pub fn set_overlay_opacity(&mut self, id: &str, opacity: f32) {
        self.engine.set_overlay_opacity(id, opacity);
    }

    // ----------------------------------------------------------- queries --

    /// Overlay id, kind (as in `set_overlay`), count, index (-1 for a group
    /// made here), zoom where such a group falls apart (otherwise -1), lng, lat,
    /// west, south, east, north, the points of a ring for every hit.
    pub fn query_overlays(&self, x: f64, y: f64, radius: f64) -> js_sys::Array {
        let out = js_sys::Array::new();
        for t in self.engine.overlays_at([x, y], radius) {
            let (lng, lat) = self.engine.lnglat(t.at);
            let [w, s, e, n] = self.engine.bounds(t.min, t.max);
            out.push(&t.overlay.into());
            for v in [
                f64::from(t.kind as u8),
                f64::from(t.count),
                t.index.map_or(-1.0, f64::from),
                t.splits.map_or(-1.0, f64::from),
                lng,
                lat,
                w,
                s,
                e,
                n,
            ] {
                out.push(&v.into());
            }
            out.push(&js_sys::Uint32Array::from(&t.members[..]).into());
        }
        out
    }

    /// id, class, name, layer, lng, lat for every feature, topmost first.
    pub fn query(&mut self, x: f64, y: f64, radius: f64) -> js_sys::Array {
        let out = js_sys::Array::new();
        for p in self.engine.query([x, y], radius) {
            let info = CLASSES.iter().find(|c| c.class == p.class);
            let layer = info.map_or(String::new(), |i| format!("{:?}", i.layer).to_lowercase());
            let (lng, lat) = self.engine.lnglat(p.world);
            out.push(&id_text(p.id).into());
            out.push(&info.map_or("", |i| i.name).into());
            out.push(&p.name.into());
            out.push(&layer.into());
            out.push(&lng.into());
            out.push(&lat.into());
        }
        out
    }

    pub fn labels(&self) -> Vec<String> {
        self.engine.visible_labels()
    }

    pub fn tile_count(&self) -> usize {
        self.engine.tile_count()
    }

    pub fn gpu_bytes(&self) -> f64 {
        self.engine.gpu_bytes() as f64
    }
}

impl Drop for Map {
    fn drop(&mut self) {
        LOST.with_borrow_mut(|all| all.remove(&self.id));
    }
}

/// The list of [`Map::wanted`] for the frame on the screen.
fn wanted_here(e: &mut Engine) -> Vec<u32> {
    let lists = [e.wanted(), e.terrain_wanted(), e.contours_wanted()];
    let longest = lists.iter().map(|l| l.len()).max().unwrap_or(0);
    let ahead = |kind: u32, list: Vec<TileId>| list.into_iter().map(move |t| (kind, t));
    let ahead = ahead(0, e.ahead()).chain(ahead(1, e.terrain_ahead()));
    let (first, last): (Vec<_>, Vec<_>) = ahead.partition(|(_, t)| t.z == 0);
    // In turns, so that no kind waits for all tiles of another one.
    let seen = (0..longest).flat_map(|i| {
        (0u32..)
            .zip(lists)
            .filter_map(move |(k, l)| Some((k, *l.get(i)?)))
    });
    (first.into_iter().chain(seen).chain(last))
        .flat_map(|(kind, t)| [kind * KIND + u32::from(t.z), t.x, t.y])
        .collect()
}

fn named(group: &str) -> Result<Group, JsError> {
    Ok(match group {
        "poi" => Group::Poi,
        "buildings" => Group::Buildings,
        "labels" => Group::Labels,
        "transit" => Group::Transit,
        "landcover" => Group::Landcover,
        _ => return Err(error("unknown layer group")),
    })
}

fn place(lng: f64, lat: f64, zoom: f64, bearing: f64, pitch: f64) -> Place {
    Place {
        lng,
        lat,
        zoom,
        bearing,
        pitch,
    }
}

fn numbers(c: Place) -> Vec<f64> {
    vec![
        (c.lng + 180.0).rem_euclid(360.0) - 180.0,
        c.lat,
        c.zoom,
        c.bearing,
        c.pitch,
    ]
}
