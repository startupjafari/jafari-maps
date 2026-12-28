//! Fonts, shaping and the glyph atlas.
//!
//! Shaping is one glyph per character with advances: enough for Latin and
//! Cyrillic. Scripts that need contextual forms or reordering (Arabic,
//! Hebrew, Indic, Thai) and characters missing in the font are refused by
//! [`Fonts::can_draw`] rather than drawn wrong.

use crate::icons::Icon;
use crate::sdf::{self, Shape, ShapeKind};
use crate::style::Weight;
use std::collections::HashMap;
use std::sync::Arc;

/// Atlas pixels per em.
pub const EM: f32 = 40.0;
pub const ATLAS: [u32; 2] = [1024, 2048];

static MEDIUM: &[u8] = include_bytes!("../assets/Inter-Medium-subset.ttf");
static SEMIBOLD: &[u8] = include_bytes!("../assets/Inter-SemiBold-subset.ttf");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Symbol {
    Glyph(u8, u16),
    Icon(Icon),
}

/// Where a symbol lies in the atlas and how to place it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Sprite {
    /// x, y, width, height in atlas pixels; zero size for blanks.
    pub rect: [u16; 4],
    /// Offset of the top left corner from the pen position, em (y down).
    pub offset: [f32; 2],
}

pub struct Shaped {
    /// (symbol, pen x in em).
    pub glyphs: Vec<(Symbol, f32)>,
    /// Advance width, em.
    pub width: f32,
}

pub struct Fonts {
    faces: [ttf_parser::Face<'static>; 2],
    cache: HashMap<(Weight8, u32, String), Arc<Shaped>>,
}

type Weight8 = u8;

struct Outline(Shape);

impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to([x, -y]);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to([x, -y]);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.quad_to([x1, -y1], [x, -y]);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.cubic_to([x1, -y1], [x2, -y2], [x, -y]);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

impl Default for Fonts {
    fn default() -> Self {
        let face = |b| ttf_parser::Face::parse(b, 0).expect("the embedded font is valid");
        Self {
            faces: [face(MEDIUM), face(SEMIBOLD)],
            cache: HashMap::new(),
        }
    }
}

impl Fonts {
    pub fn can_draw(&self, text: &str) -> bool {
        text.chars()
            .all(|c| c.is_whitespace() || self.faces[0].glyph_index(c).is_some())
    }

    pub fn shape(&mut self, text: &str, weight: Weight, tracking: f32) -> Arc<Shaped> {
        let key = (weight as u8, tracking.to_bits(), text.to_owned());
        if let Some(s) = self.cache.get(&key) {
            return s.clone();
        }
        let face = &self.faces[weight as usize];
        let em = f32::from(face.units_per_em());
        let (mut x, mut glyphs) = (0.0, Vec::new());
        for c in text.chars() {
            let c = if c.is_whitespace() { ' ' } else { c };
            let Some(g) = face.glyph_index(c) else {
                continue;
            };
            if c != ' ' {
                glyphs.push((Symbol::Glyph(weight as u8, g.0), x));
            }
            x += f32::from(face.glyph_hor_advance(g).unwrap_or(0)) / em + tracking;
        }
        let s = Arc::new(Shaped {
            glyphs,
            width: (x - tracking).max(0.0),
        });
        if self.cache.len() > 8000 {
            self.cache.clear();
        }
        self.cache.insert(key, s.clone());
        s
    }

    fn draw(&self, s: Symbol) -> Option<sdf::Image> {
        match s {
            Symbol::Glyph(w, g) => {
                let face = self.faces.get(usize::from(w))?;
                let mut o = Outline(Shape::new(ShapeKind::Fill, false));
                face.outline_glyph(ttf_parser::GlyphId(g), &mut o)?;
                sdf::render(&[o.0], EM / f32::from(face.units_per_em()))
            }
            // An icon grid is one em, its origin is the top left corner.
            Symbol::Icon(i) => sdf::render(&i.shapes(), EM / 24.0),
        }
    }
}

/// Splits a long name into up to three balanced lines at spaces.
pub fn wrap(text: &str, width_of: &mut dyn FnMut(&str) -> f32, max: f32) -> Vec<String> {
    let total = width_of(text);
    let words: Vec<&str> = text.split_whitespace().collect();
    let lines = ((total / max).ceil() as usize)
        .clamp(1, 3)
        .min(words.len().max(1));
    if lines <= 1 {
        return vec![words.join(" ")];
    }
    // The split with the narrowest widest line; names are short enough to
    // try them all.
    let line = |a: usize, b: usize| words[a..b].join(" ");
    let n = words.len();
    let mut best = (f32::MAX, vec![text.to_owned()]);
    let mut consider = |parts: Vec<String>| {
        let w = parts.iter().map(|p| width_of(p)).fold(0.0, f32::max);
        if w < best.0 - 0.01 {
            best = (w, parts);
        }
    };
    if n > 24 {
        let k = n.div_ceil(lines);
        return (0..n).step_by(k).map(|i| line(i, (i + k).min(n))).collect();
    }
    for i in 1..n {
        if lines == 2 {
            consider(vec![line(0, i), line(i, n)]);
        } else {
            for j in i + 1..n {
                consider(vec![line(0, i), line(i, j), line(j, n)]);
            }
        }
    }
    best.1
}

/// Shelf-packed atlas image. Uploads are the caller's work.
#[derive(Default)]
pub struct Atlas {
    sprites: HashMap<Symbol, Sprite>,
    shelves: Vec<[u32; 3]>,
    bottom: u32,
    /// New pictures since the last upload: x, y, width, height, pixels.
    pub pending: Vec<([u32; 4], Vec<u8>)>,
    /// Set when the atlas was full and started over.
    pub restarted: bool,
}

impl Atlas {
    pub fn sprite(&mut self, fonts: &Fonts, s: Symbol) -> Sprite {
        if let Some(s) = self.sprites.get(&s) {
            return *s;
        }
        let mut sprite = Sprite::default();
        if let Some(img) = fonts.draw(s) {
            let size = [img.width as u32, img.height as u32];
            let at = self.allocate(size).unwrap_or_else(|| {
                *self = Self {
                    restarted: true,
                    ..Self::default()
                };
                self.allocate(size).unwrap_or([0, 0])
            });
            sprite = Sprite {
                rect: [at[0] as u16, at[1] as u16, size[0] as u16, size[1] as u16],
                offset: img.offset.map(|v| v / EM),
            };
            self.pending
                .push(([at[0], at[1], size[0], size[1]], img.data));
        }
        self.sprites.insert(s, sprite);
        sprite
    }

    fn allocate(&mut self, [w, h]: [u32; 2]) -> Option<[u32; 2]> {
        // One empty pixel between pictures keeps filtering clean.
        let (w, h) = (w + 1, h + 1);
        let fit = self
            .shelves
            .iter_mut()
            .filter(|s| s[1] >= h && s[1] <= h + h / 3 + 2 && s[2] + w <= ATLAS[0])
            .min_by_key(|s| s[1]);
        if let Some(s) = fit {
            s[2] += w;
            return Some([s[2] - w, s[0]]);
        }
        if self.bottom + h > ATLAS[1] || w > ATLAS[0] {
            return None;
        }
        self.shelves.push([self.bottom, h, w]);
        self.bottom += h;
        Some([0, self.bottom - h])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kazakh_letters_are_present_and_different() {
        let mut f = Fonts::default();
        let text = "ӘәҒғҚқҢңӨөҰұҮүҺһІіЁёЪъ№₸ŞşĞğİıÇç";
        assert!(f.can_draw(text));
        let s = f.shape(text, Weight::Medium, 0.0);
        assert_eq!(s.glyphs.len(), text.chars().count());
        let q = f.shape("қк", Weight::Medium, 0.0);
        assert_ne!(f.draw(q.glyphs[0].0), f.draw(q.glyphs[1].0));
    }

    #[test]
    fn latin_names_of_the_world_are_drawn() {
        let mut f = Fonts::default();
        for t in [
            "Cần Thơ",
            "Huế",
            "Đà Nẵng",
            "Buôn Ma Thuột",
            "Oʻzbekiston",
            "Hawaiʻi",
            "Ḩalab",
            "Ƙofar Ɗan Ɓarno",
            "Tromsø",
            "Kraków",
            "București",
        ] {
            assert!(f.can_draw(t), "{t}");
            for t in [t.to_owned(), t.to_uppercase()] {
                for w in [Weight::Medium, Weight::SemiBold] {
                    let s = f.shape(&t, w, 0.0);
                    let letters = t.chars().filter(|c| *c != ' ').count();
                    assert_eq!(s.glyphs.len(), letters, "{t}");
                    assert!(s.glyphs.iter().all(|g| f.draw(g.0).is_some()), "{t}");
                }
            }
        }
    }

    #[test]
    fn complex_scripts_are_refused() {
        let f = Fonts::default();
        for t in ["قازاقستان", "阿拉木图", "ไทย"] {
            assert!(!f.can_draw(t), "{t}");
        }
    }

    #[test]
    fn wrapping_balances_lines() {
        let mut w = |s: &str| s.chars().count() as f32;
        let l = wrap("Казахский национальный университет", &mut w, 14.0);
        assert_eq!(l, ["Казахский", "национальный", "университет"]);
        assert_eq!(wrap("Алматы", &mut w, 3.0), ["Алматы"]);
        assert_eq!(wrap("", &mut w, 3.0), [""]);
    }

    #[test]
    fn atlas_packs_without_overlap_and_restarts() {
        let f = Fonts::default();
        let mut a = Atlas::default();
        for w in 0..2 {
            for g in 1..400 {
                a.sprite(&f, Symbol::Glyph(w, g));
            }
        }
        for i in Icon::ALL {
            assert!(a.sprite(&f, Symbol::Icon(*i)).rect[2] > 0);
        }
        let r: Vec<[u32; 4]> = a.pending.iter().map(|p| p.0).collect();
        for (i, p) in r.iter().enumerate() {
            assert!(p[0] + p[2] <= ATLAS[0] && p[1] + p[3] <= ATLAS[1]);
            for q in &r[..i] {
                assert!(
                    p[0] >= q[0] + q[2]
                        || q[0] >= p[0] + p[2]
                        || p[1] >= q[1] + q[3]
                        || q[1] >= p[1] + p[3]
                );
            }
        }
        assert!(!a.restarted);
        for side in (4..60).rev() {
            while a.allocate([side, side]).is_some() {}
        }
        a.sprite(&f, Symbol::Glyph(0, 501));
        assert!(a.restarted);
    }
}
