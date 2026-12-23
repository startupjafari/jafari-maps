//! Layout of `graph.jgf`. Described in `docs/ROUTING.md`; numbers here are
//! part of the file format.

use bytemuck::{Pod, Zeroable};
use geocore::Coord;
use geocore::varint::Cursor;
use geoformat::Container;

/// Version of the sections below, stored in `META`.
pub const SCHEMA: u32 = 1;
/// The same with slopes ([`tag::GRADES`]). A program that ignores them would
/// answer wrongly, so it must refuse the file.
pub const SCHEMA_TERRAIN: u32 = 2;

/// Road classes, from the most to the least important.
pub mod class {
    pub const MOTORWAY: u8 = 0;
    pub const TRUNK: u8 = 1;
    pub const PRIMARY: u8 = 2;
    pub const SECONDARY: u8 = 3;
    pub const TERTIARY: u8 = 4;
    pub const UNCLASSIFIED: u8 = 5;
    pub const RESIDENTIAL: u8 = 6;
    pub const LIVING_STREET: u8 = 7;
    pub const SERVICE: u8 = 8;
    pub const TRACK: u8 = 9;
    pub const PEDESTRIAN: u8 = 10;
    pub const CYCLEWAY: u8 = 11;
    pub const FOOTWAY: u8 = 12;
    pub const PATH: u8 = 13;
    pub const STEPS: u8 = 14;
    pub const FERRY: u8 = 15;
}

/// Segment flags.
pub mod flag {
    pub const ROUNDABOUT: u32 = 1;
    // The three avoidable kinds are adjacent: see `Seg::kinds`.
    pub const UNPAVED: u32 = 1 << 1;
    pub const FERRY: u32 = 1 << 2;
    pub const MOTORWAY: u32 = 1 << 3;
    pub const LINK: u32 = 1 << 4;
    /// Shifted by the profile number: only for the ends of a route.
    pub const RESTRICTED: u32 = 1 << 5;
    pub const URBAN: u32 = 1 << 8;
    /// On a bridge or in a tunnel; only in graphs with slopes.
    pub const STRUCTURE: u32 = 1 << 9;
}

/// Junction flags.
pub mod node {
    pub const SIGNAL_FORWARD: u16 = 1;
    pub const SIGNAL_BACKWARD: u16 = 1 << 1;
    pub const BLOCK_CAR: u16 = 1 << 2;
    /// `BLOCK_CAR << profile`.
    pub const BLOCK_FOOT: u16 = 1 << 3;
    pub const BLOCK_BIKE: u16 = 1 << 4;
    pub const PRIVATE_CAR: u16 = 1 << 5;
    pub const PRIVATE_FOOT: u16 = 1 << 6;
    pub const GATE: u16 = 1 << 7;
    pub const TOLL: u16 = 1 << 8;
    pub const BORDER: u16 = 1 << 9;
}

/// A piece of road between two junctions. A *directed* segment is
/// `segment * 2 + direction`, direction 1 being against the geometry.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct Seg {
    pub from: u32,
    pub to: u32,
    /// Offset of the inner points in `GEOM`, in 4-byte units; 0 — none.
    pub geom: u32,
    pub len_cm: u32,
    pub name: u32,
    pub flags: u32,
    /// `profile * 2 + direction`; 0 — closed. Cars: km/h, others: 0.2 km/h.
    pub speed: [u8; 6],
    pub class: u8,
    pub reserved: u8,
}

impl Seg {
    /// Avoidable kinds: 1 — unpaved, 2 — ferry, 4 — motorway.
    pub fn kinds(&self) -> u32 {
        (self.flags >> 1) & 7
    }

    pub fn restricted(&self, profile: usize) -> bool {
        self.flags & (flag::RESTRICTED << profile) != 0
    }

    pub fn metres(&self) -> f64 {
        f64::from(self.len_cm) / 100.0
    }
}

/// An arc of a contraction hierarchy, stored at its lower end.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
pub struct Arc {
    /// The higher state.
    pub to: u32,
    /// Weight in 0.1 s, shifted by [`Arc::BITS`], and flags.
    pub packed: u32,
    /// Shortcut: the lowest state it passes. Otherwise the directed segment
    /// travelled, or [`NONE`].
    pub mid: u32,
}

pub const NONE: u32 = u32::MAX;

impl Arc {
    pub const BITS: u32 = 6;
    /// Travel from the owner to `to`.
    pub const FORWARD: u32 = 1;
    /// Travel from `to` to the owner.
    pub const BACKWARD: u32 = 2;
    pub const SHORTCUT: u32 = 4;
    pub const KIND_SHIFT: u32 = 3;
    /// 77 days: larger weights are treated as unreachable.
    pub const MAX_WEIGHT: u32 = (1 << (32 - Self::BITS)) - 1;

    pub fn weight(&self) -> u32 {
        self.packed >> Self::BITS
    }

    pub fn kinds(&self) -> u32 {
        (self.packed >> Self::KIND_SHIFT) & 7
    }

    pub fn has(&self, bit: u32) -> bool {
        self.packed & bit != 0
    }
}

/// Which part of a route a state belongs to: streets closed to through
/// traffic exist twice, for the beginning and for the end.
pub mod phase {
    pub const OPEN: u32 = 0;
    pub const START: u32 = 1;
    pub const END: u32 = 2;
}
pub const PHASE_SHIFT: u32 = 30;
pub const STATE_MASK: u32 = (1 << PHASE_SHIFT) - 1;

/// Bit in `SNAP`: a route may start (`end == 0`) or finish on the directed
/// segment, i.e. it is connected to a large part of the network.
pub fn snap_bit(profile: usize, dir: usize, end: usize) -> u16 {
    1 << (profile * 4 + dir * 2 + end)
}

/// Fan-out of the segment tree.
pub const TREE: usize = 16;

/// Sizes of the tree levels, leaves first; the last level has one box.
pub fn tree_levels(segments: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut n = segments;
    while n > 1 || out.is_empty() {
        n = n.div_ceil(TREE);
        out.push(n);
        if n == 0 {
            break;
        }
    }
    out
}

pub mod tag {
    pub const META: [u8; 4] = *b"META";
    pub const NODES: [u8; 4] = *b"NODE";
    pub const NODE_FLAGS: [u8; 4] = *b"NFLG";
    pub const ADJ_INDEX: [u8; 4] = *b"NIDX";
    pub const ADJ: [u8; 4] = *b"NOUT";
    pub const SEGS: [u8; 4] = *b"SEGS";
    pub const GEOM: [u8; 4] = *b"GEOM";
    pub const HEADS: [u8; 4] = *b"HEAD";
    pub const SNAP: [u8; 4] = *b"SNAP";
    pub const TREE: [u8; 4] = *b"TREE";
    /// Optional: time factors for slopes, `[u16; 4]` per segment.
    pub const GRADES: [u8; 4] = *b"GRAD";
    pub const NAME_INDEX: [u8; 4] = *b"NAMI";
    pub const NAMES: [u8; 4] = *b"NAMD";
    /// `part`: `I` arc index, `A` arcs, `M` key to state, `X` extra states.
    pub const fn hierarchy(profile: usize, part: u8) -> [u8; 4] {
        [b'C', b'H', b'0' + profile as u8, part]
    }
}

#[derive(Debug, thiserror::Error)]
#[error("the graph file is damaged")]
pub struct Damaged;

/// Hierarchy sections of one profile.
#[derive(Clone, Copy)]
pub struct Hierarchy<'a> {
    pub index: &'a [u32],
    pub arcs: &'a [Arc],
    /// Key (directed segment, or junction on foot) to `phase << 30 | state`.
    pub map: &'a [u32],
    /// Further states of a key: sorted `[key, phase << 30 | state]`.
    pub extra: &'a [[u32; 2]],
}

impl<'a> Hierarchy<'a> {
    pub fn arcs_of(&self, state: u32) -> Result<(usize, &'a [Arc]), Damaged> {
        let i = state as usize;
        let (Some(&a), Some(&b)) = (self.index.get(i), self.index.get(i + 1)) else {
            return Err(Damaged);
        };
        let arcs = self.arcs.get(a as usize..b as usize).ok_or(Damaged)?;
        Ok((a as usize, arcs))
    }

    /// All `(phase, state)` of a key, the starting one first.
    pub fn states(&self, key: u32) -> impl Iterator<Item = (u32, u32)> + 'a {
        let first = self.map.get(key as usize).copied().filter(|v| *v != NONE);
        let from = self.extra.partition_point(|e| e[0] < key);
        let more = self.extra[from..]
            .iter()
            .take_while(move |e| e[0] == key)
            .map(|e| e[1]);
        first
            .into_iter()
            .chain(more)
            .map(|v| (v >> PHASE_SHIFT, v & STATE_MASK))
    }
}

/// Borrowed view of the mapped file. Indexes are checked on every access: a
/// damaged file must be an error, and reading all of it on open is too slow.
#[derive(Clone, Copy)]
pub struct View<'a> {
    pub nodes: &'a [[i32; 2]],
    pub node_flags: &'a [u16],
    pub adj_index: &'a [u32],
    pub adj: &'a [u32],
    pub segs: &'a [Seg],
    pub geom: &'a [u8],
    /// Bearings when leaving each end, in 1/256 of a turn.
    pub heads: &'a [[u8; 2]],
    pub snap: &'a [u16],
    /// Empty when the graph is built without heights.
    pub grades: &'a [[u16; 4]],
    pub tree: &'a [[i32; 4]],
    pub name_index: &'a [u32],
    pub names: &'a [u8],
}

impl<'a> View<'a> {
    pub fn new(c: &'a Container) -> geoformat::Result<Self> {
        let v = Self {
            nodes: c.array(tag::NODES)?,
            node_flags: c.array(tag::NODE_FLAGS)?,
            adj_index: c.array(tag::ADJ_INDEX)?,
            adj: c.array(tag::ADJ)?,
            segs: c.array(tag::SEGS)?,
            geom: c.raw(tag::GEOM)?,
            heads: c.array(tag::HEADS)?,
            snap: c.array(tag::SNAP)?,
            grades: if c.has(tag::GRADES) {
                c.array(tag::GRADES)?
            } else {
                &[]
            },
            tree: c.array(tag::TREE)?,
            name_index: c.array(tag::NAME_INDEX)?,
            names: c.raw(tag::NAMES)?,
        };
        let sizes = v.node_flags.len() == v.nodes.len()
            && v.adj_index.len() == v.nodes.len() + 1
            && v.heads.len() == v.segs.len()
            && v.snap.len() == v.segs.len()
            && (v.grades.len() == v.segs.len() || !c.has(tag::GRADES))
            && v.tree.len() == tree_levels(v.segs.len()).iter().sum::<usize>();
        if !sizes {
            return Err(geoformat::Error::Invalid("graph sections do not match"));
        }
        Ok(v)
    }

    pub fn seg(&self, directed: u32) -> Result<&'a Seg, Damaged> {
        self.segs.get(directed as usize / 2).ok_or(Damaged)
    }

    /// Junctions where a directed segment begins and ends.
    pub fn ends(&self, directed: u32) -> Result<(u32, u32), Damaged> {
        let s = self.seg(directed)?;
        Ok(if directed & 1 == 0 {
            (s.from, s.to)
        } else {
            (s.to, s.from)
        })
    }

    pub fn node(&self, n: u32) -> Result<Coord, Damaged> {
        let c = self.nodes.get(n as usize).ok_or(Damaged)?;
        Ok(Coord::new(c[0], c[1]))
    }

    /// Directed segments leaving a junction.
    pub fn leaving(&self, n: u32) -> Result<&'a [u32], Damaged> {
        let i = n as usize;
        let (Some(&a), Some(&b)) = (self.adj_index.get(i), self.adj_index.get(i + 1)) else {
            return Err(Damaged);
        };
        self.adj.get(a as usize..b as usize).ok_or(Damaged)
    }

    /// Clockwise turn angle in `[-180, 180)`, within about a degree.
    pub fn angle(&self, a: u32, b: u32) -> Result<f64, Damaged> {
        let head = |d: u32, end: u32| -> Result<f64, Damaged> {
            let h = self.heads.get(d as usize / 2).ok_or(Damaged)?;
            Ok(f64::from(h[((d ^ end) & 1) as usize]) * 360.0 / 256.0)
        };
        Ok(crate::import::normalize(head(b, 0)? - head(a, 1)? - 180.0))
    }

    /// All points of a segment in its own direction.
    pub fn points(&self, seg: u32, out: &mut Vec<Coord>) -> Result<(), Damaged> {
        let s = self.segs.get(seg as usize).ok_or(Damaged)?;
        out.clear();
        let mut p = self.node(s.from)?;
        out.push(p);
        if s.geom != 0 {
            let raw = self.geom.get(s.geom as usize * 4..).ok_or(Damaged)?;
            let mut c = Cursor::new(raw);
            let n = c.count().map_err(|_| Damaged)?;
            // Offsets of a damaged file may hit a huge count; real segments
            // are OSM ways, limited to 2000 nodes.
            if n > 1 << 16 {
                return Err(Damaged);
            }
            for _ in 0..n {
                let (x, y) = (
                    c.signed().map_err(|_| Damaged)?,
                    c.signed().map_err(|_| Damaged)?,
                );
                p = Coord::new(p.lon.wrapping_add(x as i32), p.lat.wrapping_add(y as i32));
                out.push(p);
            }
        }
        out.push(self.node(s.to)?);
        Ok(())
    }

    /// Strings of a name record: name, kk, ru, en, ref.
    pub fn name(&self, id: u32) -> Result<[&'a str; 5], Damaged> {
        let mut out = [""; 5];
        if id == 0 {
            return Ok(out);
        }
        let at = *self.name_index.get(id as usize).ok_or(Damaged)?;
        let mut c = Cursor::new(self.names.get(at as usize..).ok_or(Damaged)?);
        for s in &mut out {
            *s = c.str().map_err(|_| Damaged)?;
        }
        Ok(out)
    }
}

/// The hierarchy of a profile, sizes checked.
pub fn hierarchy<'a>(c: &'a Container, profile: usize) -> geoformat::Result<Hierarchy<'a>> {
    let h = Hierarchy {
        index: c.array(tag::hierarchy(profile, b'I'))?,
        arcs: c.array(tag::hierarchy(profile, b'A'))?,
        map: c.array(tag::hierarchy(profile, b'M'))?,
        extra: c.array(tag::hierarchy(profile, b'X'))?,
    };
    if h.index.is_empty() || h.index.last().map(|v| *v as usize) != Some(h.arcs.len()) {
        return Err(geoformat::Error::Invalid("hierarchy sections do not match"));
    }
    Ok(h)
}
