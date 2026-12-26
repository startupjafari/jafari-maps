//! Which parts of a tile a view needs.
//!
//! A tile is much larger than a small screen, and overzoomed ones are many
//! times larger. Its elements are sorted by the cells of a grid, so that what
//! lies outside of the view is not sent to the GPU: on weak devices the
//! vertices, not the pixels, take the time.

use crate::camera::View;
use crate::cover::{Piece, ground, local_rect, overlaps};
use bytemuck::{Pod, Zeroable};
use std::ops::Range;

/// Cells on each side of a tile.
const SIDE: usize = 8;
const UNITS: f64 = 4096.0;
pub const ALL: u64 = u64::MAX;

/// Consecutive elements of one row of the style and one cell.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Pod, Zeroable)]
pub struct Span {
    /// Bit for every cell the elements reach into.
    pub cells: u64,
    pub start: u32,
    pub count: u32,
    pub row: u32,
    pub pad: u32,
}

fn cell(v: i32) -> usize {
    (v.clamp(0, UNITS as i32 - 1) as usize) * SIDE / UNITS as usize
}

/// Place along a curve that keeps neighbours together (Morton).
fn order(x: usize, y: usize) -> u32 {
    (0..3).fold(0, |o, b| {
        o | ((x >> b & 1) << (2 * b) | (y >> b & 1) << (2 * b + 1)) as u32
    })
}

/// Where an element goes, and the cells its box covers. What lies outside of
/// the tile counts for the nearest cell.
pub fn reach(points: &[[i16; 2]]) -> (u32, u64) {
    let (mut lo, mut hi) = ([i32::MAX; 2], [i32::MIN; 2]);
    for p in points {
        for k in 0..2 {
            lo[k] = lo[k].min(i32::from(p[k]));
            hi[k] = hi[k].max(i32::from(p[k]));
        }
    }
    let [a, b] = [lo.map(cell), hi.map(cell)];
    let mut cells = 0;
    for y in a[1]..=b[1] {
        for x in a[0]..=b[0] {
            cells |= 1 << (y * SIDE + x);
        }
    }
    // Large ones stand together at the end: they must not make a cell large.
    let place = if b[0] - a[0] > 1 || b[1] - a[1] > 1 {
        64
    } else {
        order(cell((lo[0] + hi[0]) / 2), cell((lo[1] + hi[1]) / 2))
    };
    (place, cells)
}

/// Sorts elements of one row by their cells and tells the spans. The order in
/// a cell stays.
pub fn sort<T: Copy>(
    items: &mut [T],
    first: u32,
    size: u32,
    row: u32,
    spans: &mut Vec<Span>,
    points: impl Fn(&T) -> [[i16; 2]; 3],
) {
    sort_by(items, first, size, row, spans, |t| reach(&points(t)));
}

/// As [`sort`], with a place for every element and the cells it reaches.
pub fn sort_by<T: Copy>(
    items: &mut [T],
    first: u32,
    size: u32,
    row: u32,
    spans: &mut Vec<Span>,
    reach: impl Fn(&T) -> (u32, u64),
) {
    let mut keyed: Vec<(u32, u64, T)> = items
        .iter()
        .map(|t| {
            let (place, cells) = reach(t);
            (place, cells, *t)
        })
        .collect();
    keyed.sort_by_key(|k| k.0);
    let mut last = None;
    for (i, (place, cells, t)) in keyed.into_iter().enumerate() {
        items[i] = t;
        match spans.last_mut() {
            Some(s) if last == Some(place) => {
                s.cells |= cells;
                s.count += size;
            }
            _ => spans.push(Span {
                cells,
                start: first + i as u32 * size,
                count: size,
                row,
                pad: 0,
            }),
        }
        last = Some(place);
    }
}

/// Parts of `range` to draw. Hidden elements shorter than `gap` are drawn all
/// the same: a further call would cost more.
pub fn visible(
    spans: &[Span],
    range: Range<u32>,
    cells: u64,
    gap: u32,
    shown: impl Fn(u32) -> bool,
    mut draw: impl FnMut(Range<u32>),
) {
    let from = spans.partition_point(|s| s.start < range.start);
    let mut open: Option<Range<u32>> = None;
    for s in spans[from..].iter().take_while(|s| s.start < range.end) {
        if s.cells & cells == 0 || !shown(s.row) {
            continue;
        }
        let end = s.start + s.count;
        match &mut open {
            Some(r) if s.start - r.end <= gap => r.end = end,
            _ => {
                if let Some(r) = open.replace(s.start..end) {
                    draw(r);
                }
            }
        }
    }
    if let Some(r) = open {
        draw(r);
    }
}

/// Finds the cells of tiles that can be on the screen.
pub struct Sight<'a> {
    view: &'a View,
    ground: [[f64; 2]; 4],
}

impl<'a> Sight<'a> {
    pub fn new(view: &'a View) -> Self {
        Self {
            view,
            ground: ground(view),
        }
    }

    /// `margin`: how far elements reach out of their box, pixels on the
    /// ground.
    pub fn cells(&self, p: &Piece, margin: f64) -> u64 {
        let (o, side) = local_rect(self.view, p.place);
        let step = side / SIDE as f64;
        let wide = margin / side * UNITS;
        let clip = p.clip.map(f64::from);
        let within = |x: usize, y: usize| {
            [x, y].iter().enumerate().all(|(k, &c)| {
                let from = c as f64 * UNITS / SIDE as f64;
                from - wide < clip[k + 2] && from + UNITS / SIDE as f64 + wide > clip[k]
            })
        };
        let globe = self.view.globe > 0.0;
        // The whole globe: its edge goes through the cells.
        if globe && p.place.id.z <= 2 {
            return ALL;
        }
        let bent = globe.then(|| self.lattice(o, step));
        let mut out = 0;
        for y in 0..SIDE {
            for x in 0..SIDE {
                let seen = within(x, y)
                    && match &bent {
                        Some(points) => self.on_screen(points, x, y, margin),
                        None => {
                            let at = [
                                o[0] + x as f64 * step - margin,
                                o[1] + y as f64 * step - margin,
                            ];
                            overlaps(&self.ground, at, step + 2.0 * margin)
                        }
                    };
                out |= u64::from(seen) << (y * SIDE + x);
            }
        }
        out
    }

    /// Corners and middles of the cells on the screen.
    fn lattice(&self, o: [f64; 2], step: f64) -> Vec<Option<[f64; 2]>> {
        let n = 2 * SIDE + 1;
        (0..n * n)
            .map(|i| {
                let at = [i % n, i / n].map(|v| v as f64 * step / 2.0);
                let p = self.view.project_local([o[0] + at[0], o[1] + at[1]])?;
                Some([p[0], p[1]])
            })
            .collect()
    }

    fn on_screen(&self, points: &[Option<[f64; 2]>], x: usize, y: usize, margin: f64) -> bool {
        let n = 2 * SIDE + 1;
        let near = (0..9).filter_map(|i| points[(2 * y + i / 3) * n + 2 * x + i % 3]);
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in near {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let size = [self.view.viewport.width, self.view.viewport.height];
        lo[0] <= hi[0]
            && (0..2).all(|k| {
                let slack = (hi[k] - lo[k]) * 0.3 + 8.0 + margin;
                hi[k] + slack > 0.0 && lo[k] - slack < size[k]
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_element_stays_and_is_found_by_its_cells() {
        // Dots over the tile and its margin, one line across all of it.
        let mut items: Vec<[[i16; 2]; 3]> = (0..500i32)
            .map(|i| [[(i * 37 % 4200 - 50) as i16, (i * 911 % 4200 - 50) as i16]; 3])
            .collect();
        items.push([[0, 0], [4095, 4095], [0, 0]]);
        let before = items.clone();
        let mut spans = Vec::new();
        sort(&mut items, 100, 1, 7, &mut spans, |t| *t);
        let mut sorted = items.clone();
        let mut was = before.clone();
        sorted.sort_unstable();
        was.sort_unstable();
        assert_eq!(sorted, was);
        assert_eq!(spans.iter().map(|s| s.count).sum::<u32>(), 501);
        assert!(
            spans
                .windows(2)
                .all(|w| w[0].start + w[0].count == w[1].start)
        );
        assert_eq!(spans.last().unwrap().cells, ALL);
        for bit in 0..64 {
            let mut got = Vec::new();
            visible(&spans, 100..601, 1 << bit, 0, |r| r == 7, |r| got.extend(r));
            for (i, item) in items.iter().enumerate() {
                let hit = reach(item).1 & 1 << bit != 0;
                assert!(!hit || got.contains(&(100 + i as u32)), "{bit} {i}");
            }
            assert!(got.len() < 120, "{bit}: {}", got.len());
        }
    }

    #[test]
    fn small_gaps_are_joined_and_hidden_rows_left_out() {
        let span = |start, count, row, cells| Span {
            cells,
            start,
            count,
            row,
            pad: 0,
        };
        let spans = [
            span(0, 10, 1, 1),
            span(10, 5, 1, 2),
            span(15, 10, 2, 1),
            span(25, 90, 1, 2),
            span(115, 5, 1, 1),
        ];
        let run = |gap, hidden, range| {
            let mut out = Vec::new();
            visible(&spans, range, 1, gap, |r| r != hidden, |r| out.push(r));
            out
        };
        assert_eq!(run(5, 0, 0..120), [0..25, 115..120]);
        assert_eq!(run(4, 0, 0..120), [0..10, 15..25, 115..120]);
        assert_eq!(run(5, 2, 0..120), [0..10, 115..120]);
        assert_eq!(run(5, 0, 15..115), vec![Range { start: 15, end: 25 }]);
    }
}
