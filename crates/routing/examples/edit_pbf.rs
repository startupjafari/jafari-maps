//! Copies of a map for measurements; the result is ARTIFICIAL and is not map data.
//!
//! `cargo run --release -p routing --example edit_pbf -- edit IN.osm.pbf OUT.osm.pbf W,S,E,N ROADS`
//! changes about that many roads inside the box: a quarter each gets another
//! speed limit, disappears, bends through a new point, gets a new street from
//! its end to the end of another chosen one.
//!
//! `... -- clip IN.osm.pbf OUT.osm.pbf W,S,E,N` keeps what is inside the box.
use geosource::pbf::{Block, MemberKind, PbfFile, Tags, Want};
use std::collections::{HashMap, HashSet};
use std::io::Write;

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

fn int(out: &mut Vec<u8>, field: u64, v: u64) {
    varint(out, field << 3);
    varint(out, v);
}

fn bytes(out: &mut Vec<u8>, field: u64, v: &[u8]) {
    varint(out, field << 3 | 2);
    varint(out, v.len() as u64);
    out.extend_from_slice(v);
}

type TagList = Vec<(String, String)>;

fn own(t: Tags) -> TagList {
    t.iter().map(|(k, v)| (k.into(), v.into())).collect()
}

/// One block of the output.
struct Writer {
    known: HashMap<String, u64>,
    table: Vec<u8>,
    groups: [Vec<u8>; 3],
}

impl Default for Writer {
    fn default() -> Self {
        let mut table = Vec::new();
        bytes(&mut table, 1, b"");
        Self {
            known: HashMap::from([(String::new(), 0)]),
            table,
            groups: Default::default(),
        }
    }
}

impl Writer {
    fn text(&mut self, s: &str) -> u64 {
        if let Some(i) = self.known.get(s) {
            return *i;
        }
        let i = self.known.len() as u64;
        self.known.insert(s.to_owned(), i);
        bytes(&mut self.table, 1, s.as_bytes());
        i
    }

    fn tags(&mut self, m: &mut Vec<u8>, tags: &TagList) {
        let (mut k, mut v) = (Vec::new(), Vec::new());
        for t in tags {
            varint(&mut k, self.text(&t.0));
            varint(&mut v, self.text(&t.1));
        }
        bytes(m, 2, &k);
        bytes(m, 3, &v);
    }

    fn node(&mut self, id: i64, lon: i32, lat: i32, tags: &TagList) {
        let mut m = Vec::new();
        int(&mut m, 1, zigzag(id));
        self.tags(&mut m, tags);
        int(&mut m, 8, zigzag(lat.into()));
        int(&mut m, 9, zigzag(lon.into()));
        bytes(&mut self.groups[0], 1, &m);
    }

    fn way(&mut self, id: i64, refs: &[i64], tags: &TagList) {
        let mut m = Vec::new();
        int(&mut m, 1, id as u64);
        self.tags(&mut m, tags);
        let (mut r, mut last) = (Vec::new(), 0);
        for v in refs {
            varint(&mut r, zigzag(v - last));
            last = *v;
        }
        bytes(&mut m, 8, &r);
        bytes(&mut self.groups[1], 3, &m);
    }

    fn relations(&mut self, b: &Block) {
        for r in &b.relations {
            let mut m = Vec::new();
            int(&mut m, 1, r.id as u64);
            self.tags(&mut m, &own(b.relation_tags(r)));
            let (mut roles, mut ids, mut kinds, mut last) = (vec![], vec![], vec![], 0);
            for x in b.members(r) {
                varint(&mut roles, self.text(b.role(x)));
                varint(&mut ids, zigzag(x.id - last));
                last = x.id;
                kinds.push(match x.kind {
                    MemberKind::Node => 0,
                    MemberKind::Way => 1,
                    MemberKind::Relation => 2,
                });
            }
            bytes(&mut m, 8, &roles);
            bytes(&mut m, 9, &ids);
            bytes(&mut m, 10, &kinds);
            bytes(&mut self.groups[2], 4, &m);
        }
    }

    fn finish(self, out: &mut impl Write) -> std::io::Result<()> {
        if self.groups.iter().all(Vec::is_empty) {
            return Ok(());
        }
        let mut block = Vec::new();
        bytes(&mut block, 1, &self.table);
        for g in self.groups.iter().filter(|g| !g.is_empty()) {
            bytes(&mut block, 2, g);
        }
        blob(out, "OSMData", &block)
    }
}

fn blob(out: &mut impl Write, kind: &str, raw: &[u8]) -> std::io::Result<()> {
    let mut b = Vec::new();
    bytes(&mut b, 1, raw);
    int(&mut b, 2, raw.len() as u64);
    let mut h = Vec::new();
    bytes(&mut h, 1, kind.as_bytes());
    int(&mut h, 3, b.len() as u64);
    out.write_all(&(h.len() as u32).to_be_bytes())?;
    out.write_all(&h)?;
    out.write_all(&b)
}

/// Stable noise: the same roads are chosen every time.
fn mix(v: i64) -> u64 {
    let z = (v as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    (z ^ (z >> 31)).wrapping_mul(0x94d0_49bb_1331_11eb) >> 16
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [mode, from, to, bbox, rest @ ..] = &args[..] else {
        anyhow::bail!("usage: edit_pbf edit|clip IN OUT W,S,E,N [ROADS]");
    };
    let sides: Vec<f64> = bbox.split(',').map(str::parse).collect::<Result<_, _>>()?;
    let [w, s, e, n] = sides[..] else {
        anyhow::bail!("four numbers are needed");
    };
    let inside = |lon: i32, lat: i32| {
        let (x, y) = (f64::from(lon) / 1e7, f64::from(lat) / 1e7);
        (w..e).contains(&x) && (s..n).contains(&y)
    };
    let pbf = PbfFile::open(from.as_ref())?;
    let mut near: HashMap<i64, (i32, i32)> = HashMap::new();
    let mut last_id = 0;
    pbf.for_each_ordered(Want::NODES, |b| {
        for p in &b.nodes {
            last_id = last_id.max(p.id);
            if inside(p.coord.lon, p.coord.lat) {
                near.insert(p.id, (p.coord.lon, p.coord.lat));
            }
        }
        Ok(())
    })?;
    let mut out = std::io::BufWriter::new(std::fs::File::create(to)?);
    let mut header = Vec::new();
    bytes(&mut header, 4, b"OsmSchema-V0.6");
    bytes(&mut header, 16, b"ARTIFICIAL test copy, not map data");
    blob(&mut out, "OSMHeader", &header)?;

    // Which roads to change.
    let mut chosen: Vec<(u64, i64, Vec<i64>)> = Vec::new();
    if mode == "edit" {
        let count: usize = rest.first().map_or(Ok(400), |v| v.parse())?;
        pbf.for_each_ordered(Want::WAYS, |b| {
            for way in &b.ways {
                let road = b.way_tags(way).get("highway").is_some();
                let refs = b.way_refs(way);
                if road && refs.len() > 1 && refs.iter().all(|r| near.contains_key(r)) {
                    chosen.push((mix(way.id), way.id, refs.to_vec()));
                }
            }
            Ok(())
        })?;
        chosen.sort_unstable();
        println!("{} roads in the box", chosen.len());
        chosen.truncate(count);
        println!("{} of them are changed", chosen.len());
    }
    let what: HashMap<i64, usize> = (chosen.iter().enumerate())
        .map(|(i, (_, id, _))| (*id, i))
        .collect();
    let touched: HashSet<i64> = what.keys().copied().collect();
    let mut more = Writer::default();
    let mut new_node = |a: &mut Writer, lon, lat| {
        last_id += 1;
        a.node(last_id, lon, lat, &Vec::new());
        last_id
    };
    for i in 0..pbf.block_count() {
        let b = pbf.block(i, Want::ALL)?;
        let mut o = Writer::default();
        for p in &b.nodes {
            if mode == "edit" || near.contains_key(&p.id) {
                o.node(p.id, p.coord.lon, p.coord.lat, &own(b.node_tags(p)));
            }
        }
        for way in &b.ways {
            let mut refs = b.way_refs(way).to_vec();
            if mode != "edit" && !refs.iter().any(|r| near.contains_key(r)) {
                continue;
            }
            let mut tags = own(b.way_tags(way));
            if touched.contains(&way.id) {
                let i = what[&way.id];
                match i % 4 {
                    0 => {
                        let old = tags.iter().any(|t| t.0 == "maxspeed" && t.1 == "40");
                        tags.retain(|t| t.0 != "maxspeed");
                        tags.push(("maxspeed".into(), if old { "60" } else { "40" }.into()));
                    }
                    1 => continue,
                    2 => {
                        let at = refs.len() / 2;
                        let (p, q) = (near[&refs[at - 1]], near[&refs[at]]);
                        let half = |a: i32, b: i32| ((i64::from(a) + i64::from(b)) / 2) as i32;
                        let v = new_node(&mut more, half(p.0, q.0) + 900, half(p.1, q.1) + 500);
                        refs.insert(at, v);
                    }
                    _ => {
                        let (a, z) = (refs[0], chosen[(i + 1) % chosen.len()].2[0]);
                        let (p, q) = (near[&a], near[&z]);
                        let v = new_node(&mut more, p.0, q.1);
                        let street: TagList = vec![
                            ("highway".into(), "residential".into()),
                            ("name".into(), format!("Test {i}")),
                        ];
                        more.way(1 << 50 | i as i64, &[a, v, z], &street);
                    }
                }
            }
            o.way(way.id, &refs, &tags);
        }
        o.relations(&b);
        o.finish(&mut out)?;
    }
    more.finish(&mut out)?;
    out.flush()?;
    Ok(())
}
