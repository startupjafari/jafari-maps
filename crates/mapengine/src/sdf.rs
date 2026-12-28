//! Signed distance fields of vector outlines (the idea is from C. Green,
//! "Improved Alpha-Tested Magnification", 2007). Distances are exact, taken
//! from the flattened outline, not from a rasterised picture.

/// Distance in pixels that maps to the ends of the 0..=255 range.
pub const SPREAD: f32 = 7.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShapeKind {
    /// Non-zero winding rule.
    Fill,
    /// Round pen of this width.
    Stroke(f32),
}

#[derive(Clone, Debug)]
pub struct Shape {
    kind: ShapeKind,
    /// Subtracted from the shapes before it.
    cut: bool,
    segments: Vec<[[f32; 2]; 2]>,
    first: [f32; 2],
    last: [f32; 2],
}

impl Shape {
    pub fn new(kind: ShapeKind, cut: bool) -> Self {
        Self {
            kind,
            cut,
            segments: Vec::new(),
            first: [0.0; 2],
            last: [0.0; 2],
        }
    }

    pub fn points(&self) -> impl Iterator<Item = [f32; 2]> + '_ {
        self.segments.iter().flatten().copied()
    }

    pub fn move_to(&mut self, p: [f32; 2]) {
        self.first = p;
        self.last = p;
    }

    pub fn line_to(&mut self, p: [f32; 2]) {
        self.segments.push([self.last, p]);
        self.last = p;
    }

    pub fn quad_to(&mut self, c: [f32; 2], p: [f32; 2]) {
        let a = self.last;
        for i in 1..=8 {
            let t = i as f32 / 8.0;
            let u = 1.0 - t;
            self.line_to([0, 1].map(|k| u * u * a[k] + 2.0 * u * t * c[k] + t * t * p[k]));
        }
    }

    pub fn cubic_to(&mut self, c: [f32; 2], d: [f32; 2], p: [f32; 2]) {
        let a = self.last;
        for i in 1..=12 {
            let t = i as f32 / 12.0;
            let u = 1.0 - t;
            self.line_to([0, 1].map(|k| {
                u * u * u * a[k]
                    + 3.0 * u * u * t * c[k]
                    + 3.0 * u * t * t * d[k]
                    + t * t * t * p[k]
            }));
        }
    }

    pub fn close(&mut self) {
        if self.last != self.first {
            self.line_to(self.first);
        }
    }

    pub fn circle(&mut self, c: [f32; 2], r: f32) {
        self.move_to([c[0] + r, c[1]]);
        for i in 1..=32 {
            let (s, k) = (i as f32 / 32.0 * std::f32::consts::TAU).sin_cos();
            self.line_to([c[0] + r * k, c[1] + r * s]);
        }
    }

    /// Distance to this shape in pixels, negative inside, clamped to
    /// ±SPREAD. Pixel (0,0) is centred at `origin`.
    fn distance(&self, origin: [f32; 2], scale: f32, w: usize, h: usize) -> Vec<f32> {
        let pen = match self.kind {
            ShapeKind::Fill => 0.0,
            ShapeKind::Stroke(w) => w / 2.0 * scale,
        };
        let reach = SPREAD + pen;
        let mut d = vec![reach * reach; w * h];
        let px = |p: [f32; 2]| [p[0] * scale - origin[0], p[1] * scale - origin[1]];
        // Crossings of each pixel row, for the winding number.
        let mut rows: Vec<Vec<(f32, i32)>> = vec![Vec::new(); h];
        for s in &self.segments {
            let (a, b) = (px(s[0]), px(s[1]));
            let e = [b[0] - a[0], b[1] - a[1]];
            let len2 = (e[0] * e[0] + e[1] * e[1]).max(1e-12);
            let lo =
                |i: usize, n: usize| ((a[i].min(b[i]) - reach).ceil().max(0.0) as usize).min(n);
            let hi = |i: usize, n: usize| {
                ((a[i].max(b[i]) + reach).floor() + 1.0).clamp(0.0, n as f32) as usize
            };
            for y in lo(1, h)..hi(1, h) {
                for x in lo(0, w)..hi(0, w) {
                    let q = [x as f32 - a[0], y as f32 - a[1]];
                    let t = ((q[0] * e[0] + q[1] * e[1]) / len2).clamp(0.0, 1.0);
                    let r = [q[0] - e[0] * t, q[1] - e[1] * t];
                    let v = r[0] * r[0] + r[1] * r[1];
                    let cell = &mut d[y * w + x];
                    *cell = cell.min(v);
                }
            }
            if self.kind == ShapeKind::Fill && a[1] != b[1] {
                let (top, bottom, dir) = if a[1] < b[1] { (a, b, 1) } else { (b, a, -1) };
                let from = top[1].ceil().max(0.0) as usize;
                for (y, row) in rows.iter_mut().enumerate().skip(from) {
                    let y = y as f32;
                    if y >= bottom[1] {
                        break;
                    }
                    let t = (y - top[1]) / (bottom[1] - top[1]);
                    row.push((top[0] + (bottom[0] - top[0]) * t, dir));
                }
            }
        }
        for v in &mut d {
            *v = v.sqrt() - pen;
        }
        for (y, mut row) in rows.into_iter().enumerate() {
            row.sort_by(|a, b| a.0.total_cmp(&b.0));
            let (mut k, mut wind) = (0, 0);
            for x in 0..w {
                while k < row.len() && row[k].0 <= x as f32 {
                    wind += row[k].1;
                    k += 1;
                }
                if wind != 0 {
                    d[y * w + x] = -d[y * w + x];
                }
            }
        }
        d
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    /// 0..=255 from SPREAD pixels outside to SPREAD pixels inside.
    pub data: Vec<u8>,
    /// Position of the top left corner relative to the drawing origin, pixels.
    pub offset: [f32; 2],
}

/// Draws shapes scaled to pixels. `None` when there is nothing to draw.
pub fn render(shapes: &[Shape], scale: f32) -> Option<Image> {
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for s in shapes.iter().filter(|s| !s.cut) {
        let pen = match s.kind {
            ShapeKind::Fill => 0.0,
            ShapeKind::Stroke(w) => w / 2.0,
        };
        for p in s.points() {
            for i in 0..2 {
                lo[i] = lo[i].min((p[i] - pen) * scale);
                hi[i] = hi[i].max((p[i] + pen) * scale);
            }
        }
    }
    if lo[0] > hi[0] {
        return None;
    }
    let min = lo.map(|v| (v - SPREAD).floor());
    let size = [0, 1].map(|i| ((hi[i] + SPREAD).ceil() - min[i]).clamp(1.0, 512.0) as usize);
    let origin = min.map(|v| v + 0.5);
    let mut acc = vec![SPREAD; size[0] * size[1]];
    for s in shapes {
        for (a, d) in acc
            .iter_mut()
            .zip(s.distance(origin, scale, size[0], size[1]))
        {
            *a = if s.cut { a.max(-d) } else { a.min(d) };
        }
    }
    let data = acc
        .iter()
        .map(|d| {
            ((0.5 - d / (2.0 * SPREAD)) * 255.0)
                .round()
                .clamp(0.0, 255.0) as u8
        })
        .collect();
    Some(Image {
        width: size[0],
        height: size[1],
        data,
        offset: min,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn circle_distances_are_exact() {
        let mut s = Shape::new(ShapeKind::Fill, false);
        s.circle([12.0, 12.0], 8.0);
        let img = render(&[s], 2.0).unwrap();
        for y in 0..img.height {
            for x in 0..img.width {
                let p = [
                    x as f32 + 0.5 + img.offset[0] - 24.0,
                    y as f32 + 0.5 + img.offset[1] - 24.0,
                ];
                let d = (p[0].hypot(p[1]) - 16.0).clamp(-SPREAD, SPREAD);
                let v = f32::from(img.data[y * img.width + x]) / 255.0;
                assert!(((0.5 - v) * 2.0 * SPREAD - d).abs() < 0.15);
            }
        }
    }

    #[test]
    fn cut_makes_a_hole() {
        let mut a = Shape::new(ShapeKind::Fill, false);
        a.circle([12.0, 12.0], 10.0);
        let mut b = Shape::new(ShapeKind::Fill, true);
        b.circle([12.0, 12.0], 5.0);
        let img = render(&[a, b], 2.0).unwrap();
        assert_eq!(img.data[img.height / 2 * img.width + img.width / 2], 0);
    }
}
