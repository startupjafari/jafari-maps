//! Fewer vertices for outlines that are finer than any map shows them.

use crate::model::Shape;

type Point = [f64; 2];

/// Metres of a degree of latitude.
const DEGREE: f64 = 111_320.0;

/// Leaves out vertices nearer than `metres` to the line without them. What
/// would become a line or a point stays as it was, but for holes, which go.
pub fn simplify(s: &mut Shape, metres: f64) {
    let polygon = |p: &mut Vec<Vec<Point>>| {
        let mut first = true;
        p.retain_mut(|r| {
            let outer = std::mem::take(&mut first);
            match ring(r, metres) {
                Some(l) => *r = l,
                None => return outer,
            }
            true
        });
    };
    match s {
        Shape::Point(_) => {}
        Shape::LineString(l) => *l = line(l, metres),
        Shape::MultiLineString(m) => m.iter_mut().for_each(|l| *l = line(l, metres)),
        Shape::Polygon(p) => polygon(p),
        Shape::MultiPolygon(m) => m.iter_mut().for_each(polygon),
    }
}

/// A closed ring; `None`: nothing of it is left.
fn ring(r: &[Point], metres: f64) -> Option<Vec<Point>> {
    let first = r.first()?;
    // The vertex farthest from the first divides it into two lines.
    let far = |p: &Point| (p[0] - first[0]).powi(2) + (p[1] - first[1]).powi(2);
    let at = (1..r.len()).max_by(|a, b| far(&r[*a]).total_cmp(&far(&r[*b])))?;
    let mut out = line(&r[..=at], metres);
    out.pop();
    out.extend(line(&r[at..], metres));
    (out.len() > 3).then_some(out)
}

/// Douglas and Peucker's method; both ends stay.
fn line(l: &[Point], metres: f64) -> Vec<Point> {
    if l.len() < 3 {
        return l.to_vec();
    }
    let mut keep = vec![false; l.len()];
    (keep[0], keep[l.len() - 1]) = (true, true);
    let mut stack = vec![(0, l.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let k = l[a][1].to_radians().cos().max(0.01);
        let (p, q) = (l[a], l[b]);
        let v = [(q[0] - p[0]) * k, q[1] - p[1]];
        let len = v[0] * v[0] + v[1] * v[1];
        let off = |c: Point| {
            let w = [(c[0] - p[0]) * k, c[1] - p[1]];
            let t = if len > 0.0 {
                ((w[0] * v[0] + w[1] * v[1]) / len).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (w[0] - t * v[0]).hypot(w[1] - t * v[1]) * DEGREE
        };
        let worst = (a + 1..b)
            .map(|i| (off(l[i]), i))
            .max_by(|x, y| x.0.total_cmp(&y.0));
        if let Some((d, i)) = worst
            && d > metres
        {
            keep[i] = true;
            stack.extend([(a, i), (i, b)]);
        }
    }
    let kept = l.iter().zip(&keep).filter(|(_, k)| **k);
    kept.map(|(p, _)| *p).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A circle with so many vertices.
    fn circle(at: Point, radius: f64, n: usize) -> Vec<Point> {
        let turn = |i: usize| (i % n) as f64 / n as f64 * std::f64::consts::TAU;
        let one = |i: usize| {
            [
                at[0] + radius * turn(i).cos(),
                at[1] + radius * turn(i).sin(),
            ]
        };
        (0..=n).map(one).collect()
    }

    #[test]
    fn outlines_lose_what_is_not_seen() {
        let (large, hole) = (
            circle([10.0, 0.0], 0.1, 5000),
            circle([10.0, 0.0], 0.05, 5000),
        );
        let speck = circle([10.05, 0.0], 0.000_05, 20);
        let mut s =
            Shape::MultiPolygon(vec![vec![large, hole, speck.clone()], vec![speck.clone()]]);
        simplify(&mut s, 15.0);
        let Shape::MultiPolygon(m) = s else { panic!() };
        // The smallest island stays whole, a hole as small goes.
        assert_eq!((m[0].len(), &m[1]), (2, &vec![speck]));
        for (r, radius) in m[0].iter().zip([0.1, 0.05]) {
            assert!(r.len() > 20 && r.len() < 120, "{}", r.len());
            assert_eq!(r.first(), r.last());
            for w in r.windows(2) {
                let mid = [(w[0][0] + w[1][0]) / 2.0 - 10.0, (w[0][1] + w[1][1]) / 2.0];
                assert!((radius - mid[0].hypot(mid[1])) * DEGREE <= 15.1);
            }
        }
    }

    #[test]
    fn lines_keep_their_ends() {
        let mut s = Shape::LineString(vec![[0.0, 0.0], [0.5, 0.000_01], [1.0, 0.0], [1.0, 1.0]]);
        simplify(&mut s, 5.0);
        assert_eq!(
            s,
            Shape::LineString(vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]])
        );
    }
}
