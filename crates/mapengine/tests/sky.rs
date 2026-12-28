//! The sky, the night and the globe that turns by itself.

use mapengine::camera::{Camera, Projection, World};
use mapengine::cover::Coverage;
use mapengine::effects::Profile;
use mapengine::effects::sky::{SkyLook, Star};
use mapengine::picture::{Picture, Side};

mod common;
use common::Bench;

const SIDE: usize = 300;
/// Noon over 60° E, and midnight there; the days of an equinox.
const NOON: f64 = 1_773_993_600.0;
const MIDNIGHT: f64 = NOON + 12.0 * 3600.0;

fn settle(b: &mut Bench) {
    for _ in 0..100 {
        b.frame(20.0);
        for id in b.engine.wanted().to_vec() {
            b.engine.tile_empty(id);
        }
        for t in b.engine.picture_wanted("lights").to_vec() {
            // All of it shines.
            b.engine.picture_ready("lights", t, Some(vec![200; 4]));
        }
        if b.engine.idle() {
            return;
        }
    }
    panic!("the map never settles");
}

fn globe(zoom: f64) -> Bench {
    let mut b = Bench::new([SIDE as u32; 2], 1.0);
    b.engine.set_projection(Projection::Globe);
    b.engine.jump(Camera {
        center: World::from_lnglat(60.0, 0.0),
        zoom,
        ..Camera::default()
    });
    settle(&mut b);
    b
}

fn light(b: &Bench, x: usize, y: usize) -> u32 {
    let px = b.picture();
    let i = (y * SIDE + x) * 4;
    px[i..i + 3].iter().map(|v| u32::from(*v)).sum()
}

fn lng(b: &Bench) -> f64 {
    b.engine.camera().center.to_lnglat().0
}

const MID: usize = SIDE / 2;

fn lights() -> Picture {
    Picture {
        data: Coverage {
            min: World { x: 0.0, y: 0.0 },
            max: World { x: 1.0, y: 1.0 },
            min_zoom: 0,
            max_zoom: 3,
        },
        detail: None,
        opacity: 1.0,
        fade: None,
        order: 0,
        night: true,
        poles: None,
        side: Side::Both,
    }
}

#[test]
fn the_sky_leaves_no_trace() {
    let mut b = globe(1.0);
    let (before, bytes) = (b.picture(), b.engine.gpu_bytes());
    b.engine.set_sky(Some(SkyLook {
        haze: true,
        stars: true,
    }));
    b.engine.set_stars(vec![Star {
        ascension: 0.0,
        declination: 0.0,
        magnitude: 0.0,
        tint: 0.0,
    }]);
    b.engine.set_moment(MIDNIGHT, true);
    settle(&mut b);
    assert!(b.picture() != before);
    assert!(b.engine.gpu_bytes() > bytes && b.engine.gpu_bytes() < bytes + 200_000);
    assert!(!b.engine.needs_frame(), "nothing of it moves");

    b.engine.set_sky(None);
    b.engine.set_moment(0.0, false);
    settle(&mut b);
    assert!(b.picture() == before);
    assert_eq!(b.engine.gpu_bytes(), bytes);
    assert!(!b.engine.needs_frame());
}

#[test]
fn it_is_dark_where_the_sun_is_down() {
    let mut b = globe(1.0);
    b.engine.set_theme(mapengine::style::Theme::Light);
    settle(&mut b);
    let plain = light(&b, MID, MID);
    b.engine.set_sky(Some(SkyLook::default()));
    let at = |b: &mut Bench, t| {
        b.engine.set_moment(t, true);
        settle(b);
        light(b, MID, MID)
    };
    assert_eq!(at(&mut b, NOON), plain, "the day changes nothing");
    let night = at(&mut b, MIDNIGHT);
    assert!(night * 4 < plain, "{night} of {plain}");
    // Six hours before midnight the Sun goes down: the west is lit.
    at(&mut b, MIDNIGHT - 6.0 * 3600.0);
    let (west, east) = (light(&b, MID - 60, MID), light(&b, MID + 60, MID));
    assert!(west > east * 2, "{west} {east}");
    // On the plane the night is milder.
    b.engine.set_projection(Projection::Mercator);
    let flat = at(&mut b, MIDNIGHT);
    assert!(flat > night * 2 && flat < plain * 3 / 4, "{flat}");
}

#[test]
fn stars_stand_where_the_catalogue_says() {
    let mut b = globe(0.0);
    b.engine.set_sky(Some(SkyLook {
        haze: false,
        stars: true,
    }));
    b.engine.set_moment(NOON, false);
    settle(&mut b);
    let empty = b.picture();
    // The camera looks along the axis from 60° E: what stands over 240° E is
    // behind the globe, a little north of that beside it.
    let over = (mapengine::sun::sidereal(NOON) + 240.0).rem_euclid(360.0) as f32;
    let star = |declination, magnitude| Star {
        ascension: over,
        declination,
        magnitude,
        tint: 0.0,
    };
    let found = |b: &mut Bench, s| {
        b.engine.set_stars(vec![s]);
        settle(b);
        let px = b.picture();
        let i = (0..SIDE * SIDE).max_by_key(|i| px[i * 4].abs_diff(empty[i * 4]))?;
        (px[i * 4].abs_diff(empty[i * 4]) > 40).then_some([i % SIDE, i / SIDE])
    };
    assert_eq!(found(&mut b, star(0.0, 0.0)), None, "behind the Earth");
    let [x, y] = found(&mut b, star(14.0, 0.0)).expect("over it");
    let d = 150.0 / (0.62f64 / 2.0).tan();
    let up = 150.0 - d * 14f64.to_radians().tan();
    assert!(
        x.abs_diff(150) <= 1 && (y as f64 - up).abs() <= 1.5,
        "{x} {y} {up}"
    );
    assert_eq!(
        found(&mut b, star(14.0, 5.0)),
        None,
        "too faint for this profile"
    );
    b.engine.set_profile(Profile::Ultra);
    assert!(found(&mut b, star(14.0, 5.0)).is_some());
    // The weakest devices keep the usual sky.
    b.engine.set_profile(Profile::Performance);
    b.engine.set_stars(vec![star(14.0, 0.0)]);
    settle(&mut b);
    let usual = b.picture();
    b.engine.set_sky(None);
    settle(&mut b);
    assert!(b.picture() == usual);
}

#[test]
fn lights_shine_only_at_night() {
    let mut b = globe(1.0);
    b.engine.set_picture("lights", Some(lights()), true);
    b.frame(20.0);
    assert!(b.engine.picture_wanted("lights").is_empty(), "no Sun");
    let plain = light(&b, MID, MID);
    b.engine.set_sky(Some(SkyLook::default()));
    b.engine.set_moment(NOON, true);
    settle(&mut b);
    assert_eq!(light(&b, MID, MID), plain);
    b.engine.set_moment(MIDNIGHT, true);
    settle(&mut b);
    assert!(light(&b, MID, MID) > 400);
}

#[test]
fn the_globe_turns_while_the_map_is_idle() {
    let mut b = globe(1.0);
    b.engine.set_spin(10.0);
    assert!(b.engine.needs_frame());
    b.frame(0.0);
    let from = lng(&b);
    for _ in 0..50 {
        b.frame(20.0);
        for id in b.engine.wanted().to_vec() {
            b.engine.tile_empty(id);
        }
        assert!(b.engine.moving() && b.engine.ambient() && b.engine.needs_frame());
        assert!(!b.engine.changing(), "only the background wants frames");
    }
    assert!((from - lng(&b) - 10.0).abs() < 1e-6, "{from} {}", lng(&b));

    // Nobody looks: it stands, and goes on afterwards.
    b.engine.set_background(false);
    settle(&mut b);
    let stands = lng(&b);
    b.frame(20.0);
    assert!(!b.engine.needs_frame() && !b.engine.moving() && lng(&b) == stands);
    b.engine.set_background(true);
    b.frame(20.0);
    assert!(lng(&b) < stands);

    // A hand on the map ends it for good.
    b.engine.drag([100.0, 100.0], [101.0, 100.0]);
    assert_eq!(b.engine.spin(), 0.0);
    settle(&mut b);
    assert!(!b.engine.needs_frame());

    for stop in [
        (|b| b.engine.set_reduced_motion(true)) as fn(&mut Bench),
        |b| {
            b.engine.set_reduced_motion(false);
            b.engine.set_profile(Profile::Performance);
        },
        |b| {
            b.engine.set_profile(Profile::Balanced);
            b.engine.set_projection(Projection::Mercator);
        },
    ] {
        b.engine.set_spin(10.0);
        stop(&mut b);
        settle(&mut b);
        assert!(!b.engine.needs_frame());
    }
}
