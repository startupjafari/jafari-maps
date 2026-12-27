//! Hand-made maps: a minimal PBF writer and a builder of small networks.
#![allow(dead_code, clippy::type_complexity)]

use routing::{Profile, Route, RouteError, RouteRequest, RouteResponse, Router, Stats};

#[derive(Default, Clone)]
pub struct Map {
    nodes: Vec<(i64, f64, f64, Vec<(String, String)>)>,
    ways: Vec<(i64, Vec<i64>, Vec<(String, String)>)>,
    relations: Vec<(i64, Vec<(u64, i64, String)>, Vec<(String, String)>)>,
}

fn tags(t: &str) -> Vec<(String, String)> {
    t.split_whitespace()
        .map(|kv| {
            let (k, v) = kv.split_once('=').expect("key=value");
            (k.to_owned(), v.replace('_', " ").replace('~', "_"))
        })
        .collect()
}

fn varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn zigzag(v: i64) -> u64 {
    ((v << 1) ^ (v >> 63)) as u64
}

fn int(out: &mut Vec<u8>, field: u32, v: u64) {
    varint(out, u64::from(field) << 3);
    varint(out, v);
}

fn bytes(out: &mut Vec<u8>, field: u32, v: &[u8]) {
    varint(out, u64::from(field) << 3 | 2);
    varint(out, v.len() as u64);
    out.extend_from_slice(v);
}

struct Strings(Vec<String>);

impl Strings {
    fn id(&mut self, s: &str) -> u64 {
        match self.0.iter().position(|x| x == s) {
            Some(i) => i as u64,
            None => {
                self.0.push(s.to_owned());
                self.0.len() as u64 - 1
            }
        }
    }

    fn tags(&mut self, out: &mut Vec<u8>, tags: &[(String, String)]) {
        let (mut k, mut v) = (Vec::new(), Vec::new());
        for t in tags {
            varint(&mut k, self.id(&t.0));
            varint(&mut v, self.id(&t.1));
        }
        bytes(out, 2, &k);
        bytes(out, 3, &v);
    }
}

impl Map {
    /// Position in metres from the origin; tags as `key=value key=value`,
    /// where `_` in a value means a space and `~` an underscore.
    pub fn node(&mut self, id: i64, x: f64, y: f64, t: &str) -> &mut Self {
        self.nodes.push((id, x, y, tags(t)));
        self
    }

    pub fn way(&mut self, id: i64, refs: &[i64], t: &str) -> &mut Self {
        self.ways.push((id, refs.to_vec(), tags(t)));
        self
    }

    /// Where the nodes are, metres.
    pub fn corners(&self) -> Vec<(f64, f64)> {
        self.nodes.iter().map(|n| (n.1, n.2)).collect()
    }

    /// The gates stay, but anybody may pass them.
    pub fn open_gates(&mut self) -> &mut Self {
        for n in &mut self.nodes {
            n.3.retain(|(k, v)| k != "access" || v != "private");
        }
        self
    }

    /// Members: `(kind, id, role)` with kind 0 — node, 1 — way.
    pub fn relation(&mut self, id: i64, members: &[(u64, i64, &str)], t: &str) -> &mut Self {
        let m = members.iter().map(|m| (m.0, m.1, m.2.to_owned())).collect();
        self.relations.push((id, m, tags(t)));
        self
    }

    pub fn position(&self, x: f64, y: f64) -> [f64; 2] {
        // Near Almaty; the scale of longitudes is fixed for the whole map.
        // Metres in a degree on WGS84 at this latitude.
        let lat = 43.25 + y / 111_097.6;
        let lon = 76.9 + x / 81_209.6;
        [lon, lat]
    }

    fn terrain(&self, path: &std::path::Path, surface: &dyn Fn(f64, f64) -> f64) {
        use geocore::mercator::{TileId, WorldPoint};
        use geoformat::raster::{BLOBS, CELLS, HeightTile, SAMPLES, locate};
        const ZOOM: u8 = 12;
        let at = |x: f64, y: f64| {
            let [lon, lat] = self.position(x, y);
            locate(geocore::Coord::from_degrees(lon, lat), ZOOM).0
        };
        let (a, b) = (at(-1000.0, 9000.0), at(9000.0, -1000.0));
        let mut tiles = Vec::new();
        for y in a.y..=b.y {
            for x in a.x..=b.x {
                let tile = TileId { z: ZOOM, x, y };
                let (ox, oy, side) = tile.origin();
                let heights = (0..SAMPLES * SAMPLES).map(|i| {
                    let part = |k: usize| (side as f64 * k as f64 / CELLS as f64) as u64;
                    let c = WorldPoint {
                        x: (ox + part(i % SAMPLES)) as u32,
                        y: (oy + part(i / SAMPLES)) as u32,
                    }
                    .to_coord();
                    surface(
                        (c.lon_deg() - 76.9) * 81_209.6,
                        (c.lat_deg() - 43.25) * 111_097.6,
                    ) as f32
                });
                let tile_heights = HeightTile::new(heights.collect()).expect("size");
                if tile_heights.has_data() {
                    tiles.push((tile.key(), tile_heights.encode(5, 1).expect("encode")));
                }
            }
        }
        tiles.sort();
        let mut w =
            geoformat::ContainerWriter::create(path, geoformat::FileKind::Raster).expect("create");
        let mut blobs = w.blobs(BLOBS).expect("blobs");
        for (key, blob) in &tiles {
            blobs.push(*key, blob).expect("push");
        }
        blobs.finish().expect("finish");
        w.section(*b"META", br#"{"max_zoom":12,"bbox":[76.8,43.2,77.1,43.4]}"#)
            .expect("meta");
        w.finish().expect("finish");
    }

    pub fn pbf(&self) -> Vec<u8> {
        let mut s = Strings(vec![String::new()]);
        let mut groups = Vec::new();
        let mut nodes = self.nodes.clone();
        nodes.sort_by_key(|n| n.0);
        let mut g = Vec::new();
        for (id, x, y, t) in &nodes {
            let [lon, lat] = self.position(*x, *y);
            let mut m = Vec::new();
            int(&mut m, 1, zigzag(*id));
            s.tags(&mut m, t);
            int(&mut m, 8, zigzag((lat * 1e7).round() as i64));
            int(&mut m, 9, zigzag((lon * 1e7).round() as i64));
            bytes(&mut g, 1, &m);
        }
        groups.push(g);
        let mut g = Vec::new();
        for (id, refs, t) in &self.ways {
            let mut m = Vec::new();
            int(&mut m, 1, *id as u64);
            s.tags(&mut m, t);
            let (mut r, mut last) = (Vec::new(), 0);
            for v in refs {
                varint(&mut r, zigzag(v - last));
                last = *v;
            }
            bytes(&mut m, 8, &r);
            bytes(&mut g, 3, &m);
        }
        groups.push(g);
        let mut g = Vec::new();
        for (id, members, t) in &self.relations {
            let mut m = Vec::new();
            int(&mut m, 1, *id as u64);
            s.tags(&mut m, t);
            let (mut roles, mut ids, mut kinds, mut last) = (Vec::new(), Vec::new(), Vec::new(), 0);
            for (kind, id, role) in members {
                varint(&mut roles, s.id(role));
                varint(&mut ids, zigzag(id - last));
                varint(&mut kinds, *kind);
                last = *id;
            }
            bytes(&mut m, 8, &roles);
            bytes(&mut m, 9, &ids);
            bytes(&mut m, 10, &kinds);
            bytes(&mut g, 4, &m);
        }
        groups.push(g);
        let mut table = Vec::new();
        for x in &s.0 {
            bytes(&mut table, 1, x.as_bytes());
        }
        let mut block = Vec::new();
        bytes(&mut block, 1, &table);
        for g in &groups {
            bytes(&mut block, 2, g);
        }
        let mut header = Vec::new();
        bytes(&mut header, 4, b"OsmSchema-V0.6");
        let mut out = Vec::new();
        for (kind, data) in [("OSMHeader", header), ("OSMData", block)] {
            let mut blob = Vec::new();
            bytes(&mut blob, 1, &data);
            int(&mut blob, 2, data.len() as u64);
            let mut h = Vec::new();
            bytes(&mut h, 1, kind.as_bytes());
            int(&mut h, 3, blob.len() as u64);
            out.extend_from_slice(&(h.len() as u32).to_be_bytes());
            out.extend_from_slice(&h);
            out.extend_from_slice(&blob);
        }
        out
    }

    /// The same without forbidden turns.
    pub fn without_rules(mut self) -> Self {
        self.relations.clear();
        self
    }

    pub fn build(&self) -> Built {
        self.build_on(None)
    }

    /// The map on a surface given in metres by metres; `NaN`: no data.
    pub fn build_on(&self, surface: Option<&dyn Fn(f64, f64) -> f64>) -> Built {
        let dir = tempfile::tempdir().expect("temp dir");
        let (pbf, out) = (dir.path().join("m.osm.pbf"), dir.path().join("graph.jgf"));
        std::fs::write(&pbf, self.pbf()).expect("write");
        let terrain = surface.map(|f| {
            let path = dir.path().join("terrain.jgf");
            self.terrain(&path, f);
            path
        });
        let stats = routing::build(
            &pbf,
            terrain.as_deref(),
            &out,
            r#"{"test":true}"#,
            &|_, _| {},
        )
        .expect("build");
        let router = Router::open(&out).expect("open");
        router.verify().expect("verify");
        Built {
            map: self.clone(),
            dir,
            router,
            stats,
        }
    }
}

pub struct Built {
    map: Map,
    pub dir: tempfile::TempDir,
    pub router: Router,
    pub stats: Stats,
}

impl Built {
    pub fn position(&self, x: f64, y: f64) -> [f64; 2] {
        self.map.position(x, y)
    }

    pub fn request(&self, profile: Profile, points: &[(f64, f64)]) -> RouteRequest {
        RouteRequest {
            profile,
            points: points.iter().map(|p| self.map.position(p.0, p.1)).collect(),
            alternatives: 0,
            lang: routing::Lang::En,
            avoid: Vec::new(),
            depart_bearing: None,
            vehicle: None,
            avoid_areas: Vec::new(),
            booths: Vec::new(),
        }
    }

    pub fn answer(&self, p: Profile, points: &[(f64, f64)]) -> Result<RouteResponse, RouteError> {
        self.router.route(&self.request(p, points))
    }

    pub fn route(&self, p: Profile, points: &[(f64, f64)]) -> Route {
        self.answer(p, points).expect("route").routes.remove(0)
    }

    /// Does the route pass within a metre of a point of the map?
    pub fn passes(&self, r: &Route, x: f64, y: f64) -> bool {
        let [lon, lat] = self.map.position(x, y);
        let d = 1e-5;
        r.geometry
            .iter()
            .any(|p| (p[0] - lon).abs() < d && (p[1] - lat).abs() < d)
    }
}

/// SplitMix64.
pub struct Random(pub u64);

impl Random {
    pub fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % n
    }
}

/// Any roads, turns and limits of trucks.
pub fn random_map(seed: u64) -> Map {
    generate(seed, true)
}

/// The maps of `tests/data`, as they were when trucks were not known.
pub fn old_map(seed: u64) -> Map {
    generate(seed, false)
}

fn generate(seed: u64, trucks: bool) -> Map {
    let mut r = Random(seed);
    let side = 4 + r.below(3) as i64;
    let mut m = Map::default();
    let id = |x: i64, y: i64| 1 + y * side + x;
    for y in 0..side {
        for x in 0..side {
            let tag = match r.below(14) {
                0 => "highway=traffic~signals",
                1 => "barrier=gate",
                2 => "barrier=bollard",
                4 if trucks => "barrier=height~restrictor maxheight=3.5",
                3 => "barrier=gate access=private",
                _ => "",
            };
            let (dx, dy) = (r.below(80) as f64, r.below(80) as f64);
            m.node(id(x, y), x as f64 * 200.0 + dx, y as f64 * 200.0 + dy, tag);
        }
    }
    let mut ways = Vec::new();
    for y in 0..side {
        for x in 0..side {
            for (u, v) in [(x + 1, y), (x, y + 1), (x + 1, y + 1)] {
                let diagonal = u != x && v != y;
                if u >= side || v >= side || r.below(10) < if diagonal { 7 } else { 2 } {
                    continue;
                }
                let class = ["residential", "primary", "service", "footway", "motorway"]
                    [[0, 0, 0, 1, 2, 3, 4][r.below(7) as usize]];
                let mut t = format!("highway={class}");
                let kinds = [
                    (4, " oneway=yes"),
                    (6, " surface=gravel"),
                    (7, " access=private"),
                    (9, " oneway:bicycle=no"),
                    (9, " maxheight=3.8"),
                    (9, " maxweight=8 maxlength=12"),
                    (12, " maxaxleload:forward=6"),
                    (12, " hgv:conditional=destination_@_(weight>7.5)"),
                    (12, " hgv:backward=no"),
                    (12, " hazmat=no"),
                    (12, " maxweight:conditional=none_@_destination maxweight=5"),
                ];
                for (chance, tag) in &kinds[..if trucks { kinds.len() } else { 4 }] {
                    if r.below(*chance) == 0 {
                        t.push_str(tag);
                    }
                }
                let w = 1000 + ways.len() as i64;
                m.way(w, &[id(x, y), id(u, v)], &t);
                ways.push((w, id(x, y), id(u, v)));
            }
        }
    }
    let kinds = [
        "no~left~turn",
        "no~right~turn",
        "no~entry",
        "only~straight~on",
        "no~u~turn",
    ];
    for i in 0..12 {
        let (a, b) = (
            ways[r.below(ways.len() as u64) as usize],
            ways[r.below(ways.len() as u64) as usize],
        );
        let kind = kinds[r.below(5) as usize];
        let t = format!("type=restriction restriction={kind}");
        // Through a node when the ways touch, otherwise through a way.
        let ends = |w: (i64, i64, i64)| [w.1, w.2];
        if let Some(v) = ends(a).into_iter().find(|v| ends(b).contains(v)) {
            m.relation(i, &[(1, a.0, "from"), (0, v, "via"), (1, b.0, "to")], &t);
        } else if let Some(c) = ways.iter().find(|c| {
            ends(**c).iter().any(|v| ends(a).contains(v))
                && ends(**c).iter().any(|v| ends(b).contains(v))
        }) {
            m.relation(i, &[(1, a.0, "from"), (1, c.0, "via"), (1, b.0, "to")], &t);
        }
    }
    m
}
