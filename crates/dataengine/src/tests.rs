//! The engine as a whole, on real files with a network of the tests.

mod bulletins;
mod cells;
mod files;
mod live;
mod near;
mod pictures;
mod runs;
mod versions;

use crate::net::NetError;
use crate::store::lock;
use crate::testing::*;
use crate::*;
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::Barrier;
use std::sync::atomic::Ordering::SeqCst;
use std::time::{Duration, Instant};

fn all(e: &Engine, id: &str) -> BTreeMap<String, Object> {
    let q = Query {
        limit: 1_000_000,
        ..Query::default()
    };
    let (o, n) = e.query(id, &q).unwrap();
    assert_eq!(o.len() as u64, n);
    o.into_iter().map(|o| (o.id.clone(), o)).collect()
}

fn until(what: &str, f: impl Fn() -> bool) {
    let start = Instant::now();
    while !f() {
        assert!(start.elapsed() < Duration::from_secs(20), "no {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn code(e: Error) -> String {
    match e {
        Error::Blocked(c) => c.into(),
        e => format!("{e:?}"),
    }
}

fn on() -> Patch {
    Patch {
        enabled: Some(true),
        ..Patch::default()
    }
}

fn numbers(e: &Engine) -> Vec<u64> {
    let all = e.versions("a").unwrap();
    all.iter().map(|v| v.version).collect()
}
