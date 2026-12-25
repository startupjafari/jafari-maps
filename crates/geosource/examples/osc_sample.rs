//! Makes a file of changes out of an extract, for trials and measurements:
//! `osc_sample <map.osm.pbf> <out.osc.gz> <seed> <every> <foreign>`
//!
//! Changes one of `every` objects of the extract (moves, new texts, other
//! nodes, deletions, and new objects that use old ones) and adds `foreign`
//! new objects all over the world. Nothing in it is a fact.

use geosource::pbf::{MemberKind, PbfFile, Tags, Want};
use std::io::Write;

struct Random(u64);

impl Random {
    fn below(&mut self, n: u64) -> u64 {
        let next = self.0.wrapping_mul(6_364_136_223_846_793_005);
        self.0 = next.wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n
    }
}

fn escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '<' => out += "&lt;",
            '&' => out += "&amp;",
            '"' => out += "&quot;",
            c if c < ' ' => out += &format!("&#{};", c as u32),
            c => out.push(c),
        }
    }
    out
}

fn texts(t: Tags) -> String {
    let tag = |(k, v): (&str, &str)| format!("<tag k=\"{}\" v=\"{}\"/>\n", escape(k), escape(v));
    t.iter().map(tag).collect()
}

/// As in the published files, whose attributes of the edit make a third.
fn open(kind: &str, id: i64, r: &mut Random) -> String {
    format!(
        "<{kind} id=\"{id}\" version=\"{}\" timestamp=\"2026-12-24T{:02}:{:02}:{:02}Z\" \
         uid=\"{}\" user=\"sample\" changeset=\"{}\"",
        2 + r.below(9),
        r.below(24),
        r.below(60),
        r.below(60),
        r.below(20_000_000),
        170_000_000 + r.below(5_000_000)
    )
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let [_, map, out, seed, every, foreign] = &args[..] else {
        return Err("osc_sample <map.osm.pbf> <out.osc.gz> <seed> <every> <foreign>".into());
    };
    let (mut r, every, foreign) = (
        Random(seed.parse()?),
        every.parse::<u64>()?,
        foreign.parse::<u64>()?,
    );
    let file = std::io::BufWriter::new(std::fs::File::create(out)?);
    let mut z = flate2::write::GzEncoder::new(file, flate2::Compression::default());
    writeln!(z, "<?xml version=\"1.0\"?>\n<osmChange version=\"0.6\">")?;
    let (mut nodes, mut ways) = (vec![1i64], vec![1i64]);
    let fresh = 20_000_000_000 + r.below(1 << 30) as i64 * 100;
    let mut new = 0;
    let mut failed = Ok(());
    PbfFile::open(map.as_ref())?.for_each_ordered(Want::ALL, |b| {
        let mut one = |z: &mut dyn Write| -> std::io::Result<()> {
            for n in &b.nodes {
                if r.below(every) > 0 {
                    continue;
                }
                nodes.push(n.id);
                let head = open("node", n.id, &mut r);
                // Most stay near, some leave.
                let far = if r.below(20) == 0 { 30_000_000 } else { 2_000 };
                let mut step = || r.below(2 * far) as i64 - far as i64;
                let lon = (i64::from(n.coord.lon) + step()).clamp(-1_800_000_000, 1_800_000_000);
                let lat = (i64::from(n.coord.lat) + step()).clamp(-900_000_000, 900_000_000);
                let at = format!(
                    "lat=\"{:.7}\" lon=\"{:.7}\"",
                    lat as f64 / 1e7,
                    lon as f64 / 1e7
                );
                let tags = texts(b.node_tags(n));
                match r.below(12) {
                    0 => writeln!(z, "<delete>{head} {at}/></delete>")?,
                    1 => {
                        new += 1;
                        nodes.push(fresh + new);
                        let head = open("node", fresh + new, &mut r);
                        writeln!(z, "<create>{head} {at}/></create>")?;
                    }
                    _ => writeln!(z, "<modify>{head} {at}>{tags}</node></modify>")?,
                }
            }
            for w in &b.ways {
                if r.below(every) > 0 {
                    continue;
                }
                ways.push(w.id);
                let mut refs = b.way_refs(w).to_vec();
                let at = r.below(refs.len() as u64 + 1) as usize;
                let other = nodes[r.below(nodes.len() as u64) as usize];
                match r.below(4) {
                    0 if at < refs.len() => drop(refs.remove(at)),
                    1 => refs.insert(at, other),
                    _ => {}
                }
                let refs: String = refs
                    .iter()
                    .map(|n| format!("<nd ref=\"{n}\"/>\n"))
                    .collect();
                let tags = texts(b.way_tags(w));
                let head = open("way", w.id, &mut r);
                match r.below(12) {
                    0 => writeln!(z, "<delete>{head}/></delete>")?,
                    1 => {
                        new += 1;
                        ways.push(fresh + new);
                        let head = open("way", fresh + new, &mut r);
                        writeln!(z, "<create>{head}>{refs}{tags}</way></create>")?;
                    }
                    2 => writeln!(
                        z,
                        "<modify>{head}>{refs}<tag k=\"note\" v=\"sample\"/></way></modify>"
                    )?,
                    _ => writeln!(z, "<modify>{head}>{refs}{tags}</way></modify>")?,
                }
            }
            for x in &b.relations {
                if r.below(every.div_ceil(4)) > 0 {
                    continue;
                }
                let head = open("relation", x.id, &mut r);
                let mut members = String::new();
                for m in b.members(x).iter().filter(|_| r.below(9) > 0) {
                    let kind = match m.kind {
                        MemberKind::Node => "node",
                        MemberKind::Way => "way",
                        MemberKind::Relation => "relation",
                    };
                    let role = escape(b.role(m));
                    members += &format!(
                        "<member type=\"{kind}\" ref=\"{}\" role=\"{role}\"/>\n",
                        m.id
                    );
                }
                let way = ways[r.below(ways.len() as u64) as usize];
                members += &format!("<member type=\"way\" ref=\"{way}\" role=\"\"/>\n");
                let tags = texts(b.relation_tags(x));
                match r.below(12) {
                    0 => writeln!(z, "<delete>{head}/></delete>")?,
                    _ => writeln!(z, "<modify>{head}>{members}{tags}</relation></modify>")?,
                }
            }
            Ok(())
        };
        if failed.is_ok() {
            failed = one(&mut z);
        }
        Ok(())
    })?;
    failed?;
    let first = fresh + 200_000_000;
    writeln!(z, "<create>")?;
    for n in 0..foreign {
        let id = first + n as i64;
        if n % 7 == 6 {
            let head = open("way", id, &mut r);
            let refs: String = (1..=n.min(8))
                .map(|i| format!("<nd ref=\"{}\"/>\n", id - i as i64))
                .collect();
            writeln!(z, "{head}>{refs}<tag k=\"building\" v=\"yes\"/></way>")?;
        } else {
            let head = open("node", id, &mut r);
            let (lat, lon) = (
                r.below(1_600_000_000) as f64 / 1e7 - 80.0,
                r.below(3_600_000_000) as f64 / 1e7 - 180.0,
            );
            writeln!(z, "{head} lat=\"{lat:.7}\" lon=\"{lon:.7}\"/>")?;
        }
    }
    writeln!(z, "</create>\n</osmChange>")?;
    z.finish()?.flush()?;
    Ok(())
}
