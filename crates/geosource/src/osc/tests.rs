use super::*;
use crate::pbf::{BlockWriter, Header, PbfFile, Tags, Want, header};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};

fn pack(xml: &str) -> Vec<u8> {
    let mut z = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    z.write_all(xml.as_bytes()).unwrap();
    z.finish().unwrap()
}

fn list(packed: &[u8], limits: &Limits) -> Result<Vec<Change>> {
    let mut out = Vec::new();
    read(packed, limits, |c| {
        out.push(c);
        Ok(())
    })?;
    Ok(out)
}

const SAMPLE: &str = r#"<?xml version='1.0' encoding='UTF-8'?>
<osmChange version="0.6" generator="x">
  <create>
    <node id="7" version="1" user="a&quot;b" lat="43.2389490" lon="-7.6945465e1">
      <tag k="name" v="Алматы &amp; &#1040;&#10;x"/>
    </node>
  </create>
  <modify>
    <way id="8" version="3"><nd ref="7"/><nd ref="9"/><tag k="a" v=""/></way>
    <relation id="5" version="2"><member type="way" ref="8" role="outer"/>
      <member type="relation" ref="6" role=""/></relation>
  </modify>
  <delete><node id="9" version="4" lat="1" lon="2"/><way id="10" version="2"/></delete>
</osmChange>
"#;

#[test]
fn every_kind_of_change_is_read() {
    let all = list(&pack(SAMPLE), &Limits::default()).unwrap();
    assert_eq!(all.len(), 5);
    let brief: Vec<_> = all.iter().map(|c| (c.id, c.version, c.deleted)).collect();
    let want = [
        (7, 1, false),
        (8, 3, false),
        (5, 2, false),
        (9, 4, true),
        (10, 2, true),
    ];
    assert_eq!(brief, want);
    assert_eq!(all[0].coord, Coord::new(-769_454_650, 432_389_490));
    let name = ("name".to_owned(), "Алматы & А\nx".to_owned());
    assert_eq!(all[0].tags, [name]);
    assert_eq!(all[1].refs, [7, 9]);
    assert_eq!(
        all[2].members,
        [
            (MemberKind::Way, 8, "outer".to_owned()),
            (MemberKind::Relation, 6, String::new())
        ]
    );
}

#[test]
fn what_is_not_a_change_file_is_refused() {
    let ok = Limits::default();
    let one = |inner: &str| pack(&format!("<osmChange><modify>{inner}</modify></osmChange>"));
    assert!(list(&one(""), &ok).unwrap().is_empty());
    assert!(list(&pack("<osmChange/>"), &ok).unwrap().is_empty());
    for bad in [
        r#"<node id="1" lat="91" lon="0"/>"#,
        r#"<node id="1" lat="NaN" lon="0"/>"#,
        r#"<node id="1" lat="inf" lon="0"/>"#,
        r#"<node id="1"/>"#,
        r#"<node id="0" lat="1" lon="0"/>"#,
        r#"<node id="-5" lat="1" lon="0"/>"#,
        r#"<node id="99999999999999999999" lat="1" lon="0"/>"#,
        r#"<way id="1"><member type="way" ref="2" role=""/></way>"#,
        r#"<relation id="1"><member type="house" ref="2" role=""/></relation>"#,
        r#"<way id="1"><nd/></way>"#,
        r#"<way id="1"><nd ref="1"><nd ref="1"/></nd></way>"#,
        r#"<way id="1"><tag k="a" v="&lol;"/></way>"#,
        "<area id=\"1\"/>",
        "<way id=\"1\">text</way>",
        "<way id=\"1\">",
    ] {
        assert!(list(&one(bad), &ok).is_err(), "{bad}");
    }
    for bad in [
        "",
        "<html></html>",
        "<osmChange>",
        "<osmChange version=\"0.7\"></osmChange>",
        "<osmChange></osmChange><osmChange></osmChange>",
        "<!DOCTYPE x [<!ENTITY a \"aaaa\">]><osmChange></osmChange>",
        "<osmChange><node id=\"1\" lat=\"1\" lon=\"1\"/></osmChange>",
    ] {
        assert!(list(&pack(bad), &ok).is_err(), "{bad}");
    }
}

#[test]
fn damage_is_an_error_not_a_panic() {
    let (ok, data) = (Limits::default(), pack(SAMPLE));
    let whole = list(&data, &ok).unwrap();
    for cut in 0..data.len() {
        assert!(list(&data[..cut], &ok).is_err(), "{cut}");
    }
    for i in 10..data.len() {
        let mut bad = data.clone();
        bad[i] ^= 0x15;
        // Some bits mean nothing; the checksum finds the others.
        assert!(list(&bad, &ok).map_or(true, |l| l == whole), "{i}");
    }
    for i in 0..SAMPLE.len() {
        let mut bad = SAMPLE.as_bytes().to_vec();
        bad[i] = b'<';
        let _ = list(&pack(&String::from_utf8_lossy(&bad)), &ok);
        // The end is there or the file is refused.
        if SAMPLE.is_char_boundary(i) && i < SAMPLE.len() - 1 {
            assert!(list(&pack(&SAMPLE[..i]), &ok).is_err(), "{i}");
        }
    }
}

#[test]
fn small_files_cannot_become_large() {
    let is_large = |r: Result<Vec<Change>>| matches!(r, Err(TooLarge(_)));
    let small = Limits {
        unpacked: 1 << 20,
        objects: 100,
    };
    let around = |s: &str| pack(&format!("<osmChange><modify>{s}</modify></osmChange>"));
    let spaces = around(
        &"<way id=\"1\"/> "
            .repeat(80)
            .replace(' ', &" ".repeat(9000)),
    );
    assert!(spaces.len() < 20_000, "{}", spaces.len());
    assert!(is_large(list(&spaces, &small)));
    assert!(is_large(list(
        &around(&"<way id=\"1\"/>".repeat(101)),
        &small
    )));
    let ok = Limits::default();
    let long = "x".repeat(MAX_PIECE + 1);
    for one in [
        format!("<way id=\"1\"><tag k=\"a\" v=\"{long}\"/></way>"),
        format!("<!--{long}{long}-->"),
        format!(
            "<way id=\"1\">{}</way>",
            "<nd ref=\"1\"/>".repeat(MAX_REFS + 1)
        ),
        format!(
            "<way id=\"1\">{}</way>",
            format!("<tag k=\"a\" v=\"{}\"/>", "y".repeat(100_000)).repeat(12)
        ),
    ] {
        assert!(is_large(list(&around(&one), &ok)), "{}", &one[..40]);
    }
    // Exactly the limit is fine.
    let len = "<osmChange></osmChange>".len() as u64;
    for (unpacked, fine) in [(len, true), (len - 1, false)] {
        let l = Limits { unpacked, ..ok };
        assert_eq!(list(&pack("<osmChange></osmChange>"), &l).is_ok(), fine);
    }
}

#[test]
fn numbers_and_times_of_files() {
    let text = "#Fri Dec 25 00:18:18 UTC 2026\nsequenceNumber=5217\n\
                timestamp=2026-12-25T00\\:00\\:00Z\n";
    let s = State::parse(text).unwrap();
    assert_eq!((s.sequence, s.timestamp), (5217, 1_798_156_800));
    assert_eq!(day(s.timestamp), "261225");
    assert_eq!(day(s.timestamp - 1), "261224");
    assert_eq!(day(951_782_400), "000229");
    assert_eq!(place(5217).unwrap(), "000/005/217");
    assert_eq!(place(7_430_001).unwrap(), "007/430/001");
    assert_eq!((place(-1), place(1_000_000_000)), (None, None));
    for bad in [
        "",
        "sequenceNumber=5\n",
        "sequenceNumber=-5\ntimestamp=2026-12-25T00:00:00Z",
        "sequenceNumber=5\ntimestamp=2026-13-25T00:00:00Z",
        "sequenceNumber=5\ntimestamp=2026-12-25 00:00:00",
        "sequenceNumber=5\ntimestamp=2026-12-25T00:00:00Я",
    ] {
        assert_eq!(State::parse(bad), None, "{bad}");
    }
}

// ------------------------------------------------- a slow and simple way --

type Texts = Vec<(String, String)>;

/// Any objects of OpenStreetMap, whole.
#[derive(Clone, Default, PartialEq, Debug)]
struct World {
    nodes: BTreeMap<i64, (Coord, Texts)>,
    ways: BTreeMap<i64, (Vec<i64>, Texts)>,
    relations: BTreeMap<i64, (Vec<(MemberKind, i64, String)>, Texts)>,
}

impl World {
    fn put(&mut self, c: &Change) {
        match c.kind {
            MemberKind::Node => drop(self.nodes.remove(&c.id)),
            MemberKind::Way => drop(self.ways.remove(&c.id)),
            MemberKind::Relation => drop(self.relations.remove(&c.id)),
        }
        if c.deleted {
            return;
        }
        let t = c.tags.clone();
        match c.kind {
            MemberKind::Node => drop(self.nodes.insert(c.id, (c.coord, t))),
            MemberKind::Way => drop(self.ways.insert(c.id, (c.refs.clone(), t))),
            MemberKind::Relation => drop(self.relations.insert(c.id, (c.members.clone(), t))),
        }
    }

    /// The rule of an extract, word for word.
    fn extract(&self, is_inside: &dyn Fn(Coord) -> bool) -> Self {
        let inside: BTreeSet<i64> = (self.nodes.iter())
            .filter(|(_, n)| is_inside(n.0))
            .map(|(id, _)| *id)
            .collect();
        let core: BTreeSet<i64> = (self.ways.iter())
            .filter(|(_, w)| w.0.iter().any(|r| inside.contains(r)))
            .map(|(id, _)| *id)
            .collect();
        let mut ways = core.clone();
        for (members, tags) in self.relations.values() {
            let has = |k: &str, v: &str| tags.contains(&(k.into(), v.into()));
            let own = |m: &&(MemberKind, i64, String)| m.0 == MemberKind::Way;
            if has("type", "multipolygon")
                && !has("place", "ocean")
                && !has("place", "continent")
                && members.iter().filter(own).any(|m| core.contains(&m.1))
            {
                ways.extend(members.iter().filter(own).map(|m| m.1));
            }
        }
        let mut relations = BTreeSet::new();
        loop {
            let before = relations.len();
            for (id, (members, _)) in &self.relations {
                let here = |m: &(MemberKind, i64, String)| match m.0 {
                    MemberKind::Node => inside.contains(&m.1),
                    MemberKind::Way => core.contains(&m.1),
                    MemberKind::Relation => {
                        self.relations.contains_key(&m.1) && relations.contains(&m.1)
                    }
                };
                if members.iter().any(here) {
                    relations.insert(*id);
                }
            }
            if relations.len() == before {
                break;
            }
        }
        let mut nodes = inside;
        for id in &ways {
            nodes.extend(self.ways.get(id).into_iter().flat_map(|w| &w.0));
        }
        fn only<T: Clone>(all: &BTreeMap<i64, T>, ids: &BTreeSet<i64>) -> BTreeMap<i64, T> {
            let of = |id: &i64| Some((*id, all.get(id)?.clone()));
            ids.iter().filter_map(of).collect()
        }
        Self {
            nodes: only(&self.nodes, &nodes),
            ways: only(&self.ways, &ways),
            relations: only(&self.relations, &relations),
        }
    }

    fn write(&self, path: &Path, head: &Header) {
        let mut out = header(head).unwrap();
        fn pairs(t: &Texts) -> impl Iterator<Item = (&str, &str)> {
            t.iter().map(|(k, v)| (&**k, &**v))
        }
        // Blocks of another size than those of the program.
        let mut w = BlockWriter::default();
        for (n, (id, (c, t))) in self.nodes.iter().enumerate() {
            w.node(*id, *c, pairs(t));
            if n % 7 == 6 {
                out.extend(std::mem::take(&mut w).finish().unwrap());
            }
        }
        out.extend(std::mem::take(&mut w).finish().unwrap());
        for (id, (refs, t)) in &self.ways {
            w.way(*id, refs, pairs(t));
        }
        out.extend(std::mem::take(&mut w).finish().unwrap());
        for (id, (members, t)) in &self.relations {
            let members = members.iter().map(|m| (m.0, m.1, &*m.2));
            w.relation(*id, members, pairs(t));
        }
        out.extend(w.finish().unwrap());
        std::fs::write(path, out).unwrap();
    }

    fn read(path: &Path) -> Self {
        let (f, mut out) = (PbfFile::open(path).unwrap(), Self::default());
        let own = |t: Tags| -> Texts { t.iter().map(|(k, v)| (k.into(), v.into())).collect() };
        f.for_each_ordered(Want::ALL, |b| {
            for n in &b.nodes {
                let old = out.nodes.insert(n.id, (n.coord, own(b.node_tags(n))));
                assert!(old.is_none());
            }
            for w in &b.ways {
                let new = (b.way_refs(w).to_vec(), own(b.way_tags(w)));
                assert!(out.ways.insert(w.id, new).is_none());
            }
            for r in &b.relations {
                let members = b.members(r).iter();
                let members = members.map(|m| (m.kind, m.id, b.role(m).into())).collect();
                let new = (members, own(b.relation_tags(r)));
                assert!(out.relations.insert(r.id, new).is_none());
            }
            Ok(())
        })
        .unwrap();
        out
    }
}

/// The region: a square of ten degrees.
fn is_inside(c: Coord) -> bool {
    (0..100_000_000).contains(&c.lon) && (0..100_000_000).contains(&c.lat)
}

struct Random(u64);

impl Random {
    fn below(&mut self, n: u64) -> u64 {
        let next = self.0.wrapping_mul(6_364_136_223_846_793_005);
        self.0 = next.wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n
    }

    fn id(&mut self, of: u64) -> i64 {
        1 + self.below(of) as i64
    }
}

const NODE_IDS: u64 = 120;
const WAY_IDS: u64 = 50;
const RELATION_IDS: u64 = 24;

fn change(r: &mut Random, kind: MemberKind, id: i64) -> Change {
    let mut c = Change {
        kind,
        id,
        version: 0,
        deleted: false,
        coord: Coord::new(0, 0),
        tags: Vec::new(),
        refs: Vec::new(),
        members: Vec::new(),
    };
    if r.below(3) == 0 {
        c.tags
            .push(("name".into(), format!("<&\"'> {}", r.below(9))));
    }
    match kind {
        MemberKind::Node => {
            let mut at = || r.below(250_000_000) as i32 - 80_000_000;
            c.coord = Coord::new(at(), at());
        }
        MemberKind::Way => {
            // Most are short, so that many have no node inside.
            for _ in 0..r.below(4) {
                c.refs.push(r.id(NODE_IDS));
            }
        }
        MemberKind::Relation => {
            match r.below(5) {
                0..=2 => c.tags.push(("type".into(), "multipolygon".into())),
                3 => c.tags.push(("type".into(), "route".into())),
                _ => {}
            }
            if r.below(8) == 0 {
                c.tags.push(("place".into(), "ocean".into()));
            }
            for _ in 0..r.below(4) {
                let (kind, id) = match r.below(8) {
                    0 => (MemberKind::Node, r.id(NODE_IDS)),
                    1 | 2 => (MemberKind::Relation, r.id(RELATION_IDS)),
                    _ => (MemberKind::Way, r.id(WAY_IDS)),
                };
                c.members
                    .push((kind, id, ["", "outer"][r.below(2) as usize].into()));
            }
        }
    }
    c
}

const KINDS: [(MemberKind, u64); 3] = [
    (MemberKind::Node, NODE_IDS),
    (MemberKind::Way, WAY_IDS),
    (MemberKind::Relation, RELATION_IDS),
];

fn xml(list: &[Change]) -> String {
    let escape = |s: &str| quick_xml::escape::escape(s).into_owned();
    let mut out = String::from("<osmChange version=\"0.6\">\n");
    for c in list {
        let (action, kind) = (
            if c.deleted { "delete" } else { "modify" },
            match c.kind {
                MemberKind::Node => "node",
                MemberKind::Way => "way",
                MemberKind::Relation => "relation",
            },
        );
        let (id, version) = (c.id, c.version);
        out += &format!("<{action}><{kind} id=\"{id}\" version=\"{version}\"");
        if c.kind == MemberKind::Node && !c.deleted {
            let (lat, lon) = (c.coord.lat_deg(), c.coord.lon_deg());
            out += &format!(" lat=\"{lat:.7}\" lon=\"{lon:.7}\"");
        }
        out += ">";
        for r in &c.refs {
            out += &format!("<nd ref=\"{r}\"/>");
        }
        for (k, id, role) in &c.members {
            let k = ["node", "way", "relation"][*k as usize];
            out += &format!("<member type=\"{k}\" ref=\"{id}\" role=\"{role}\"/>");
        }
        for (k, v) in &c.tags {
            out += &format!("<tag k=\"{k}\" v=\"{}\"/>", escape(v));
        }
        out += &format!("</{kind}></{action}>\n");
    }
    out + "</osmChange>\n"
}

struct Case {
    dir: tempfile::TempDir,
    head: Header,
}

impl Case {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
            head: Header {
                replication_timestamp: Some(1_798_156_800),
                replication_sequence: Some(5217),
                ..Header::default()
            },
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn file(&self, name: &str, xml: &str) -> PathBuf {
        let path = self.path(name);
        std::fs::write(&path, pack(xml)).unwrap();
        path
    }

    fn apply(&self, base: &str, changes: &[PathBuf], out: &str) -> Result<Applied> {
        apply(&Apply {
            base: &self.path(base),
            changes,
            out: &self.path(out),
            work: self.dir.path(),
            header: &self.head,
            inside: &is_inside,
            limits: Limits::default(),
            progress: &|_, _| {},
        })
    }
}

#[test]
fn the_new_extract_is_what_the_rule_says() {
    let (mut gaps, mut entered, mut left) = (0, 0, 0);
    for seed in 0..150 {
        let (case, mut r) = (Case::new(), Random(seed));
        let mut planet = World::default();
        let mut versions: BTreeMap<(usize, i64), u32> = BTreeMap::new();
        for (k, (kind, ids)) in KINDS.into_iter().enumerate() {
            for id in 1..=ids as i64 {
                if r.below(5) > 0 {
                    planet.put(&change(&mut r, kind, id));
                    versions.insert((k, id), 1);
                }
            }
        }
        let old = planet.extract(&is_inside);
        old.write(&case.path("old.pbf"), &case.head);
        // All that is known here: the extract and the changes of the world.
        let mut known = old.clone();
        let mut files = Vec::new();
        for day in 0..1 + r.below(3) {
            let mut list = Vec::new();
            for _ in 0..r.below(60) {
                let k = [0, 0, 1, 1, 2][r.below(5) as usize];
                let id = r.id(KINDS[k].1);
                let v = versions.entry((k, id)).or_default();
                *v += 1;
                let mut c = change(&mut r, KINDS[k].0, id);
                c.version = *v;
                if r.below(4) == 0 {
                    c.deleted = true;
                    (c.tags, c.refs, c.members) = Default::default();
                    c.coord = Coord::new(0, 0);
                }
                planet.put(&c);
                known.put(&c);
                list.push(c);
            }
            // The order in a file says nothing: versions do.
            for i in (1..list.len()).rev() {
                list.swap(i, r.below(i as u64 + 1) as usize);
            }
            files.push(case.file(&format!("{day}.osc.gz"), &xml(&list)));
        }
        let done = case.apply("old.pbf", &files, "new.pbf").unwrap();
        let new = World::read(&case.path("new.pbf"));
        assert_eq!(new, known.extract(&is_inside), "seed {seed}");

        // Against the extract of the new planet nothing is wrong and nothing
        // too much; what is missing was never told to us.
        let truth = planet.extract(&is_inside);
        let missing = |id: &i64| !known.nodes.contains_key(id);
        assert!(
            new.nodes
                .iter()
                .all(|(id, n)| truth.nodes.get(id) == Some(n))
        );
        assert!(new.ways.iter().all(|(id, w)| truth.ways.get(id) == Some(w)));
        assert!((new.relations.iter()).all(|(id, x)| truth.relations.get(id) == Some(x)));
        if new == truth {
            assert_eq!(new.nodes.len() as u64, done.nodes.after);
        } else {
            gaps += 1;
        }
        entered += (new.ways.keys())
            .filter(|id| !old.ways.contains_key(id))
            .count();
        left += (old.ways.keys())
            .filter(|id| !new.ways.contains_key(id) && planet.ways.contains_key(id))
            .count();
        let refs = new.ways.values().flat_map(|w| &w.0);
        let unknown: BTreeSet<_> = refs.filter(|id| missing(id)).collect();
        assert_eq!(done.nodes_missing, unknown.len() as u64);
        assert_eq!(done.ways.before, old.ways.len() as u64);

        // Once more changes nothing, to the byte.
        case.apply("new.pbf", &files, "again.pbf").unwrap();
        case.apply("again.pbf", &[], "none.pbf").unwrap();
        let bytes = |n: &str| std::fs::read(case.path(n)).unwrap();
        assert_eq!(bytes("new.pbf").len() as u64, done.bytes);
        assert!(bytes("new.pbf") == bytes("again.pbf"), "seed {seed}");
        assert!(bytes("new.pbf") == bytes("none.pbf"));
        let f = PbfFile::open(&case.path("new.pbf")).unwrap();
        assert_eq!(f.header.replication_sequence, Some(5217));
        assert_eq!(f.header.replication_timestamp, Some(1_798_156_800));
    }
    assert!(
        gaps < 150 && entered > 100 && left > 100,
        "{gaps} {entered} {left}"
    );
}

#[test]
fn a_failure_leaves_nothing_behind() {
    let (case, mut r) = (Case::new(), Random(3));
    let mut planet = World::default();
    (1..60).for_each(|id| planet.put(&change(&mut r, MemberKind::Node, id)));
    planet
        .extract(&is_inside)
        .write(&case.path("old.pbf"), &case.head);
    let good = case.file("1.osc.gz", &xml(&[change(&mut r, MemberKind::Node, 5)]));
    let full = std::fs::read(&good).unwrap();
    std::fs::write(case.path("2.osc.gz"), &full[..full.len() - 9]).unwrap();
    let files = [good.clone(), case.path("2.osc.gz")];
    assert!(case.apply("old.pbf", &files, "new.pbf").is_err());
    let mut raw = std::fs::read(case.path("old.pbf")).unwrap();
    let n = raw.len();
    raw[n - 20] ^= 1;
    std::fs::write(case.path("bad.pbf"), raw).unwrap();
    assert!(case.apply("bad.pbf", &[good], "new.pbf").is_err());
    let left: Vec<_> = std::fs::read_dir(case.dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.starts_with("new"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

/// The same with a real extract. `JMAPS_TEST_REGION` is its region,
/// `JMAPS_TEST_PBF` the file, `JMAPS_TEST_OSC` its changes with spaces between
/// them; what the simple way makes is left in `JMAPS_TEST_OUT`.
#[test]
#[ignore = "needs an extract"]
fn a_real_extract_too() {
    let var = |n: &str| std::env::var(n).unwrap();
    let region = var("JMAPS_TEST_REGION");
    let outline = crate::outlines::limits(&region);
    assert!(!outline.is_empty());
    // Counts the sides that a ray to the east crosses.
    let crosses = |c: Coord, ring: &[Coord]| {
        let sides = ring.iter().zip(ring.iter().cycle().skip(1));
        sides.fold(false, |odd, (a, b)| {
            let (y0, y1, y) = (f64::from(a.lat), f64::from(b.lat), f64::from(c.lat));
            let x = f64::from(a.lon) + (y - y0) / (y1 - y0) * (f64::from(b.lon) - f64::from(a.lon));
            odd ^ ((y0 > y) != (y1 > y) && f64::from(c.lon) < x)
        })
    };
    let inside = |c: Coord| {
        let on =
            |p: &geocore::Polygon| crosses(c, &p.outer) && !p.holes.iter().any(|h| crosses(c, h));
        outline.iter().any(on)
    };
    let base = PathBuf::from(var("JMAPS_TEST_PBF"));
    let osc = var("JMAPS_TEST_OSC");
    let changes: Vec<PathBuf> = osc.split_whitespace().map(PathBuf::from).collect();
    let case = Case::new();
    let run = |base: &Path, out: &str| {
        apply(&Apply {
            base,
            changes: &changes,
            out: &case.path(out),
            work: case.dir.path(),
            header: &case.head,
            inside: &inside,
            limits: Limits::default(),
            progress: &|_, _| {},
        })
        .unwrap()
    };
    let done = run(&base, "new.pbf");
    println!("{done:#?}");
    let mut known = World::read(&base);
    for path in &changes {
        // The last state of every object, whatever the order.
        let mut last: BTreeMap<(u8, i64), Change> = BTreeMap::new();
        read(
            std::fs::File::open(path).unwrap(),
            &Limits::default(),
            |c| {
                let key = (c.kind as u8, c.id);
                if last.get(&key).is_none_or(|l| l.version <= c.version) {
                    last.insert(key, c);
                }
                Ok(())
            },
        )
        .unwrap();
        last.values().for_each(|c| known.put(c));
    }
    let want = known.extract(&inside);
    assert!(World::read(&case.path("new.pbf")) == want);
    run(&case.path("new.pbf"), "again.pbf");
    let bytes = |n: &str| std::fs::read(case.path(n)).unwrap();
    assert!(bytes("new.pbf") == bytes("again.pbf"));
    if let Some(out) = std::env::var_os("JMAPS_TEST_OUT") {
        want.write(Path::new(&out), &case.head);
    }
}
