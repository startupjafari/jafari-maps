use super::*;
use dataengine::Object;
use dataengine::definition::Definition;
use serde_json::json;

const SOURCES: [(&str, &str); 2] = [
    (
        "usgs",
        include_str!("../../../../dataengine/sources/usgs-earthquakes.toml"),
    ),
    (
        "emsc",
        include_str!("../../../../dataengine/sources/emsc-earthquakes.toml"),
    ),
];
/// Real records: every pair of a month and everything near it.
const PAIRS: &str = include_str!("../../../../dataengine/tests/data/earthquake_pairs.csv");

fn rule(source: &str) -> SameEvent {
    let toml = SOURCES.iter().find(|s| s.0 == source).unwrap().1;
    let d: Definition = toml::from_str(toml).unwrap();
    d.same_event.unwrap()
}

fn made_of(sources: &[(&str, &SameEvent, &[Object])]) -> Same {
    let props = props(sources.iter().map(|s| s.1));
    let slim = |o: &Object| Sighting {
        id: o.id.clone(),
        geometry: o.geometry.clone(),
        names: Default::default(),
        category: o.category.clone(),
        observed: o.observed,
        until: o.until,
        numbers: props.iter().map(|p| o.props.get(*p)?.as_f64()).collect(),
    };
    let slim: Vec<Vec<Sighting>> = sources
        .iter()
        .map(|s| s.2.iter().map(slim).collect())
        .collect();
    let all = sources.iter().zip(&slim).map(|(s, o)| (s.0, s.1, &o[..]));
    Same::of(&all.collect::<Vec<_>>())
}

fn quake(id: &str, time: i64, at: [f64; 2], magnitude: f64) -> Object {
    serde_json::from_value(json!({
        "id": id, "geometry": {"type": "Point", "coordinates": at}, "observed": time,
        "category": if magnitude >= 4.0 { "m4" } else { "m3" }, "props": {"magnitude": magnitude},
    }))
    .unwrap()
}

fn real(source: &str) -> Vec<Object> {
    let rows = PAIRS.lines().skip(1).map(|l| l.split(',').collect());
    let own = rows.filter(|r: &Vec<&str>| r[0] == source);
    own.map(|r| {
        let time = r[2].parse::<jiff::Timestamp>().unwrap();
        let n = |i: usize| r[i].parse::<f64>().unwrap();
        quake(r[1], time.as_second(), [n(3), n(4)], n(6))
    })
    .collect()
}

fn same(usgs: &[Object], emsc: &[Object]) -> Same {
    let (u, e) = (rule("usgs"), rule("emsc"));
    made_of(&[("emsc", &e, emsc), ("usgs", &u, usgs)])
}

fn ids(s: &Same) -> Vec<(&str, &str)> {
    let two =
        |e: &'_ Vec<Member>| e.len() == 2 && &*e[0].source == "usgs" && &*e[1].source == "emsc";
    assert!(s.events.iter().all(two));
    s.events.iter().map(|e| (&*e[0].id, &*e[1].id)).collect()
}

fn all(source: &str) -> Peer {
    Peer {
        source: source.into(),
        categories: vec![],
        found: None,
    }
}

const P: [f64; 2] = [77.0, 43.0];

#[test]
fn real_catalogues() {
    let (usgs, emsc) = (real("usgs"), real("emsc"));
    assert_eq!(usgs.len(), 76);
    assert!(emsc.len() > 76, "with other events near them");
    let s = same(&usgs, &emsc);
    assert_eq!(s.events.len(), 76);
    // The farthest of the pairs, and one with another earthquake 55 s apart.
    for pair in [
        ("us6000uh6x", "20261209_0000152"),
        ("us6000uf2i", "20261125_0000173"),
        ("us6000udrm", "20261126_0000467"),
    ] {
        assert!(ids(&s).contains(&pair), "{pair:?}");
    }
    let on_map = [all("usgs"), all("emsc")];
    let shown = |source: &str, list: &[Object]| {
        let left = list
            .iter()
            .filter(|o| !s.repeats(source, &o.id, &on_map, 0));
        left.count()
    };
    assert_eq!(shown("usgs", &usgs), 76);
    assert_eq!(shown("emsc", &emsc), emsc.len() - 76);
    assert_eq!(s.repeated(&on_map[1], &on_map, 0), 76);
    assert_eq!(s.repeated(&on_map[0], &on_map, 0), 0);
    // The order of the records does not matter.
    let turn = |v: &[Object]| v.iter().rev().cloned().collect::<Vec<_>>();
    assert_eq!(ids(&same(&turn(&usgs), &turn(&emsc))), ids(&s));
}

#[test]
fn a_doubt_keeps_all() {
    let u = [quake("u", 1000, P, 4.4)];
    let one = quake("e", 1010, [77.9, 43.5], 2.9);
    assert_eq!(ids(&same(&u, std::slice::from_ref(&one))), [("u", "e")]);
    let mut without = one.clone();
    without.props.clear();
    let mut unknown = one.clone();
    unknown.observed = None;
    for far in [
        quake("e", 1011, P, 4.4),
        quake("e", 1000, [77.0, 43.91], 4.4),
        quake("e", 1000, P, 2.8),
        without,
        unknown,
    ] {
        assert!(
            same(&u, std::slice::from_ref(&far)).events.is_empty(),
            "{far:?}"
        );
    }
    // An aftershock 6 s later: whose record is the one of USGS?
    let after = quake("after", 1006, P, 3.1);
    assert!(same(&u, &[one.clone(), after]).events.is_empty());
    // Both sources have both: still apart, nothing is guessed.
    let two = |n: &str| [quake(n, 1000, P, 4.4), quake("later", 1005, P, 4.0)];
    assert!(same(&two("u"), &two("e")).events.is_empty());
}

#[test]
fn three_sources_and_chains() {
    let (a, mut b, mut c) = (rule("usgs"), rule("emsc"), rule("emsc"));
    (b.rank, c.rank) = (2, 3);
    let at = |id: &str, t| [quake(id, t, P, 4.0)];
    let of = |tb, tc| {
        made_of(&[
            ("c", &c, &at("3", tc)),
            ("a", &a, &at("1", 0)),
            ("b", &b, &at("2", tb)),
        ])
    };
    let s = of(5, 9);
    let order: Vec<&str> = s.events[0].iter().map(|m| &*m.source).collect();
    assert_eq!(order, ["a", "b", "c"]);
    assert_eq!(s.others("b", "2").count(), 2);
    // Without the first source on the map the second stands for it.
    assert!(!s.repeats("b", "2", &[all("b"), all("c")], 0));
    assert!(s.repeats("c", "3", &[all("b"), all("c")], 0));
    // The third agrees with the second only.
    assert!(of(8, 16).events.is_empty());
    // The stricter of two rules counts.
    b.within_seconds = 3;
    let s = made_of(&[("a", &a, &at("1", 0)), ("b", &b, &at("2", 5))]);
    assert!(s.events.is_empty());
}

#[test]
fn what_the_other_layer_does_not_show_is_shown_here() {
    let mut u = quake("u", 1000, P, 4.0);
    u.until = Some(2000);
    let s = same(&[u], &[quake("e", 1000, P, 3.9)]);
    let hidden = |peers: &[Peer], now| s.repeats("emsc", "e", peers, now);
    assert!(hidden(&[all("usgs"), all("emsc")], 0));
    assert!(!hidden(&[all("emsc")], 0), "one source is shown whole");
    assert!(!hidden(&[all("usgs")], 2000), "the other one is gone");
    let only = |c: &str| Peer {
        categories: vec![c.into()],
        ..all("usgs")
    };
    assert!(hidden(&[only("m4")], 0));
    assert!(!hidden(&[only("m3")], 0));
    let named = |id: &str| Peer {
        found: Some([id.to_owned()].into()),
        ..all("usgs")
    };
    assert!(hidden(&[named("u")], 0));
    assert!(!hidden(&[named("x")], 0));
}

#[test]
fn many_at_one_moment_end_soon() {
    let many = |n: &str| -> Vec<Object> {
        (0..4000)
            .map(|i| quake(&format!("{n}{i}"), 0, P, 4.0))
            .collect()
    };
    assert!(same(&many("u"), &many("e")).events.is_empty());
}

/// The files of a region and of the world and both answers of the API overlap.
#[test]
fn one_pixel_of_fire_is_one_event_whatever_gives_it() {
    let ids = [
        "firms-viirs-area",
        "firms-viirs",
        "firms-viirs-world-area",
        "firms-viirs-world",
    ];
    let of = |id: &&str| dataengine::builtin_source(id)?.same_event;
    let rules: Vec<SameEvent> = ids.iter().filter_map(of).collect();
    assert_eq!(rules.len(), ids.len());
    assert!(rules.is_sorted_by_key(|r| r.rank));
    // The pixel beside it, 400 m away, and the next pass are other ones.
    let seen = [
        quake("one", 1000, P, 1.0),
        quake("beside", 1000, [P[0] + 0.005, P[1]], 1.0),
        quake("later", 1000 + 6000, P, 1.0),
    ];
    let sources = ids.iter().zip(&rules).map(|(i, r)| (*i, r, &seen[..]));
    let s = made_of(&sources.collect::<Vec<_>>());
    assert_eq!(s.events.len(), 3);
    for e in &s.events {
        assert_eq!(e.iter().map(|m| &*m.source).collect::<Vec<_>>(), ids);
        assert!(e.iter().all(|m| m.id == e[0].id));
    }
}
