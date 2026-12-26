//! Storms and volcanoes: many small answers that are one.

use super::*;
use std::path::Path;

/// Real answers by a part of the address they came from.
fn answers(file: &str, of: &'static [&'static str]) -> Vec<(&'static str, Vec<u8>)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let data = std::fs::read(dir.join(file)).unwrap();
    let parts = data.split(|b| *b == crate::formats::NEXT).skip(1);
    let all: Vec<_> = of.iter().copied().zip(parts.map(<[u8]>::to_vec)).collect();
    assert_eq!(all.len(), of.len());
    all
}

fn serve(b: &Bench, all: Vec<(&'static str, Vec<u8>)>) {
    b.answers(move |g| match all.iter().find(|a| g.url.contains(a.0)) {
        Some(a) => Ok(reply(a.1.clone())),
        None => Err(NetError::Http(404)),
    });
}

const STORMS: &[&str] = &[
    "wtps31",
    "wtpn31",
    "wtio31",
    "wtnt23",
    "wtpa22",
    "eonet",
    "MapServer/7",
];

#[test]
fn storms_come_and_go() {
    let b = Bench::new(Mode::Online);
    let id = "tropical-cyclones";
    // 2026-12-10 03:30 UTC: one storm of the sample is on its way.
    b.time.store(1_796_873_400, SeqCst);
    let e = b.open();
    serve(&b, answers("cyclones.txt", STORMS));
    let r = e.sync(id, "manual").unwrap();
    assert_eq!(r.state, RunState::Done, "{r:?}");
    let ids: Vec<String> = all(&e, id).into_keys().collect();
    // What was told of later is not known yet, what is older is over.
    for part in ["io062026", "io062026-behind", "io062026-ahead"] {
        assert!(ids.iter().any(|i| i == part), "{part}: {ids:?}");
    }
    assert!(
        ids.iter()
            .all(|i| !i.starts_with("ep") && !i.starts_with("wp"))
    );

    // The bulletins stay where they are for months, the storm does not.
    b.time.store(1_798_300_000, SeqCst);
    let r = e.sync(id, "manual").unwrap();
    assert_eq!(r.state, RunState::Done, "{r:?}");
    let s = e.source(id).unwrap();
    assert_eq!((s.current.unwrap().objects, s.status), (0, Status::Current));

    // Nothing at any address is not the same as no storms.
    b.pass(100_000);
    serve(&b, Vec::new());
    let r = e.sync(id, "manual").unwrap();
    assert_eq!(
        (r.state, r.error.as_deref()),
        (RunState::Failed, Some("http_404"))
    );
    // Neither is a page instead of a bulletin.
    b.pass(100_000);
    b.answers(|_| Ok(reply("<html>Sorry</html>")));
    let r = e.sync(id, "manual").unwrap();
    assert_eq!(r.error.as_deref(), Some("nothing_readable"));
    // And one address that fails may be the one with the storm.
    b.pass(100_000);
    b.answers(|g| match g.url.contains("wtps31") {
        true => Err(NetError::Timeout),
        false => Ok(reply("{\"events\":[]}")),
    });
    let r = e.sync(id, "manual").unwrap();
    assert_eq!(r.error.as_deref(), Some("timeout"));
}

#[test]
fn volcanoes_of_a_day() {
    let b = Bench::new(Mode::Online);
    let id = "erupting-volcanoes";
    // 2026-12-25 20:10 UTC.
    b.time.store(1_798_229_400, SeqCst);
    let e = b.open();
    let of = &[
        "fvau01",
        "fvfe01",
        "fvxx24",
        "fvak21.pawu.vaa",
        "fvag01",
        "fvxx04",
        "fvau03",
        "fvps01",
        "isigmet",
        "volcanoApi",
    ];
    serve(&b, answers("volcanic_ash.txt", of));
    let r = e.sync(id, "manual").unwrap();
    assert_eq!(r.state, RunState::Done, "{r:?}");
    let by = e.source(id).unwrap().by_category;
    let n = |c: &str| by.get(c).copied().unwrap_or(0);
    assert_eq!(
        [n("ash_high"), n("ash"), n("alert"), n("ended")],
        [1, 7, 1, 1]
    );
    assert_eq!(n("cloud"), n("ash_high") + n("ash"));
}

#[test]
fn cameras_of_one_service_do_not_wait_for_another() {
    const SERVICES: &[&str] = &["digitraffic", "tfl", "data.gov.hk", "data.gov.sg", "usgs"];
    let b = Bench::new(Mode::Online);
    let id = "public-cameras";
    let e = b.open();
    let of = |skip: &str| {
        let mut l = answers("cameras.txt", SERVICES);
        l.retain(|a| a.0 != skip);
        l
    };
    serve(&b, of(""));
    assert_eq!(e.sync(id, "manual").unwrap().state, RunState::Done);
    assert_eq!(all(&e, id).len(), 15);
    b.pass(100_000);
    let left = of("tfl");
    b.answers(move |g| match left.iter().find(|a| g.url.contains(a.0)) {
        Some(a) => Ok(reply(a.1.clone())),
        None => Err(NetError::Timeout),
    });
    assert_eq!(e.sync(id, "manual").unwrap().state, RunState::Done);
    assert_eq!(all(&e, id).len(), 12);
    // No service at all: what is known stays.
    b.pass(100_000);
    b.answers(|_| Err(NetError::Timeout));
    let r = e.sync(id, "manual").unwrap();
    assert_eq!(r.error.as_deref(), Some("timeout"));
    assert_eq!(all(&e, id).len(), 12);
}
