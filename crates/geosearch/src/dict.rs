//! The term dictionary: a minimal acyclic automaton (Daciuk et al., 2000)
//! that also numbers its words. Each arc stores how many words lie below it,
//! so walking a word sums up its ordinal, and a prefix is a range of ordinals.
//!
//! Nodes are written children first, and an arc points back by a positive
//! distance: a damaged file cannot contain a cycle.
//!
//! Node: `varint(arcs << 1 | final)`, then per arc: label byte,
//! `varint(words below)`, `varint(node address - child address)`.

use crate::text::MAX_KEY;
use geocore::varint::{self, Corrupt, Cursor};
use std::collections::HashMap;
use std::ops::Range;

type Result<T> = std::result::Result<T, Corrupt>;

#[derive(Default)]
struct Node {
    last: bool,
    /// Label, words below, child address.
    arcs: Vec<(u8, u64, u64)>,
}

/// Builds the automaton from strictly increasing keys. The result ends with
/// the root address (u64).
pub fn build<'a>(keys: impl IntoIterator<Item = &'a [u8]>) -> Vec<u8> {
    let mut out = Vec::new();
    let mut seen: HashMap<Node2, u64> = HashMap::new();
    let mut path: Vec<Node> = vec![Node::default()];
    let mut prev: Vec<u8> = Vec::new();
    for k in keys {
        assert!(prev.as_slice() < k || (prev.is_empty() && path.len() == 1 && !path[0].last));
        let common = prev.iter().zip(k).take_while(|(a, b)| a == b).count();
        close(&mut path, &prev, common, &mut seen, &mut out);
        path.extend(k[common..].iter().map(|_| Node::default()));
        if let Some(n) = path.last_mut() {
            n.last = true;
        }
        prev = k.to_vec();
    }
    close(&mut path, &prev, 0, &mut seen, &mut out);
    let (root, _) = freeze(path.remove(0), &mut seen, &mut out);
    out.extend_from_slice(&root.to_le_bytes());
    out
}

type Node2 = (bool, Vec<(u8, u64, u64)>);

fn close(
    path: &mut Vec<Node>,
    prev: &[u8],
    depth: usize,
    seen: &mut HashMap<Node2, u64>,
    out: &mut Vec<u8>,
) {
    while path.len() > depth + 1 {
        let Some(node) = path.pop() else { return };
        let (addr, words) = freeze(node, seen, out);
        let label = prev[path.len() - 1];
        if let Some(p) = path.last_mut() {
            p.arcs.push((label, words, addr));
        }
    }
}

fn freeze(node: Node, seen: &mut HashMap<Node2, u64>, out: &mut Vec<u8>) -> (u64, u64) {
    let words = u64::from(node.last) + node.arcs.iter().map(|a| a.1).sum::<u64>();
    let addr = *seen
        .entry((node.last, node.arcs))
        .or_insert_with_key(|(last, arcs)| {
            let addr = out.len() as u64;
            varint::put(out, (arcs.len() as u64) << 1 | u64::from(*last));
            for (label, words, child) in arcs {
                out.push(*label);
                varint::put(out, *words);
                varint::put(out, addr - child);
            }
            addr
        });
    (addr, words)
}

#[derive(Clone, Copy)]
pub struct Dict<'a> {
    nodes: &'a [u8],
    root: u64,
}

struct Arcs<'a> {
    c: Cursor<'a>,
    left: u64,
    addr: u64,
    last: bool,
}

struct Arc {
    label: u8,
    words: u64,
    child: u64,
}

impl Arcs<'_> {
    fn next(&mut self) -> Result<Option<Arc>> {
        if self.left == 0 {
            return Ok(None);
        }
        self.left -= 1;
        let label = self.c.u8()?;
        let words = self.c.varint()?;
        let back = self.c.varint()?;
        let child = match back {
            0 => None,
            b => self.addr.checked_sub(b),
        };
        Ok(Some(Arc {
            label,
            words,
            child: child.ok_or(Corrupt("dictionary arc"))?,
        }))
    }
}

/// What a fuzzy walk may cost and how it reports.
pub struct Fuzzy<'q> {
    pub key: &'q [u8],
    pub max: u8,
    /// Accept words that continue after the key.
    pub prefix: bool,
    /// Last bytes of the key that a word may lack: a mistake near an ending
    /// hides it from the stemmer («онежсокая» for «онежская»).
    pub tail: usize,
    /// Automaton nodes that may still be visited.
    pub budget: u32,
}

type Row = [u8; MAX_KEY + 1];

impl<'a> Dict<'a> {
    pub fn new(bytes: &'a [u8]) -> Result<Self> {
        let n = bytes
            .len()
            .checked_sub(8)
            .ok_or(Corrupt("dictionary size"))?;
        let root = Cursor::new(&bytes[n..]).u64()?;
        if root >= n as u64 {
            return Err(Corrupt("dictionary root"));
        }
        Ok(Self {
            nodes: &bytes[..n],
            root,
        })
    }

    pub fn bytes(&self) -> &'a [u8] {
        self.nodes
    }

    fn arcs(&self, addr: u64) -> Result<Arcs<'a>> {
        let bytes = usize::try_from(addr)
            .ok()
            .and_then(|a| self.nodes.get(a..))
            .ok_or(Corrupt("dictionary node"))?;
        let mut c = Cursor::new(bytes);
        let h = c.varint()?;
        Ok(Arcs {
            c,
            left: (h >> 1).min(256),
            addr,
            last: h & 1 == 1,
        })
    }

    /// Ordinals of all words with this prefix, and whether the prefix itself
    /// is a word (then it is the first of them).
    pub fn prefix(&self, key: &[u8]) -> Result<Option<(Range<u64>, bool)>> {
        let mut addr = self.root;
        let mut at = 0u64;
        let mut words = u64::MAX;
        for &b in key {
            let mut arcs = self.arcs(addr)?;
            at = at.wrapping_add(u64::from(arcs.last));
            loop {
                match arcs.next()? {
                    Some(a) if a.label == b => {
                        addr = a.child;
                        words = a.words;
                        break;
                    }
                    Some(a) => at = at.wrapping_add(a.words),
                    None => return Ok(None),
                }
            }
        }
        let mut arcs = self.arcs(addr)?;
        let last = arcs.last;
        if key.is_empty() {
            words = u64::from(last);
            while let Some(a) = arcs.next()? {
                words = words.saturating_add(a.words);
            }
        }
        Ok(Some((at..at.saturating_add(words), last)))
    }

    pub fn get(&self, key: &[u8]) -> Result<Option<u64>> {
        Ok(self
            .prefix(key)?
            .and_then(|(r, exact)| exact.then_some(r.start)))
    }

    /// Reports ranges of ordinals within `max` edits of the key. The row of
    /// the edit-distance table is the automaton state (Levenshtein automaton
    /// evaluated lazily); subtrees whose row exceeds `max` are skipped.
    pub fn fuzzy(&self, q: &mut Fuzzy, found: &mut dyn FnMut(Range<u64>, u8)) -> Result<()> {
        if q.key.len() > MAX_KEY {
            return Ok(());
        }
        let mut row: Row = [0; MAX_KEY + 1];
        for (i, v) in row.iter_mut().enumerate() {
            *v = i as u8;
        }
        self.walk(self.root, 0, &row, None, 0, q, found)
    }

    #[allow(clippy::too_many_arguments)]
    fn walk(
        &self,
        addr: u64,
        mut at: u64,
        row: &Row,
        prev: Option<(&Row, u8)>,
        depth: usize,
        q: &mut Fuzzy,
        found: &mut dyn FnMut(Range<u64>, u8),
    ) -> Result<()> {
        if q.budget == 0 || depth > MAX_KEY + 4 {
            return Ok(());
        }
        q.budget -= 1;
        let n = q.key.len();
        let mut arcs = self.arcs(addr)?;
        if arcs.last {
            let free = n.saturating_sub(q.tail);
            let d = row[free..n]
                .iter()
                .fold(row[n], |a, b| a.min(b.max(&1).to_owned()));
            if d <= q.max && !q.prefix {
                found(at..at.saturating_add(1), d);
            }
            at = at.wrapping_add(1);
        }
        while let Some(a) = arcs.next()? {
            let mut next: Row = [0; MAX_KEY + 1];
            next[0] = row[0].saturating_add(1);
            let mut best = next[0];
            for j in 1..=n {
                let sub = row[j - 1] + u8::from(q.key[j - 1] != a.label);
                let mut v = sub.min(row[j] + 1).min(next[j - 1] + 1);
                if let Some((p, label)) = prev
                    && j > 1
                    && q.key[j - 1] == label
                    && q.key[j - 2] == a.label
                {
                    v = v.min(p[j - 2] + 1);
                }
                next[j] = v;
                best = best.min(v);
            }
            if q.prefix && next[n] <= q.max {
                // Deeper words may be closer, but a prefix match is enough.
                found(at..at.saturating_add(a.words), next[n]);
            } else if best <= q.max {
                self.walk(
                    a.child,
                    at,
                    &next,
                    Some((row, a.label)),
                    depth + 1,
                    q,
                    found,
                )?;
            }
            at = at.wrapping_add(a.words);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::distance;

    fn words() -> Vec<String> {
        // Deterministic pseudo-random words over a small alphabet, so that
        // shared prefixes and suffixes are common.
        let mut x = 12345u64;
        let mut v: Vec<String> = (0..3000)
            .map(|_| {
                let mut next = || {
                    x = x
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    (x >> 33) as usize
                };
                let n = 1 + next() % 8;
                (0..n).map(|_| b"abdik"[next() % 5] as char).collect()
            })
            .collect();
        v.sort();
        v.dedup();
        v
    }

    #[test]
    fn numbers_words_and_prefixes() {
        let w = words();
        let bytes = build(w.iter().map(|s| s.as_bytes()));
        let d = Dict::new(&bytes).unwrap();
        for (i, s) in w.iter().enumerate() {
            assert_eq!(d.get(s.as_bytes()).unwrap(), Some(i as u64));
        }
        for p in ["", "a", "ab", "kik", "zz", "abdikabdika"] {
            let lo = w.partition_point(|s| s.as_str() < p) as u64;
            let n = w.iter().filter(|s| s.starts_with(p)).count() as u64;
            let got = d.prefix(p.as_bytes()).unwrap().map(|r| r.0);
            assert_eq!(got, (n > 0).then_some(lo..lo + n), "{p}");
        }
        let empty = build([]);
        assert_eq!(Dict::new(&empty).unwrap().get(b"a").unwrap(), None);
    }

    #[test]
    fn fuzzy_equals_brute_force() {
        let w = words();
        let bytes = build(w.iter().map(|s| s.as_bytes()));
        let d = Dict::new(&bytes).unwrap();
        for key in ["abdik", "kiab", "bbbbbb", "iddaka"] {
            for max in 1..=2 {
                for prefix in [false, true] {
                    let mut got = std::collections::BTreeSet::new();
                    let mut q = Fuzzy {
                        key: key.as_bytes(),
                        max,
                        prefix,
                        tail: 0,
                        budget: u32::MAX,
                    };
                    d.fuzzy(&mut q, &mut |r, _| got.extend(r)).unwrap();
                    let want: std::collections::BTreeSet<u64> = w
                        .iter()
                        .enumerate()
                        .filter(|(_, s)| {
                            let s = s.as_bytes();
                            let cuts = if prefix {
                                1..=s.len()
                            } else {
                                s.len()..=s.len()
                            };
                            cuts.into_iter()
                                .any(|n| distance(key.as_bytes(), &s[..n], max).is_some())
                        })
                        .map(|(i, _)| i as u64)
                        .collect();
                    assert_eq!(got, want, "{key} {max} {prefix}");
                }
            }
        }
    }

    #[test]
    fn a_free_tail_finds_words_under_a_spoilt_ending() {
        let bytes = build([b"onejsk".as_slice(), b"onejskoe", b"vedensk"]);
        let d = Dict::new(&bytes).unwrap();
        let find = |key: &str, tail| {
            let mut got = Vec::new();
            let mut q = Fuzzy {
                key: key.as_bytes(),
                max: 1,
                prefix: false,
                tail,
                budget: 1000,
            };
            d.fuzzy(&mut q, &mut |r, n| got.push((r.start, n))).unwrap();
            got
        };
        assert_eq!(find("onejsokai", 0), []);
        assert_eq!(find("onejsokai", 3), [(0, 1)]);
        assert_eq!(find("vedesnki", 3), [(2, 1)]);
        assert_eq!(find("vedensk", 3), [(2, 0)]);
    }

    #[test]
    fn damage_never_panics_or_hangs() {
        let w = words();
        let bytes = build(w.iter().take(300).map(|s| s.as_bytes()));
        for i in 0..bytes.len() {
            for bit in 0..8 {
                let mut bad = bytes.clone();
                bad[i] ^= 1 << bit;
                if let Ok(d) = Dict::new(&bad) {
                    let _ = d.get(b"abdik");
                    let mut q = Fuzzy {
                        key: b"abdik",
                        max: 2,
                        prefix: true,
                        tail: 3,
                        budget: 1000,
                    };
                    let _ = d.fuzzy(&mut q, &mut |_, _| {});
                }
            }
        }
        for n in 0..bytes.len() {
            if let Ok(d) = Dict::new(&bytes[..n]) {
                let _ = d.get(b"abdik");
            }
        }
    }
}
