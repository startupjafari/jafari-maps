//! Draws tiles to a PNG, to look at the data without the map engine:
//! `cargo run --release -p geobuild --example render -- TILES OUT.png ZOOM LON LAT [TILES_ACROSS]`.
use geocore::{Class, Coord, Layer, TileId, WorldPoint};
use geoformat::tile::{self, EXTENT, Tile, TileGeom, keys};
use geoformat::{Container, FileKind};
use std::io::Write;

/// Pixels of a tile, drawn twice as large for smooth edges.
const SIZE: usize = 512;
const SS: usize = 2;

type Rgb = [u8; 3];

struct Canvas {
    side: usize,
    px: Vec<Rgb>,
}

impl Canvas {
    fn dot(&mut self, x: i64, y: i64, c: Rgb) {
        let s = self.side as i64;
        if (0..s).contains(&x) && (0..s).contains(&y) {
            self.px[(y * s + x) as usize] = c;
        }
    }

    /// Even-odd fill, limited to the window of one tile.
    fn fill(&mut self, rings: &[Vec<[f64; 2]>], win: [f64; 4], c: Rgb) {
        for y in win[1] as i64..win[3] as i64 {
            let yc = y as f64 + 0.5;
            let mut xs = Vec::new();
            for r in rings {
                for i in 0..r.len() {
                    let (a, b) = (r[i], r[(i + 1) % r.len()]);
                    if (a[1] <= yc) != (b[1] <= yc) {
                        xs.push(a[0] + (yc - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
                    }
                }
            }
            xs.sort_by(f64::total_cmp);
            for p in xs.as_chunks::<2>().0 {
                for x in p[0].max(win[0]).round() as i64..p[1].min(win[2]).round() as i64 {
                    self.dot(x, y, c);
                }
            }
        }
    }

    fn line(&mut self, a: [f64; 2], b: [f64; 2], w: f64, win: [f64; 4], c: Rgb) {
        let n = (b[0] - a[0]).hypot(b[1] - a[1]).ceil().max(1.0);
        let r = (w * SS as f64 / 2.0).max(0.5);
        for i in 0..=n as i64 {
            let t = i as f64 / n;
            let (x, y) = (a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1]));
            if x < win[0] || x >= win[2] || y < win[1] || y >= win[3] {
                continue;
            }
            for dy in -r.ceil() as i64..=r.ceil() as i64 {
                for dx in -r.ceil() as i64..=r.ceil() as i64 {
                    if (dx * dx + dy * dy) as f64 <= r * r {
                        self.dot(x as i64 + dx, y as i64 + dy, c);
                    }
                }
            }
        }
    }

    fn save(&self, path: &str) -> anyhow::Result<()> {
        let n = self.side / SS;
        let mut raw = Vec::with_capacity(n * (n * 3 + 1));
        for y in 0..n {
            raw.push(0);
            for x in 0..n {
                for k in 0..3 {
                    let mut sum = 0u32;
                    for i in 0..SS * SS {
                        let at = (y * SS + i / SS) * self.side + x * SS + i % SS;
                        sum += u32::from(self.px[at][k]);
                    }
                    raw.push((sum / (SS * SS) as u32) as u8);
                }
            }
        }
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(&raw)?;
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut chunk = |kind: &[u8; 4], data: &[u8]| {
            out.extend((data.len() as u32).to_be_bytes());
            let mut crc = flate2::Crc::new();
            crc.update(kind);
            crc.update(data);
            out.extend(kind);
            out.extend(data);
            out.extend(crc.sum().to_be_bytes());
        };
        let side = (n as u32).to_be_bytes();
        chunk(b"IHDR", &[&side[..], &side, &[8, 2, 0, 0, 0]].concat());
        chunk(b"IDAT", &z.finish()?);
        chunk(b"IEND", &[]);
        Ok(std::fs::write(path, out)?)
    }
}

fn color(c: Class) -> Rgb {
    match c {
        Class::FOREST | Class::PARK | Class::GARDEN => [160, 205, 150],
        Class::GRASS | Class::SCRUB | Class::NATURE_RESERVE | Class::PITCH => [200, 226, 185],
        Class::FARMLAND => [238, 232, 200],
        Class::RESIDENTIAL => [226, 222, 220],
        Class::INDUSTRIAL | Class::MILITARY => [222, 212, 226],
        Class::COMMERCIAL | Class::EDUCATION | Class::HOSPITAL_AREA => [240, 220, 210],
        Class::SAND => [245, 235, 190],
        Class::ROCK => [210, 205, 200],
        Class::GLACIER => [225, 240, 250],
        Class::WETLAND => [190, 220, 215],
        Class::MOTORWAY | Class::TRUNK => [225, 95, 60],
        Class::PRIMARY => [240, 150, 60],
        Class::SECONDARY => [230, 190, 70],
        Class::COUNTRY_BORDER => [120, 40, 140],
        Class::REGION_BORDER | Class::DISTRICT_BORDER => [180, 130, 200],
        c => match c.layer() {
            Some(Layer::Water) => [130, 180, 225],
            Some(Layer::Waterway) => [100, 155, 215],
            Some(Layer::Building) => [190, 175, 165],
            Some(Layer::Rail) => [90, 90, 90],
            Some(Layer::Road) => [150, 150, 160],
            Some(Layer::Place) => [200, 0, 0],
            Some(Layer::Poi) => [0, 90, 200],
            _ => [205, 205, 210],
        },
    }
}

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let c = Container::open(a[1].as_ref(), FileKind::Tiles)?;
    let blobs = c.blobs(tile::BLOBS)?;
    let zoom: u8 = a[3].parse()?;
    let across: i64 = a.get(6).map_or(Ok(2), |v| v.parse())?;
    let at = Coord::from_degrees(a[4].parse()?, a[5].parse()?);
    let mid = TileId::containing(WorldPoint::from_coord(at), zoom);
    let side = across as usize * SIZE * SS;
    let mut cv = Canvas {
        side,
        px: vec![[245, 243, 238]; side * side],
    };
    for layer in Layer::ALL {
        for i in 0..across * across {
            let (dx, dy) = (i % across, i / across);
            let x = i64::from(mid.x) - across / 2 + dx;
            let y = i64::from(mid.y) - across / 2 + dy;
            let Some(id) = u32::try_from(x)
                .ok()
                .zip(u32::try_from(y).ok())
                .and_then(|(x, y)| TileId::new(zoom, x, y))
            else {
                continue;
            };
            let Some(blob) = blobs.get(id.key())? else {
                continue;
            };
            let t = Tile::from_blob(blob)?;
            if layer == Layer::Land {
                println!("{}/{}/{}: {} bytes", id.z, id.x, id.y, blob.len());
            }
            let s = (SIZE * SS) as f64;
            let o = [dx as f64 * s, dy as f64 * s];
            let win = [o[0], o[1], o[0] + s, o[1] + s];
            for f in t.layer(layer).iter().flat_map(|l| &l.features) {
                let parts: Vec<Vec<[f64; 2]>> = f
                    .parts
                    .iter()
                    .map(|p| {
                        p.iter()
                            .map(|p| [0, 1].map(|k| o[k] + f64::from(p[k]) * s / f64::from(EXTENT)))
                            .collect()
                    })
                    .collect();
                match f.geom {
                    TileGeom::Polygon => cv.fill(&parts, win, color(f.class)),
                    TileGeom::Line => {
                        let w = match f.class {
                            Class::MOTORWAY | Class::TRUNK | Class::PRIMARY => 2.5,
                            Class::COUNTRY_BORDER | Class::RIVER => 1.6,
                            _ => 1.0,
                        };
                        for p in &parts {
                            p.windows(2)
                                .for_each(|e| cv.line(e[0], e[1], w, win, color(f.class)));
                        }
                    }
                    TileGeom::Point => {
                        for p in parts.iter().flatten() {
                            cv.line(*p, *p, 5.0, win, color(f.class));
                        }
                        if matches!(layer, Layer::Water | Layer::Place) && zoom < 8 {
                            println!(
                                "  {} rank {} zoom {zoom}",
                                f.str("name").unwrap_or("?"),
                                f.int(keys::RANK).unwrap_or(0)
                            );
                        }
                    }
                }
            }
        }
    }
    cv.save(&a[2])
}
