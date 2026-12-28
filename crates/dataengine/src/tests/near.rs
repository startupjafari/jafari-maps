//! Deeper pictures of any place, asked for one by one.

use super::*;

/// The world to the zoom 1 and a corner of it to 3.
fn world(id: &str) -> Definition {
    let mut d = raster(id);
    d.bbox = [-180.0, -85.0, 180.0, 85.0];
    let r = d.request.as_mut().unwrap();
    r.urls = vec!["https://example.org/{day}/{z}/{x}/{y}.png".into()];
    r.window = Some("1d".into());
    let r = d.raster.as_mut().unwrap();
    (r.min_zoom, r.max_zoom) = (0, 1);
    r.detail = Some(definition::Detail {
        bbox: [60.0, 40.0, 80.0, 50.0],
        max_zoom: 3,
    });
    d
}

/// Addresses since the last time.
fn asked(b: &Bench) -> Vec<String> {
    let mut log = lock(&b.net.log);
    log.drain(..).map(|g| g.url).collect()
}

fn ready(b: &Bench) -> (Arc<Engine>, u64) {
    let e = b.open();
    e.add(world("a")).unwrap();
    e.update("a", on()).unwrap();
    b.answers(|_| Ok(reply(picture([1, 2, 3, 255]))));
    e.sync("a", "manual").unwrap();
    let v = e.source("a").unwrap().current.unwrap().version;
    asked(b);
    (e, v)
}

#[test]
fn a_tile_of_another_place_is_asked_for_once_and_kept() {
    let b = Bench::new(Mode::Online);
    let (e, v) = ready(&b);
    assert!(e.source("a").unwrap().anywhere);
    // South America: not in the pyramid.
    let far = (3, 2, 4);
    assert!(e.picture("a", v, far).unwrap().is_none());
    let p = e.near("a", v, far).unwrap().unwrap();
    assert_eq!((p.media, p.bytes), ("image/png", picture([1, 2, 3, 255])));
    // Of the day of the version, whatever day it is now.
    let day = time::date(p.at.unwrap());
    b.pass(3 * 86_400);
    e.near("a", v, (3, 2, 5)).unwrap();
    e.near("a", v, far).unwrap();
    let came = asked(&b);
    assert_eq!(
        came,
        [
            format!("https://example.org/{day}/3/2/4.png"),
            format!("https://example.org/{day}/3/2/5.png")
        ]
    );
    // Neither deeper nor what the pyramid has.
    assert!(e.near("a", v, (4, 2, 4)).unwrap().is_none());
    assert!(e.near("a", v, (1, 0, 0)).unwrap().is_none());
    assert!(asked(&b).is_empty());
}

#[test]
fn nothing_there_is_kept_and_a_failure_is_not() {
    let b = Bench::new(Mode::Online);
    let (e, v) = ready(&b);
    b.answers(|_| Err(NetError::Http(404)));
    assert!(e.near("a", v, (3, 2, 4)).unwrap().is_none());
    assert!(e.near("a", v, (3, 2, 4)).unwrap().is_none());
    assert_eq!(asked(&b).len(), 1);
    b.answers(|_| Err(NetError::Connect));
    assert!(e.near("a", v, (3, 2, 5)).is_err());
    // Not at once again.
    assert!(e.near("a", v, (3, 2, 5)).is_err());
    assert_eq!(asked(&b).len(), 1);
}

#[test]
fn without_a_network_or_switched_off_nothing_is_asked() {
    let b = Bench::new(Mode::Online);
    let (e, v) = ready(&b);
    e.update(
        "a",
        Patch {
            enabled: Some(false),
            ..Patch::default()
        },
    )
    .unwrap();
    assert!(!e.source("a").unwrap().anywhere);
    assert!(e.near("a", v, (3, 2, 4)).unwrap().is_none());
    assert!(asked(&b).is_empty());
}
