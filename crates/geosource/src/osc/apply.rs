//! Brings an extract up to date.
//!
//! An extract has the nodes inside of an outline, every way with one of them,
//! whole, every multipolygon with such a way, with all its ways, and the
//! other relations with a member in the outline (`geobuild::split`). The new
//! extract is chosen by the same rule out of the old one and everything the
//! changes bring. The result depends on its content alone, so the same
//! changes applied once more give the same bytes.
//!
//! One thing cannot be known here: an object from outside that itself has not
//! changed. When a way is led over a node that was never in the extract and
//! is not in the changes either, that node is missing; [`Applied`] counts it.

use super::ids::Ids;
use super::spool::{NODES, RELATIONS, Spool, WANT, WAYS};
use super::{Broken, Limits, Result};
use crate::pbf::{Block, BlockWriter, Header, MemberKind, PbfFile, Tags, Want, header};
use crate::pbf::{MAX_OBJECTS, MAX_WEIGHT};
use geocore::Coord;
use rayon::prelude::*;
use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

pub struct Apply<'a> {
    pub base: &'a Path,
    /// Files `.osc.gz`, the oldest first, without gaps.
    pub changes: &'a [PathBuf],
    /// The new extract; it appears here whole or not at all.
    pub out: &'a Path,
    /// For files in between.
    pub work: &'a Path,
    /// Time, number and address that the new extract will have.
    pub header: &'a Header,
    pub inside: &'a (dyn Fn(Coord) -> bool + Sync),
    pub limits: Limits,
    /// Gets the step and how much of the work is done, 0 to 1.
    pub progress: &'a (dyn Fn(&str, f32) + Sync),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub before: u64,
    pub after: u64,
    /// Of `after`, those whose state came from the changes.
    pub updated: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    pub nodes: Tally,
    pub ways: Tally,
    pub relations: Tally,
    /// Nodes that ways of the extract refer to and nobody here knows.
    pub nodes_missing: u64,
    /// The same for ways of multipolygons.
    pub ways_missing: u64,
    pub bytes: u64,
}

/// Is all of a multipolygon needed where a part of it is? A continent or an
/// ocean would bring its whole coast into every country.
pub fn is_whole_area(tags: Tags) -> bool {
    is_whole(|key| tags.get(key))
}

fn is_whole<'a>(get: impl Fn(&str) -> Option<&'a str>) -> bool {
    get("type") == Some("multipolygon") && !matches!(get("place"), Some("continent" | "ocean"))
}

type Tagged = Box<[(Box<str>, Box<str>)]>;

fn own(tags: Tags) -> Tagged {
    tags.iter().map(|(k, v)| (k.into(), v.into())).collect()
}

fn pairs(t: &Tagged) -> impl Iterator<Item = (&str, &str)> {
    t.iter().map(|(k, v)| (&**k, &**v))
}

struct Node {
    coord: Coord,
    inside: bool,
    tags: Tagged,
}

struct Way {
    refs: Box<[i64]>,
    /// Has a node inside.
    core: bool,
    tags: Tagged,
}

struct Relation {
    members: Box<[(MemberKind, i64, Box<str>)]>,
    tags: Tagged,
}

/// New states by id; `None`: deleted. Only of objects that may matter here.
type New<T> = BTreeMap<i64, Option<T>>;

/// The old extract.
struct Base {
    file: PbfFile,
    /// Kinds of objects in each block.
    kinds: Vec<[bool; 3]>,
    /// Marked: inside.
    nodes: Ids,
}

impl Base {
    fn open(path: &Path, inside: &(dyn Fn(Coord) -> bool + Sync)) -> Result<Self> {
        let mut b = Self {
            file: PbfFile::open(path)?,
            kinds: Vec::new(),
            nodes: Ids::default(),
        };
        let (mut kinds, mut nodes) = (Vec::new(), Ids::default());
        let look = |b: &Block| {
            let has = [
                !b.nodes.is_empty(),
                !b.ways.is_empty(),
                !b.relations.is_empty(),
            ];
            let nodes: Vec<(i64, bool)> = b.nodes.iter().map(|n| (n.id, inside(n.coord))).collect();
            (has, nodes)
        };
        b.scan(None, look, |(has, list)| {
            kinds.push(has);
            sorted(list.into_iter().all(|(id, inside)| nodes.push(id, inside)))
        })?;
        (b.kinds, b.nodes) = (kinds, nodes);
        Ok(b)
    }

    /// Reads the blocks with a kind of object in parallel and gives what
    /// `look` finds in them in the order of the file.
    fn scan<T: Send>(
        &self,
        kind: Option<usize>,
        look: impl Fn(&Block) -> T + Sync,
        mut each: impl FnMut(T) -> Result<()>,
    ) -> Result<()> {
        self.blocks(kind, |blocks| {
            let found: Vec<T> = blocks.par_iter().map(&look).collect();
            found.into_iter().try_for_each(&mut each)
        })
    }

    /// Gives some blocks at a time.
    fn blocks(
        &self,
        kind: Option<usize>,
        mut each: impl FnMut(&[Block]) -> Result<()>,
    ) -> Result<()> {
        let want = kind.map_or(Want::ALL, |k| WANT[k]);
        let has = |i: &usize| kind.is_none_or(|k| self.kinds[*i][k]);
        let list: Vec<usize> = (0..self.file.block_count()).filter(has).collect();
        for part in list.chunks(rayon::current_num_threads() * 4) {
            let read = part.par_iter().map(|i| self.file.block(*i, want));
            each(&read.collect::<std::result::Result<Vec<_>, _>>()?)?;
        }
        Ok(())
    }
}

fn sorted(fine: bool) -> Result<()> {
    if fine {
        Ok(())
    } else {
        Err(Broken("the extract is not sorted by id"))
    }
}

/// Takes the states of a file that matter: those that `pick` chose, and the
/// end of whatever is known here.
fn take<T>(
    new: &mut New<T>,
    spool: &Spool,
    kind: usize,
    picked: Vec<(i64, T)>,
    known: impl Fn(i64) -> bool,
) {
    for id in spool.deleted(kind) {
        if known(*id) || new.contains_key(id) {
            new.insert(*id, None);
        }
    }
    new.extend(picked.into_iter().map(|(id, v)| (id, Some(v))));
}

pub fn apply(o: &Apply) -> Result<Applied> {
    let step = |name: &str, f: f32| (o.progress)(name, f);
    step("reading changes", 0.0);
    // One after another: each may take a gigabyte while it is read.
    let spools: Vec<Spool> = (o.changes.iter().enumerate())
        .map(|(n, c)| {
            step("reading changes", 0.4 * n as f32 / o.changes.len() as f32);
            Spool::new(c, o.work, &o.limits)
        })
        .collect::<Result<_>>()?;
    step("reading the extract", 0.4);
    let base = Base::open(o.base, o.inside)?;
    let mut new = Changed::default();

    step("choosing", 0.5);
    for s in &spools {
        let nodes = &new.nodes;
        let picked = s.pick(NODES, |b, i| {
            let n = &b.nodes[i];
            let inside = (o.inside)(n.coord);
            let known = || base.nodes.get(n.id).is_some() || nodes.contains_key(&n.id);
            (inside || known()).then(|| (n.id, node(b, i, inside)))
        })?;
        take(&mut new.nodes, s, NODES, picked, |id| {
            base.nodes.get(id).is_some()
        });
    }
    let ways = new.ways_of(&base)?;
    for s in &spools {
        let picked = s.pick(WAYS, |b, i| {
            let w = &b.ways[i];
            let core = new.has_inside(&base, b.way_refs(w));
            let known = || ways.get(w.id).is_some() || new.ways.contains_key(&w.id);
            (core || known()).then(|| (w.id, way(b, i, core)))
        })?;
        take(&mut new.ways, s, WAYS, picked, |id| ways.get(id).is_some());
    }
    let mut old_relations = Ids::default();
    base.scan(
        Some(RELATIONS),
        |b| b.relations.iter().map(|r| r.id).collect::<Vec<_>>(),
        |list| sorted(list.into_iter().all(|id| old_relations.push(id, false))),
    )?;
    let here = Here {
        base: &base,
        ways: &ways,
    };
    for s in &spools {
        let picked = s.pick(RELATIONS, |b, i| {
            let r = &b.relations[i];
            let members = b.members(r).iter();
            // One of relations may be here because its members are.
            let direct = |m: &crate::pbf::Member| {
                m.kind == MemberKind::Relation || new.is_core(&here, m.kind, m.id)
            };
            let known = || old_relations.get(r.id).is_some() || new.relations.contains_key(&r.id);
            (members.clone().any(direct) || known()).then(|| {
                let members = members.map(|m| (m.kind, m.id, b.role(m).into())).collect();
                let tags = own(b.relation_tags(r));
                (r.id, Relation { members, tags })
            })
        })?;
        take(&mut new.relations, s, RELATIONS, picked, |id| {
            old_relations.get(id).is_some()
        });
    }
    let (relations, whole) = new.relations_here(&here)?;

    // Ways that only an area brings in, if the changes have them.
    let has = |id: &i64| match new.ways.get(id) {
        Some(w) => w.is_some(),
        None => ways.get(*id).is_some(),
    };
    let asked = |id: &i64| !new.ways.contains_key(id) && ways.get(*id).is_none();
    let wanted: HashSet<i64> = whole.iter().copied().filter(asked).collect();
    let mut late: New<Way> = New::new();
    for s in spools.iter().filter(|_| !wanted.is_empty()) {
        let picked = s.pick(WAYS, |b, i| {
            let id = b.ways[i].id;
            wanted.contains(&id).then(|| (id, way(b, i, false)))
        })?;
        take(&mut late, s, WAYS, picked, |id| wanted.contains(&id));
    }
    let ways_missing = whole
        .iter()
        .filter(|id| !has(id) && !late.get(id).is_some_and(Option::is_some))
        .count() as u64;
    new.ways.extend(late);

    // Nodes from outside that the ways need.
    let mut outside: Vec<i64> = Vec::new();
    let far = |refs: &[i64], out: &mut Vec<i64>| {
        out.extend(refs.iter().filter(|r| !new.is_inside(&base, **r)));
    };
    let stays = |id: i64| {
        !new.ways.contains_key(&id) && (ways.get(id) == Some(true) || whole.contains(&id))
    };
    base.scan(
        Some(WAYS),
        |b| {
            let mut out = Vec::new();
            for w in b.ways.iter().filter(|w| stays(w.id)) {
                far(b.way_refs(w), &mut out);
            }
            out
        },
        |list| {
            outside.extend(list);
            Ok(())
        },
    )?;
    for (id, w) in &new.ways {
        if let Some(w) = w.as_ref().filter(|w| w.core || whole.contains(id)) {
            far(&w.refs, &mut outside);
        }
    }
    outside.par_sort_unstable();
    outside.dedup();
    let known = |id: i64| base.nodes.get(id).is_some() || new.nodes.contains_key(&id);
    let wanted: HashSet<i64> = outside.iter().copied().filter(|id| !known(*id)).collect();
    let mut late: New<Node> = New::new();
    for s in spools.iter().filter(|_| !wanted.is_empty()) {
        let picked = s.pick(NODES, |b, i| {
            let id = b.nodes[i].id;
            wanted.contains(&id).then(|| (id, node(b, i, false)))
        })?;
        take(&mut late, s, NODES, picked, |id| wanted.contains(&id));
    }
    new.nodes.extend(late);
    drop(spools);
    let nodes_missing = (outside.iter())
        .filter(|id| match new.nodes.get(id) {
            Some(n) => n.is_none(),
            None => base.nodes.get(**id).is_none(),
        })
        .count() as u64;

    step("writing", 0.6);
    let part = o.out.with_added_extension("part");
    let mut out = Writer {
        out: BufWriter::with_capacity(1 << 20, File::create(&part)?),
        open: BlockWriter::default(),
        fill: Fill::default(),
        bytes: 0,
    };
    out.raw(&header(o.header)?)?;
    let mut done = Applied {
        nodes_missing,
        ways_missing,
        ..Applied::default()
    };
    let needed = |id: i64| outside.binary_search(&id).is_ok();
    done.nodes = merge(
        &mut out,
        &base,
        NODES,
        &new.nodes,
        |b, i| {
            let id = b.nodes[i].id;
            (id, base.nodes.get(id) == Some(true) || needed(id))
        },
        |id, n| n.inside || needed(id),
        &Kind::nodes(),
    )?;
    step("writing", 0.85);
    done.ways = merge(
        &mut out,
        &base,
        WAYS,
        &new.ways,
        |b, i| {
            let id = b.ways[i].id;
            (id, ways.get(id) == Some(true) || whole.contains(&id))
        },
        |id, w| w.core || whole.contains(&id),
        &Kind::ways(),
    )?;
    step("writing", 0.97);
    done.relations = merge(
        &mut out,
        &base,
        RELATIONS,
        &new.relations,
        |b, i| (b.relations[i].id, relations.contains(&b.relations[i].id)),
        |id, _| relations.contains(&id),
        &Kind::relations(),
    )?;
    done.bytes = out.bytes;
    let mut file = out.out.into_inner().map_err(|e| e.into_error())?;
    file.flush()?;
    file.sync_all()?;
    std::fs::rename(&part, o.out)?;
    step("writing", 1.0);
    Ok(done)
}

fn node(b: &Block, i: usize, inside: bool) -> Node {
    let n = &b.nodes[i];
    Node {
        coord: n.coord,
        inside,
        tags: own(b.node_tags(n)),
    }
}

fn way(b: &Block, i: usize, core: bool) -> Way {
    let w = &b.ways[i];
    Way {
        refs: b.way_refs(w).into(),
        core,
        tags: own(b.way_tags(w)),
    }
}

#[derive(Default)]
struct Changed {
    nodes: New<Node>,
    ways: New<Way>,
    relations: New<Relation>,
}

/// What is here without the changes. Marked ways have a node inside, by the
/// places that nodes have after the changes.
struct Here<'a> {
    base: &'a Base,
    ways: &'a Ids,
}

impl Changed {
    fn is_inside(&self, base: &Base, id: i64) -> bool {
        match self.nodes.get(&id) {
            Some(n) => n.as_ref().is_some_and(|n| n.inside),
            None => base.nodes.get(id) == Some(true),
        }
    }

    fn has_inside(&self, base: &Base, refs: &[i64]) -> bool {
        refs.iter().any(|r| self.is_inside(base, *r))
    }

    /// Does this member say by itself that its relation is here?
    fn is_core(&self, here: &Here, kind: MemberKind, id: i64) -> bool {
        match kind {
            MemberKind::Node => self.is_inside(here.base, id),
            MemberKind::Way => match self.ways.get(&id) {
                Some(w) => w.as_ref().is_some_and(|w| w.core),
                None => here.ways.get(id) == Some(true),
            },
            MemberKind::Relation => false,
        }
    }

    fn ways_of(&self, base: &Base) -> Result<Ids> {
        let mut ids = Ids::default();
        let look = |b: &Block| -> Vec<(i64, bool)> {
            let core = |w| self.has_inside(base, b.way_refs(w));
            b.ways.iter().map(|w| (w.id, core(w))).collect()
        };
        base.scan(Some(WAYS), look, |list| {
            sorted(list.into_iter().all(|(id, core)| ids.push(id, core)))
        })?;
        Ok(ids)
    }

    /// Relations of the new extract, and ways that their areas need although
    /// they have no node inside.
    fn relations_here(&self, here: &Here) -> Result<(HashSet<i64>, HashSet<i64>)> {
        /// What matters of a relation.
        #[derive(Default)]
        struct One {
            id: i64,
            direct: bool,
            inner: Vec<i64>,
            /// Ways without a node inside of an area that is here.
            whole: Vec<i64>,
        }
        type M<'a> = &'a mut dyn Iterator<Item = (MemberKind, i64)>;
        let one = |id: i64, whole: bool, members: M| {
            let mut r = One {
                id,
                ..One::default()
            };
            let (mut core, mut far) = (false, Vec::new());
            for (kind, id) in members {
                let here = self.is_core(here, kind, id);
                r.direct |= here;
                match kind {
                    MemberKind::Relation => r.inner.push(id),
                    MemberKind::Way if here => core = true,
                    MemberKind::Way if whole => far.push(id),
                    _ => {}
                }
            }
            if core {
                r.whole = far;
            }
            r
        };
        let mut all: Vec<One> = Vec::new();
        here.base.scan(
            Some(RELATIONS),
            |b| -> Vec<One> {
                let list = b.relations.iter();
                list.filter(|r| !self.relations.contains_key(&r.id))
                    .map(|r| {
                        let whole = is_whole_area(b.relation_tags(r));
                        one(
                            r.id,
                            whole,
                            &mut b.members(r).iter().map(|m| (m.kind, m.id)),
                        )
                    })
                    .collect()
            },
            |list| {
                all.extend(list);
                Ok(())
            },
        )?;
        for (id, r) in &self.relations {
            let Some(r) = r else { continue };
            let whole = is_whole(|key| pairs(&r.tags).find(|t| t.0 == key).map(|t| t.1));
            all.push(one(*id, whole, &mut r.members.iter().map(|m| (m.0, m.1))));
        }
        let mut found: HashSet<i64> = all.iter().filter(|r| r.direct).map(|r| r.id).collect();
        // A relation of relations is where its members are.
        let mut parents: BTreeMap<i64, Vec<i64>> = BTreeMap::new();
        for r in &all {
            for m in &r.inner {
                parents.entry(*m).or_default().push(r.id);
            }
        }
        let mut next: Vec<i64> = found.iter().copied().collect();
        while let Some(id) = next.pop() {
            for p in parents.get(&id).into_iter().flatten() {
                if found.insert(*p) {
                    next.push(*p);
                }
            }
        }
        let whole = all.into_iter().flat_map(|r| r.whole).collect();
        Ok((found, whole))
    }
}

// ----------------------------------------------------------------- writing --

/// How to write objects of a kind out of the old extract and out of changes.
struct Kind<T> {
    old: fn(&mut BlockWriter, &Block, usize),
    new: fn(&mut BlockWriter, i64, &T),
    /// Parts of an object and bytes of its texts.
    old_size: fn(&Block, usize) -> (usize, usize),
    new_size: fn(&T) -> (usize, usize),
}

fn size<'a>(parts: usize, tags: impl Iterator<Item = (&'a str, &'a str)>) -> (usize, usize) {
    tags.fold((parts, 0), |(n, bytes), (k, v)| {
        (n + 1, bytes + k.len() + v.len())
    })
}

impl Kind<Node> {
    fn nodes() -> Self {
        Self {
            old: |w, b, i| {
                let n = &b.nodes[i];
                w.node(n.id, n.coord, b.node_tags(n).iter());
            },
            new: |w, id, n| w.node(id, n.coord, pairs(&n.tags)),
            old_size: |b, i| size(0, b.node_tags(&b.nodes[i]).iter()),
            new_size: |n| size(0, pairs(&n.tags)),
        }
    }
}

impl Kind<Way> {
    fn ways() -> Self {
        Self {
            old: |w, b, i| {
                let x = &b.ways[i];
                w.way(x.id, b.way_refs(x), b.way_tags(x).iter());
            },
            new: |w, id, x| w.way(id, &x.refs, pairs(&x.tags)),
            old_size: |b, i| {
                let x = &b.ways[i];
                size(b.way_refs(x).len(), b.way_tags(x).iter())
            },
            new_size: |x| size(x.refs.len(), pairs(&x.tags)),
        }
    }
}

impl Kind<Relation> {
    fn relations() -> Self {
        Self {
            old: |w, b, i| {
                let r = &b.relations[i];
                let members = b.members(r).iter().map(|m| (m.kind, m.id, b.role(m)));
                w.relation(r.id, members, b.relation_tags(r).iter());
            },
            new: |w, id, r| {
                let members = r.members.iter().map(|(k, id, role)| (*k, *id, &**role));
                w.relation(id, members, pairs(&r.tags));
            },
            old_size: |b, i| {
                let r = &b.relations[i];
                let (n, bytes) = size(b.members(r).len(), b.relation_tags(r).iter());
                let roles: usize = b.members(r).iter().map(|m| b.role(m).len()).sum();
                (n, bytes + roles)
            },
            new_size: |r| {
                let (n, bytes) = size(r.members.len(), pairs(&r.tags));
                (
                    n,
                    bytes + r.members.iter().map(|m| m.2.len()).sum::<usize>(),
                )
            },
        }
    }
}

/// What is in a block. Blocks end where these say, whichever threads wrote
/// them: the bytes of a file follow from its objects.
#[derive(Clone, Copy, Default)]
struct Fill {
    objects: usize,
    parts: usize,
    texts: usize,
}

impl Fill {
    fn add(&mut self, (parts, texts): (usize, usize)) {
        self.objects += 1;
        self.parts += parts;
        self.texts += texts;
    }

    fn is_full(&self) -> bool {
        self.objects >= MAX_OBJECTS || self.parts >= MAX_WEIGHT || self.texts >= 8 << 20
    }
}

struct Writer {
    out: BufWriter<File>,
    /// The block that is not full yet.
    open: BlockWriter,
    fill: Fill,
    bytes: u64,
}

impl Writer {
    fn raw(&mut self, bytes: &[u8]) -> Result<()> {
        self.bytes += bytes.len() as u64;
        Ok(self.out.write_all(bytes)?)
    }

    fn close(&mut self) -> Result<()> {
        if !self.open.is_empty() {
            let bytes = std::mem::take(&mut self.open).finish()?;
            self.raw(&bytes)?;
        }
        self.fill = Fill::default();
        Ok(())
    }

    fn objects<T: Sync>(
        &mut self,
        list: &[T],
        size: impl Fn(&T) -> (usize, usize),
        add: impl Fn(&mut BlockWriter, &T) + Sync,
    ) -> Result<()> {
        let (mut from, mut parts) = (0, Vec::new());
        for (i, x) in list.iter().enumerate() {
            self.fill.add(size(x));
            if self.fill.is_full() {
                self.fill = Fill::default();
                parts.push(&list[from..=i]);
                from = i + 1;
            }
        }
        let rest = &list[from..];
        let mut parts = parts.into_iter();
        // It ends the block that others have begun.
        if let Some(first) = parts.next() {
            let fill = std::mem::take(&mut self.fill);
            first.iter().for_each(|x| add(&mut self.open, x));
            self.close()?;
            self.fill = fill;
        }
        let parts: Vec<&[T]> = parts.collect();
        let packed = parts.par_iter().map(|p| {
            let mut w = BlockWriter::default();
            p.iter().for_each(|x| add(&mut w, x));
            Ok(w.finish()?)
        });
        for bytes in packed.collect::<Result<Vec<_>>>()? {
            self.raw(&bytes)?;
        }
        rest.iter().for_each(|x| add(&mut self.open, x));
        Ok(())
    }
}

/// Writes the objects of a kind in the order of their ids: of the old extract
/// those that `old` keeps, unless the changes have them, and those of the
/// changes that `fresh` keeps.
fn merge<T: Sync>(
    out: &mut Writer,
    base: &Base,
    kind: usize,
    new: &New<T>,
    old: impl Fn(&Block, usize) -> (i64, bool) + Sync,
    fresh: impl Fn(i64, &T) -> bool + Sync,
    how: &Kind<T>,
) -> Result<Tally> {
    enum From<'a, T> {
        Old(&'a Block, usize),
        New(i64, &'a T),
    }
    let mut tally = Tally::default();
    let mut later = (new.iter())
        .filter_map(|(id, x)| Some((*id, x.as_ref()?)))
        .filter(|(id, x)| fresh(*id, x))
        .inspect(|_| tally.updated += 1)
        .peekable();
    let size = |x: &From<T>| match x {
        From::Old(b, i) => (how.old_size)(b, *i),
        From::New(_, x) => (how.new_size)(x),
    };
    let add = |w: &mut BlockWriter, x: &From<T>| match x {
        From::Old(b, i) => (how.old)(w, b, *i),
        From::New(id, x) => (how.new)(w, *id, x),
    };
    base.blocks(Some(kind), |blocks| {
        let kept: Vec<Vec<(i64, usize)>> = blocks
            .par_iter()
            .map(|b| {
                let n = [b.nodes.len(), b.ways.len(), b.relations.len()][kind];
                let keep = |i| {
                    let (id, keep) = old(b, i);
                    (keep && !new.contains_key(&id)).then_some((id, i))
                };
                (0..n).filter_map(keep).collect()
            })
            .collect();
        let mut list: Vec<From<T>> = Vec::new();
        for (b, kept) in blocks.iter().zip(kept) {
            tally.before += [b.nodes.len(), b.ways.len(), b.relations.len()][kind] as u64;
            for (id, i) in kept {
                while let Some((id, x)) = later.next_if(|l| l.0 < id) {
                    list.push(From::New(id, x));
                }
                list.push(From::Old(b, i));
            }
        }
        tally.after += list.len() as u64;
        out.objects(&list, size, add)
    })?;
    let rest: Vec<From<T>> = later.map(|(id, x)| From::New(id, x)).collect();
    tally.after += rest.len() as u64;
    out.objects(&rest, size, add)?;
    // Kinds do not share a block.
    out.close()?;
    Ok(tally)
}
