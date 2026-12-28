//! Ids of an extract with a mark on each, one to two bytes apiece: a country
//! has tens of millions of nodes.

use geocore::varint::{Cursor, put};

/// Ids between two places where reading can begin.
const STEP: usize = 64;

/// Sorted ids, each with a yes or no.
#[derive(Default)]
pub struct Ids {
    data: Vec<u8>,
    /// First id of every step and where it is.
    starts: Vec<(i64, usize)>,
    last: i64,
    len: usize,
}

impl Ids {
    /// `false`: not larger than the one before; nothing was added.
    #[must_use]
    pub fn push(&mut self, id: i64, mark: bool) -> bool {
        if self.len > 0 && id <= self.last {
            return false;
        }
        let mut before = self.last;
        if self.len.is_multiple_of(STEP) {
            self.starts.push((id, self.data.len()));
            before = id;
        }
        let v = (id - before) as u64;
        put(&mut self.data, v << 1 | u64::from(mark));
        self.last = id;
        self.len += 1;
        true
    }

    /// The mark of an id that is here.
    pub fn get(&self, id: i64) -> Option<bool> {
        let n = self.starts.partition_point(|s| s.0 <= id).checked_sub(1)?;
        let (mut at, from) = self.starts[n];
        let mut c = Cursor::new(&self.data[from..]);
        for _ in 0..STEP {
            let v = c.varint().ok()?; // The end of the last step.
            at += (v >> 1) as i64;
            if at >= id {
                return (at == id).then_some(v & 1 == 1);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_was_put_in_and_nothing_else() {
        let mut ids = Ids::default();
        let list: Vec<i64> = (0..1000).map(|i| i * i * 7 + 5).collect();
        for id in &list {
            assert!(ids.push(*id, id % 3 == 0));
        }
        assert!(!ids.push(5, true));
        assert_eq!(ids.len, 1000);
        for id in 0..20_000 {
            let want = list.binary_search(&id).ok().map(|_| id % 3 == 0);
            assert_eq!(ids.get(id), want, "{id}");
        }
        assert_eq!(ids.get(i64::MAX), None);
        assert_eq!(Ids::default().get(1), None);
    }
}
