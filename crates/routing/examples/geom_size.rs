//! What the shapes of roads would cost with the coder of the objects:
//! `geom_size graph.jgf`.

use geocore::{Attrs, Class, Coord, Feature, FeatureId, Geometry, SourceKind};
use geoformat::features::{decode_blob, encode_blob_in};
use std::time::Instant;

/// Points within `aside` metres of the rest are left out.
fn thin(line: &[Coord], aside: f64) -> Vec<Coord> {
    let (Some(&a), Some(&b)) = (line.first(), line.last()) else {
        return vec![];
    };
    let k = a.lat_deg().to_radians().cos() * 0.011_119_5;
    let at = |c: Coord| {
        [
            f64::from(c.lon - a.lon) * k,
            f64::from(c.lat - a.lat) * 0.011_119_5,
        ]
    };
    let d = at(b);
    let len = d[0] * d[0] + d[1] * d[1];
    let off = |c: &Coord| {
        let v = at(*c);
        let t = if len > 0.0 {
            ((v[0] * d[0] + v[1] * d[1]) / len).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (v[0] - t * d[0]).hypot(v[1] - t * d[1])
    };
    let far =
        (1..line.len().saturating_sub(1)).max_by(|i, j| off(&line[*i]).total_cmp(&off(&line[*j])));
    match far {
        Some(i) if off(&line[i]) > aside => {
            let mut out = thin(&line[..=i], aside);
            out.pop();
            out.extend(thin(&line[i..], aside));
            out
        }
        _ => vec![a, b],
    }
}

fn main() {
    let path = std::env::args().nth(1).unwrap();
    let lines = routing::check::lines(path.as_ref()).unwrap();
    let inner = |l: &Vec<Vec<Coord>>| l.iter().map(|l| l.len() - 2).sum::<usize>();
    println!("{} segments, {} inner points", lines.len(), inner(&lines));
    for (what, aside) in [("all points", 0.0), ("0.5 m", 0.5), ("1 m", 1.0)] {
        let list: Vec<Vec<Coord>> = if aside > 0.0 {
            lines.iter().map(|l| thin(l, aside)).collect()
        } else {
            lines.clone()
        };
        for block in [64, 256, 2048] {
            let (mut size, mut ends, mut n) = (0, 0, 0);
            let mut read = Vec::new();
            for (i, part) in list.chunks(block).enumerate().step_by(20) {
                let blob = |whole: bool| {
                    let f = |(j, l): (usize, &Vec<Coord>)| Feature {
                        id: FeatureId::new(SourceKind::Way, (i * block + j) as u64),
                        class: Class::SERVICE,
                        geometry: Geometry::Lines(vec![if whole {
                            l.clone()
                        } else {
                            vec![l[0], l[l.len() - 1]]
                        }]),
                        attrs: Attrs::default(),
                    };
                    encode_blob_in(&part.iter().enumerate().map(f).collect::<Vec<_>>(), 10).unwrap()
                };
                let b = blob(true);
                let start = Instant::now();
                decode_blob(&b).unwrap();
                read.push(start.elapsed().as_micros());
                size += b.len();
                ends += blob(false).len();
                n += part.len();
            }
            read.sort_unstable();
            println!(
                "{what}, {} points, by {block}: {:.2} bytes a segment without its ends ({:.2} with), {} us to read",
                inner(&list),
                (size as f64 - ends as f64) / n as f64,
                size as f64 / n as f64,
                read[read.len() / 2]
            );
        }
    }
}
