//! The state of a source, the table in part 3 of the contract. Only here.

use crate::model::Status;

pub struct Facts {
    /// When the installed version was last compared with the source.
    pub fetched: Option<i64>,
    pub fresh_for: u64,
    /// The last attempt did not reach data.
    pub failed: bool,
    /// Nobody updates it: air-gapped, stopped, or it came as a file or package.
    pub local: bool,
    pub now: i64,
}

pub fn status(f: &Facts) -> Status {
    let Some(fetched) = f.fetched else {
        return if f.failed {
            Status::Unavailable
        } else {
            Status::Empty
        };
    };
    // A clock that went back must not make data old: the age is below zero.
    let fresh = f.now.saturating_sub(fetched) <= i64::try_from(f.fresh_for).unwrap_or(i64::MAX);
    match (fresh, f.local, f.failed) {
        (true, true, _) => Status::Local,
        (true, false, _) => Status::Current,
        (false, false, true) => Status::Unavailable,
        (false, _, _) => Status::Stale,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table() {
        let s = |fetched, failed, local| {
            status(&Facts {
                fetched,
                fresh_for: 100,
                failed,
                local,
                now: 1000,
            })
        };
        assert_eq!(s(None, false, false), Status::Empty);
        assert_eq!(s(None, false, true), Status::Empty);
        assert_eq!(s(None, true, false), Status::Unavailable);
        assert_eq!(s(Some(900), false, false), Status::Current);
        assert_eq!(s(Some(900), true, false), Status::Current);
        assert_eq!(s(Some(900), false, true), Status::Local);
        assert_eq!(s(Some(899), false, false), Status::Stale);
        assert_eq!(s(Some(899), false, true), Status::Stale);
        assert_eq!(s(Some(899), true, false), Status::Unavailable);
        assert_eq!(s(Some(2000), false, false), Status::Current);
    }
}
