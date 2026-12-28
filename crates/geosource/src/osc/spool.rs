//! One file of changes, unpacked once and then read several times quickly.

use super::{Broken, Change, Limits, Result, TooLarge, read};
use crate::pbf::{Block, BlockWriter, MemberKind, Want, frame, parse_blob};
use rayon::prelude::*;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::ops::Range;
use std::path::Path;

pub const NODES: usize = 0;
pub const WAYS: usize = 1;
pub const RELATIONS: usize = 2;
pub const WANT: [Want; 3] = [Want::NODES, Want::WAYS, Want::RELATIONS];

/// Objects of one kind in one file.
#[derive(Default)]
struct Kind {
    /// Where a block is and the number of its first object.
    blocks: Vec<(Range<usize>, u32)>,
    /// Numbers of the objects of which the same file has a later state.
    old: Vec<u32>,
    deleted: Vec<i64>,
}

/// The last state of every object of a file.
pub struct Spool {
    map: Option<memmap2::Mmap>,
    kinds: [Kind; 3],
}

struct Seen {
    id: i64,
    version: u32,
    /// Place in the file, and among those that are not deleted.
    at: u32,
    number: Option<u32>,
}

impl Spool {
    pub fn new(path: &Path, work: &Path, limits: &Limits) -> Result<Self> {
        if limits.objects >= u32::MAX as usize {
            return Err(TooLarge("the limit of objects"));
        }
        let mut file = tempfile::tempfile_in(work)?;
        let mut out = BufWriter::with_capacity(1 << 20, &mut file);
        let mut open: [BlockWriter; 3] = Default::default();
        let mut kinds: [Kind; 3] = Default::default();
        let mut first = [0u32; 3];
        let mut count = [0u32; 3];
        let mut seen: [Vec<Seen>; 3] = Default::default();
        let (mut end, mut at) = (0usize, 0u32);
        let mut flush = |k: usize, w: BlockWriter, kinds: &mut [Kind; 3], first: u32| {
            let raw = w.finish()?;
            kinds[k].blocks.push((end..end + raw.len(), first));
            end += raw.len();
            out.write_all(&raw)?;
            Result::Ok(())
        };
        read(File::open(path)?, limits, |c| {
            let k = number(c.kind);
            seen[k].push(Seen {
                id: c.id,
                version: c.version,
                at,
                number: (!c.deleted).then_some(count[k]),
            });
            at += 1;
            if c.deleted {
                return Ok(());
            }
            put(&mut open[k], &c);
            count[k] += 1;
            if open[k].is_full() {
                flush(k, std::mem::take(&mut open[k]), &mut kinds, first[k])?;
                first[k] = count[k];
            }
            Ok(())
        })?;
        for (k, w) in open.into_iter().enumerate() {
            if !w.is_empty() {
                flush(k, w, &mut kinds, first[k])?;
            }
        }
        out.flush()?;
        drop(out);
        for (k, mut all) in kinds.iter_mut().zip(seen) {
            all.par_sort_unstable_by_key(|s| (s.id, s.version, s.at));
            for (i, s) in all.iter().enumerate() {
                let last = all.get(i + 1).is_none_or(|n| n.id != s.id);
                match (s.number, last) {
                    (Some(n), false) => k.old.push(n),
                    (None, true) => k.deleted.push(s.id),
                    _ => {}
                }
            }
            k.old.sort_unstable();
        }
        let map = match end {
            0 => None,
            // SAFETY: the file has no name, so nobody else can change it.
            _ => Some(unsafe { memmap2::Mmap::map(&file)? }),
        };
        Ok(Self { map, kinds })
    }

    pub fn deleted(&self, kind: usize) -> &[i64] {
        &self.kinds[kind].deleted
    }

    /// What `pick` takes from the last states of the objects of a kind that
    /// are not deleted, in any order.
    pub fn pick<T: Send>(
        &self,
        kind: usize,
        pick: impl Fn(&Block, usize) -> Option<T> + Sync,
    ) -> Result<Vec<T>> {
        let (raw, k) = (self.map.as_deref().unwrap_or_default(), &self.kinds[kind]);
        let parts = k.blocks.par_iter().map(|(at, first)| {
            let raw = &raw[at.clone()];
            let f = frame(raw)?.ok_or(Broken("a file in between"))?;
            let b = parse_blob(&raw[f.blob], WANT[kind])?;
            let n = [b.nodes.len(), b.ways.len(), b.relations.len()][kind];
            let fresh = |i: &usize| k.old.binary_search(&(first + *i as u32)).is_err();
            Ok((0..n).filter(fresh).filter_map(|i| pick(&b, i)).collect())
        });
        let parts: Vec<Vec<T>> = parts.collect::<Result<_>>()?;
        Ok(parts.into_iter().flatten().collect())
    }
}

fn number(k: MemberKind) -> usize {
    match k {
        MemberKind::Node => NODES,
        MemberKind::Way => WAYS,
        MemberKind::Relation => RELATIONS,
    }
}

fn put(w: &mut BlockWriter, c: &Change) {
    let tags = c.tags.iter().map(|(k, v)| (&**k, &**v));
    match c.kind {
        MemberKind::Node => w.node(c.id, c.coord, tags),
        MemberKind::Way => w.way(c.id, &c.refs, tags),
        MemberKind::Relation => {
            let members = c.members.iter().map(|(k, id, r)| (*k, *id, &**r));
            w.relation(c.id, members, tags);
        }
    }
}
