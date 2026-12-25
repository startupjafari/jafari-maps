//! Pictures, ready marks and opacity of classes, checked on real frames.

use geocore::{Class, FeatureId, Layer, SourceKind, TileId};
use geoformat::tile::{Tile, TileFeature, TileGeom, TileLayer, Value, keys};
use mapengine::camera::{Camera, Projection, World};
use mapengine::cover::Coverage;
use mapengine::overlay::{Overlay, OverlayKind, Styles};
use mapengine::picture::{Picture, Side};
use mapengine::prepare::prepare;
use mapengine::style::{SCENE, Theme};

mod common;
use common::Bench;

const SIDE: usize = 400;

fn at(px: &[u8], x: usize, y: usize) -> [u8; 3] {
    let i = (y * SIDE + x) * 4;
    [px[i], px[i + 1], px[i + 2]]
}

fn close(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 3)
}

fn land() -> [u8; 3] {
    let c = SCENE.land[0];
    [16, 8, 0].map(|s| (c >> s) as u8)
}

fn camera(zoom: f64) -> Camera {
    Camera {
        center: World::from_lnglat(68.0, 48.0),
        zoom,
        bearing: 0.0,
        pitch: 0.0,
    }
}

fn plain(rgba: [u8; 4]) -> Vec<u8> {
    rgba.repeat(256 * 256)
}

fn picture(min_zoom: u8, max_zoom: u8) -> Picture {
    Picture {
        data: Coverage {
            min: World::from_lnglat(60.0, 55.0),
            max: World::from_lnglat(76.0, 40.0),
            min_zoom,
            max_zoom,
        },
        detail: None,
        opacity: 1.0,
        fade: None,
        order: 0,
        night: false,
        poles: None,
        side: Side::Both,
    }
}

/// Draws until nothing is missing; `answer` gives picture tiles of `id`.
fn settle(b: &mut Bench, id: &str, mut answer: impl FnMut(TileId) -> Option<Vec<u8>>) -> usize {
    let mut asked = 0;
    for _ in 0..60 {
        b.frame(100.0);
        for t in b.engine.wanted().to_vec() {
            b.engine.tile_empty(t);
        }
        for t in b.engine.picture_wanted(id).to_vec() {
            asked += 1;
            assert!(b.engine.picture_ready(id, t, answer(t)));
        }
        if b.engine.idle() {
            return asked;
        }
    }
    panic!("the map never settles");
}

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];

#[test]
fn a_picture_fills_its_bounds_and_nothing_else() {
    for (projection, zoom, pitch) in [
        (Projection::Mercator, 3.4, 0.0),
        (Projection::Mercator, 3.2, 55.0),
        (Projection::Globe, 3.0, 0.0),
        (Projection::Mercator, 0.0, 0.0),
    ] {
        let mut b = Bench::new([400, 400], 1.0);
        b.engine.set_projection(projection);
        b.engine.jump(Camera {
            pitch,
            ..camera(zoom)
        });
        // The first zoom is deeper than a view of the world needs.
        b.engine.set_picture("rain", Some(picture(1, 5)), true);
        settle(&mut b, "rain", |_| Some(plain(RED)));
        let px = b.picture();
        let view = b.engine.view();
        let see = |lng, lat| {
            let p = view.project(World::from_lnglat(lng, lat)).unwrap();
            at(&px, p[0] as usize, p[1] as usize)
        };
        for (lng, lat) in [(62.5, 48.0), (73.5, 48.0), (68.0, 43.5), (68.0, 52.0)] {
            assert_eq!(see(lng, lat), [255, 0, 0], "{projection:?} {pitch}");
        }
        assert_ne!(see(57.0, 48.0), [255, 0, 0], "{projection:?} {pitch}");
        assert_ne!(see(79.0, 48.0), [255, 0, 0], "{projection:?} {pitch}");
    }
}

#[test]
fn a_picture_ends_softly_and_never_beyond_its_bounds() {
    let mut b = Bench::new([400, 400], 1.0);
    b.engine.jump(camera(3.4));
    let bare = {
        settle(&mut b, "rain", |_| None);
        b.picture()
    };
    b.engine.set_picture("rain", Some(picture(1, 5)), true);
    settle(&mut b, "rain", |_| Some(plain(RED)));
    let px = b.picture();
    let view = b.engine.view();
    let x = |lng| view.project(World::from_lnglat(lng, 48.0)).unwrap()[0] as usize;
    let red = |x| i32::from(at(&px, x, SIDE / 2)[0]);
    let (edge, inner) = (x(60.0), x(62.5));
    // Outside there is the map as it was: the edge invents nothing.
    for x in x(56.0)..edge {
        assert_eq!(at(&px, x, SIDE / 2), at(&bare, x, SIDE / 2), "{x}");
    }
    let steps: Vec<i32> = (edge..inner).map(red).collect();
    assert!(steps.windows(2).all(|w| w[1] >= w[0] - 2), "{steps:?}");
    // No step is the whole way from the map to the picture.
    assert!(steps.windows(2).all(|w| w[1] - w[0] < 60), "{steps:?}");
}

#[test]
fn a_picture_of_the_world_has_no_edge() {
    let mut b = Bench::new([400, 400], 1.0);
    let whole = Picture {
        data: Coverage {
            min: World { x: 0.0, y: 0.0 },
            max: World { x: 1.0, y: 1.0 },
            min_zoom: 0,
            max_zoom: 3,
        },
        ..picture(0, 3)
    };
    b.engine.jump(Camera {
        center: World::from_lnglat(180.0, 0.0),
        ..camera(3.0)
    });
    b.engine.set_picture("sky", Some(whole), true);
    settle(&mut b, "sky", |_| Some(plain(RED)));
    let px = b.picture();
    // The line of dates is in the middle.
    assert!((0..SIDE).all(|x| at(&px, x, SIDE / 2) == [255, 0, 0]));
}

#[test]
fn disputed_borders_are_dashed_only_on_request() {
    let border = |y: i32, attrs: Vec<(String, Value)>| TileFeature {
        id: FeatureId::new(SourceKind::Other, y as u64),
        class: Class::COUNTRY_BORDER,
        geom: TileGeom::Line,
        parts: vec![vec![[0, y], [4096, y]]],
        attrs,
    };
    let tile = Tile {
        layers: vec![TileLayer {
            layer: Layer::Boundary,
            features: vec![
                border(1500, vec![]),
                border(2500, vec![(keys::DISPUTED.into(), Value::Int(1))]),
            ],
        }],
    };
    let mut b = Bench::new([400, 400], 1.0);
    b.engine.jump(Camera {
        center: World { x: 0.5, y: 0.5 },
        ..camera(0.0)
    });
    b.frame(16.0);
    let root = TileId { z: 0, x: 0, y: 0 };
    b.engine
        .tile_ready(root, prepare(0, &tile), tile.to_blob().unwrap());
    // Pixels of a line that look like the land around it.
    let gaps = |b: &mut Bench, y: usize| {
        for _ in 0..30 {
            b.frame(100.0);
        }
        let px = b.picture();
        let row = (200.0 + (y as f64 - 2048.0) / 8.0) as usize;
        (20..380)
            .filter(|&x| (row - 1..=row + 1).all(|r| close(at(&px, x, r), at(&px, x, row - 20))))
            .count()
    };
    assert_eq!((gaps(&mut b, 1500), gaps(&mut b, 2500)), (0, 0));
    b.engine.set_disputed_dashed(true);
    assert_eq!(gaps(&mut b, 1500), 0);
    assert!(gaps(&mut b, 2500) > 60);
    b.engine.set_disputed_dashed(false);
    assert_eq!(gaps(&mut b, 2500), 0);
}

#[test]
fn deep_zooms_stretch_the_last_tile() {
    let mut b = Bench::new([400, 400], 1.0);
    b.engine.jump(camera(18.0));
    b.engine.set_picture("p", Some(picture(3, 6)), true);
    // The left half of a tile is red; its middle is where the camera is.
    let id = TileId { z: 6, x: 44, y: 22 };
    let world = World {
        x: (f64::from(id.x) + 0.5) / 64.0,
        y: (f64::from(id.y) + 0.5) / 64.0,
    };
    b.engine.jump(Camera {
        center: world,
        ..camera(18.0)
    });
    let half: Vec<u8> = (0..256 * 256)
        .flat_map(|i| if i % 256 < 128 { RED } else { GREEN })
        .collect();
    let mut seen = Vec::new();
    settle(&mut b, "p", |t| {
        seen.push(t);
        Some(half.clone())
    });
    assert!(
        seen.iter().all(|t| t.z <= 6) && seen.contains(&id),
        "{seen:?}"
    );
    // One texel is 8192 pixels wide: only its colour in the middle is known.
    let c = at(&b.picture(), 200, 200);
    assert!(c[0].abs_diff(128) < 4 && c[1].abs_diff(128) < 4, "{c:?}");
    // The layer is not asked for when the whole world is seen at once.
    b.engine.set_picture("p", Some(picture(9, 12)), true);
    b.engine.jump(camera(4.0));
    assert_eq!(settle(&mut b, "p", |_| None), 0);
}

#[test]
fn others_stand_in_for_missing_tiles() {
    let mut b = Bench::new([400, 400], 1.0);
    b.engine.jump(camera(4.0));
    b.engine.set_picture("p", Some(picture(2, 8)), true);
    settle(&mut b, "p", |_| Some(plain(RED)));
    let middle = |b: &Bench| at(&b.picture(), 200, 200);
    for zoom in [5.0, 6.0, 3.0, 2.0] {
        b.engine.jump(camera(zoom));
        b.frame(16.0);
        assert!(!b.engine.picture_wanted("p").is_empty(), "{zoom}");
        assert_eq!(middle(&b), [255, 0, 0], "{zoom}");
    }
    // Known to be empty is not the same as missing.
    b.engine.jump(camera(5.0));
    settle(&mut b, "p", |_| None);
    assert_eq!(middle(&b), land());
}

#[test]
fn new_contents_replace_old_ones_without_a_gap() {
    let mut b = Bench::new([400, 400], 1.0);
    b.engine.jump(camera(4.0));
    b.engine.set_picture("p", Some(picture(2, 8)), true);
    settle(&mut b, "p", |_| Some(plain(RED)));
    // Opacity alone asks for nothing.
    let mut p = picture(2, 8);
    p.opacity = 0.5;
    b.engine.set_picture("p", Some(p), false);
    assert_eq!(settle(&mut b, "p", |_| None), 0);
    let half = land().map(|v| v / 2);
    let c = at(&b.picture(), 200, 200);
    assert!(close(c, [half[0] + 128, half[1], half[2]]), "{c:?}");
    b.engine.set_picture("p", Some(picture(2, 8)), true);
    b.frame(16.0);
    assert_eq!(at(&b.picture(), 200, 200), [255, 0, 0]);
    let mut old = Bench::new([400, 400], 1.0);
    std::mem::swap(&mut old, &mut b);
    // Nothing came: what is old must go.
    old.engine.expire_picture("p");
    old.frame(16.0);
    assert_eq!(at(&old.picture(), 200, 200), land());
    settle(&mut old, "p", |_| Some(plain(GREEN)));
    assert_eq!(at(&old.picture(), 200, 200), [0, 255, 0]);
    // A tile of a layer that is gone changes nothing.
    old.engine.set_picture("p", None, false);
    let t = TileId { z: 5, x: 22, y: 11 };
    assert!(old.engine.picture_ready("p", t, Some(plain(RED))));
    old.frame(16.0);
    assert_eq!(at(&old.picture(), 200, 200), land());
}

#[test]
fn transparent_pixels_leave_no_rim_and_bad_sizes_are_refused() {
    let mut b = Bench::new([400, 400], 1.0);
    b.engine.jump(camera(4.9));
    b.engine.set_theme(Theme::Light);
    b.engine.set_picture("p", Some(picture(0, 0)), true);
    // White next to transparent black, stretched 16 times.
    let stripes: Vec<u8> = (0..256 * 256)
        .flat_map(|i| if i % 2 == 0 { [255; 4] } else { [0; 4] })
        .collect();
    settle(&mut b, "p", |_| Some(stripes.clone()));
    let px = b.picture();
    let darkest = (100..300).map(|x| at(&px, x, 200)[0]).min().unwrap();
    assert!(darkest >= (SCENE.land[1] >> 16) as u8, "{darkest}");
    let t = TileId { z: 0, x: 0, y: 0 };
    for bad in [vec![0; 12], vec![1; 4 * 1025 * 1025], vec![1, 2, 3]] {
        assert!(!b.engine.picture_ready("p", t, Some(bad)));
    }
}

#[test]
fn pictures_leave_when_memory_is_short() {
    let mut b = Bench::new([400, 400], 1.0);
    b.engine.jump(camera(5.0));
    b.engine.set_picture("p", Some(picture(2, 9)), true);
    settle(&mut b, "p", |_| Some(plain(RED)));
    let full = b.engine.gpu_bytes();
    b.engine.budget = 1;
    b.engine.jump(Camera {
        center: World::from_lnglat(10.0, 10.0),
        ..camera(5.0)
    });
    b.frame(16.0);
    b.frame(16.0);
    assert!(b.engine.gpu_bytes() + 256 * 1024 < full);
    assert!(b.engine.picture_wanted("p").is_empty(), "out of its bounds");
}

fn points(coords: Vec<World>) -> Overlay {
    Overlay {
        kind: OverlayKind::Points,
        parts: vec![coords],
        polygons: vec![],
        color: [0.0, 0.0, 1.0, 1.0],
        width: 40.0,
        outline_color: [1.0; 4],
        outline: 0.0,
        order: 0,
    }
}

#[test]
fn marks_have_their_own_colours_sizes_and_signs() {
    use mapengine::icons::Icon;
    let mut b = Bench::new([400, 400], 1.0);
    b.engine.jump(camera(10.0));
    let c = camera(10.0).center;
    let step = 100.0 / (512.0 * 1024.0);
    let place = |i: f64| World {
        x: c.x + step * i,
        ..c
    };
    let list = vec![place(-1.0), place(0.0), place(1.0)];
    b.engine.set_overlay("m", Some(points(list.clone())));
    b.engine.style_overlay(
        "m",
        Styles {
            counts: vec![1, 1, 55],
            colors: vec![
                [1.0, 0.0, 0.0, 1.0],
                [0.0, 1.0, 0.0, 1.0],
                [0.0, 0.0, 1.0, 1.0],
            ],
            widths: vec![40.0, 80.0, 40.0],
            icons: vec![None, Some(Icon::Dot), None],
            ink: [1.0; 4],
            ..Styles::default()
        },
    );
    settle(&mut b, "", |_| None);
    let px = b.picture();
    assert_eq!(at(&px, 100, 200), [255, 0, 0]);
    assert_eq!(at(&px, 200, 235), [0, 255, 0], "twice as large");
    assert_eq!(at(&px, 200, 200), [255, 255, 255], "the sign");
    let ink = |y| (285..316).filter(|x| at(&px, *x, y)[0] > 200).count();
    let white: usize = (190..210).map(ink).sum();
    assert!(white > 10, "the number: {white}");
    // Replacing the layer needs one frame and shows no other one.
    b.engine.set_overlay("m", Some(points(list)));
    assert!(b.engine.needs_frame());
    b.frame(16.0);
    assert_eq!(at(&b.picture(), 100, 200), [0, 0, 255]);
    assert!(!b.engine.needs_frame());
}

const ID: TileId = TileId {
    z: 14,
    x: 11692,
    y: 6011,
};

/// A river with many joints, and a lake on the right.
fn water() -> Tile {
    let feature = |i, class, geom, points| TileFeature {
        id: FeatureId::new(SourceKind::Way, i),
        class,
        geom,
        parts: vec![points],
        attrs: vec![],
    };
    let bends = (0..60).map(|i| [500 + i * 25, 2048 + (i % 2) * 6]);
    Tile {
        layers: vec![
            TileLayer {
                layer: Layer::Waterway,
                features: vec![feature(1, Class::RIVER, TileGeom::Line, bends.collect())],
            },
            TileLayer {
                layer: Layer::Water,
                features: vec![feature(
                    2,
                    Class::LAKE,
                    TileGeom::Polygon,
                    vec![[3000, 0], [4000, 0], [4000, 4000], [3000, 4000]],
                )],
            },
        ],
    }
}

#[test]
fn hidden_classes_are_not_drawn_and_not_found() {
    let mut b = Bench::new([400, 400], 1.0);
    let n = f64::from(1u32 << 14);
    b.engine.jump(Camera {
        center: World {
            x: (f64::from(ID.x) + 0.5) / n,
            y: (f64::from(ID.y) + 0.5) / n,
        },
        ..camera(14.0)
    });
    b.frame(16.0);
    let blob = water().to_blob().unwrap();
    b.engine.tile_ready(ID, prepare(14, &water()), blob);
    settle(&mut b, "", |_| None);
    let (river, lake) = ([100usize, 200usize], [350usize, 100usize]);
    let found = |b: &mut Bench, p: [usize; 2]| {
        let q = b.engine.query(p.map(|v| v as f64), 2.0);
        q.first().map(|f| f.class)
    };
    let px = b.picture();
    let solid = at(&px, river[0], river[1]);
    assert_ne!(solid, land());
    assert_eq!(found(&mut b, river), Some(Class::RIVER));
    b.engine.set_class_opacity(Class::RIVER, 0.5);
    b.engine.set_class_opacity(Class::LAKE, 0.0);
    // Answers follow at once, before the next frame.
    assert_eq!(found(&mut b, lake), None);
    settle(&mut b, "", |_| None);
    let px = b.picture();
    assert_eq!(at(&px, lake[0], lake[1]), land());
    let mean = [0, 1, 2].map(|i| ((u16::from(solid[i]) + u16::from(land()[i])) / 2) as u8);
    // Joints are not covered twice.
    let row: Vec<[u8; 3]> = (80..185).map(|x| at(&px, x, river[1])).collect();
    let far = row.iter().filter(|c| !close(**c, mean)).count();
    assert!(far <= row.len() / 20, "{far} differ from {mean:?}: {row:?}");
    assert_eq!(found(&mut b, river), Some(Class::RIVER));
    b.engine.set_class_opacity(Class::RIVER, 0.0);
    assert_eq!(found(&mut b, river), None);
    b.engine.set_class_opacity(Class::LAKE, 1.0);
    settle(&mut b, "", |_| None);
    assert_eq!(found(&mut b, lake), Some(Class::LAKE));
}

#[test]
fn a_divider_shows_each_picture_on_its_side() {
    for (projection, zoom, bearing, pitch) in [
        (Projection::Mercator, 3.4, 0.0, 0.0),
        (Projection::Mercator, 3.4, 30.0, 55.0),
        (Projection::Globe, 3.0, 0.0, 0.0),
    ] {
        let mut b = Bench::new([400, 400], 1.0);
        b.engine.set_projection(projection);
        b.engine.jump(Camera {
            bearing,
            pitch,
            ..camera(zoom)
        });
        let sided = |side| Picture {
            side,
            ..picture(1, 5)
        };
        for (id, side, colour) in [("old", Side::Left, RED), ("new", Side::Right, GREEN)] {
            b.engine.set_picture(id, Some(sided(side)), true);
            settle(&mut b, id, |_| Some(plain(colour)));
        }
        // Without a divider the upper one covers the other.
        let whole = b.picture();
        let row = SIDE / 2;
        let inside = |x: &usize| [RED, GREEN].iter().any(|c| at(&whole, *x, row) == c[..3]);
        let seen: Vec<usize> = (0..SIDE).filter(inside).collect();
        assert!(seen.len() > 100 && seen.iter().all(|x| at(&whole, *x, row) == GREEN[..3]));

        for share in [0.5, 0.3751, 0.6] {
            b.engine.set_compare(Some(share));
            settle(&mut b, "old", |_| None);
            let px = b.picture();
            let border = (share * SIDE as f64).round() as usize;
            for y in [row - 20, row, row + 20] {
                // The software renderer may share the last pixel before it.
                let sharp = seen.iter().filter(|x| **x + 1 != border);
                for x in sharp.filter(|x| at(&whole, **x, y) == GREEN[..3]) {
                    let want = if *x < border { RED } else { GREEN };
                    assert_eq!(at(&px, *x, y), want[..3], "{projection:?} {share} {x} {y}");
                }
            }
            // The ground beside the pictures is the same on both sides.
            assert!((0..SIDE).all(|x| at(&px, x, 0) == at(&whole, x, 0)));
        }
        // Both ends, and back to where it was.
        for (share, colour) in [(0.0, GREEN), (1.0, RED)] {
            b.engine.set_compare(Some(share));
            b.frame(16.0);
            assert_eq!(at(&b.picture(), row, row), colour[..3]);
        }
        b.engine.set_compare(None);
        b.frame(16.0);
        assert!(b.picture() == whole);
        assert!(b.engine.idle());
    }
}

fn world(max_zoom: u8) -> Picture {
    Picture {
        data: Coverage {
            min: World { x: 0.0, y: 0.0 },
            max: World { x: 1.0, y: 1.0 },
            min_zoom: 0,
            max_zoom,
        },
        ..picture(0, max_zoom)
    }
}

/// Answers what is loaded ahead of any view.
fn load_ahead(b: &mut Bench, id: &str, rgba: [u8; 4]) -> usize {
    let list = b.engine.picture_ahead(id).to_vec();
    assert!(list.iter().all(|t| t.z <= 2), "{list:?}");
    for t in &list {
        assert!(b.engine.picture_ready(id, *t, Some(plain(rgba))));
    }
    list.len()
}

#[test]
fn a_fast_zoom_out_ends_on_a_whole_globe() {
    let mut b = Bench::new([400, 400], 1.0);
    b.engine.set_projection(Projection::Globe);
    b.engine.jump(camera(7.0));
    // Deeper only around the camera, as mosaics of a country are.
    let p = Picture {
        detail: Some(Coverage {
            max_zoom: 8,
            ..picture(0, 8).data
        }),
        ..world(5)
    };
    b.engine.set_picture("p", Some(p), true);
    let mut deep = 0;
    settle(&mut b, "p", |t| {
        deep += usize::from(t.z == 8);
        Some(plain(RED))
    });
    assert!(deep > 0, "the detail");
    // The view was complete without them, and they do not disturb it.
    assert_eq!(load_ahead(&mut b, "p", RED), 21);
    assert!(b.engine.idle());
    // Nothing of the next view has come yet.
    for zoom in [4.0, 2.5, 1.2, 0.0] {
        b.engine.jump(camera(zoom));
        b.frame(16.0);
        let px = b.picture();
        let view = b.engine.view();
        for (lng, lat) in [(68.0, 48.0), (68.0, 5.0), (20.0, 40.0), (110.0, 40.0)] {
            let Some(p) = view.project(World::from_lnglat(lng, lat)) else {
                continue;
            };
            let (x, y) = (p[0] as usize, p[1] as usize);
            if x < SIDE && y < SIDE {
                assert_eq!(at(&px, x, y), [255, 0, 0], "{zoom}: {lng} {lat}");
            }
        }
    }
    // They stay however little memory there is.
    b.engine.budget = 1;
    b.engine.jump(camera(7.0));
    b.frame(16.0);
    b.frame(16.0);
    assert!(b.engine.picture_ahead("p").is_empty());
    // ... until the layer is off.
    b.engine.set_overlay_opacity("p", 0.0);
    b.frame(16.0);
    b.frame(16.0);
    b.engine.set_overlay_opacity("p", 1.0);
    b.frame(16.0);
    assert_eq!(b.engine.picture_ahead("p").len(), 21);
}

#[test]
fn the_detail_ends_where_it_ends_and_its_holes_show_the_rest() {
    let mut b = Bench::new([400, 400], 1.0);
    b.engine.jump(Camera {
        // The edge of the last tile that has a part of the detail.
        center: World::from_lnglat(77.34375, 48.0),
        ..camera(7.0)
    });
    let p = Picture {
        detail: Some(Coverage {
            max_zoom: 8,
            ..picture(0, 8).data
        }),
        ..world(5)
    };
    b.engine.set_picture("p", Some(p), true);
    let east = |t: TileId| f64::from(t.x) / f64::from(1u32 << t.z) * 360.0 - 180.0;
    settle(&mut b, "p", |t| {
        assert!(t.z <= 5 || east(t) < 76.0, "{t:?}");
        Some(plain(if t.z > 5 { GREEN } else { RED }))
    });
    let px = b.picture();
    assert_eq!(at(&px, 100, 200), [0, 255, 0]);
    assert_eq!(at(&px, 300, 200), [255, 0, 0]);
    let mut b = Bench::new([400, 400], 1.0);
    b.engine.jump(camera(7.0));
    b.engine.set_picture("p", Some(p), true);
    settle(&mut b, "p", |t| (t.z <= 5).then(|| plain(RED)));
    assert_eq!(at(&b.picture(), 200, 200), [255, 0, 0]);
}

#[test]
fn a_picture_fades_with_the_zoom_in_the_same_frame() {
    let mut b = Bench::new([400, 400], 1.0);
    b.engine.jump(camera(7.0));
    let p = Picture {
        fade: Some([5.5, 6.5]),
        ..picture(0, 8)
    };
    b.engine.set_picture("p", Some(p), true);
    settle(&mut b, "p", |_| Some(plain(RED)));
    assert_eq!(at(&b.picture(), 200, 200), [255, 0, 0]);
    assert!(
        b.engine.picture_ahead("p").is_empty(),
        "never seen from afar"
    );
    b.engine.jump(camera(6.0));
    b.frame(16.0);
    let half = land().map(|v| v / 2);
    let c = at(&b.picture(), 200, 200);
    assert!(close(c, [half[0] + 128, half[1], half[2]]), "{c:?}");
    b.engine.jump(camera(5.5));
    b.frame(16.0);
    assert_eq!(at(&b.picture(), 200, 200), land());
    assert!(b.engine.picture_wanted("p").is_empty());
    // The other way round: only from afar, but ready before.
    let p = Picture {
        fade: Some([6.2, 4.6]),
        ..world(5)
    };
    b.engine.jump(camera(8.0));
    b.engine.set_picture("p", Some(p), true);
    b.frame(16.0);
    assert!(b.engine.picture_wanted("p").is_empty());
    assert_eq!(load_ahead(&mut b, "p", GREEN), 21);
    b.engine.jump(camera(1.2));
    b.frame(16.0);
    assert_eq!(at(&b.picture(), 200, 200), [0, 255, 0]);
}

#[test]
fn coarse_tiles_of_the_map_come_ahead_and_stay() {
    let mut b = Bench::new([400, 400], 1.0);
    b.engine.jump(camera(9.0));
    settle(&mut b, "", |_| None);
    let list = b.engine.ahead();
    assert_eq!(list.len(), 5, "{list:?}");
    assert_eq!(list[0].z, 0);
    let tile = Tile { layers: vec![] };
    for t in list {
        b.engine
            .tile_ready(t, prepare(t.z, &tile), tile.to_blob().unwrap());
    }
    assert!(b.engine.idle(), "nothing on the screen has changed");
    b.engine.budget = 1;
    for _ in 0..3 {
        b.engine.jump(camera(8.0));
        b.frame(16.0);
    }
    assert!(b.engine.ahead().is_empty());
    b.engine.jump(camera(1.2));
    b.frame(16.0);
    assert!(b.engine.wanted().is_empty(), "all of the globe is there");
}

#[test]
fn a_picture_of_the_world_reaches_the_poles_when_asked_to() {
    // The colour of the pole itself is its own.
    let poles = Some([[0.0, 1.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]]);
    for (lat, poles, middle) in [
        (90.0, poles, Some([0, 255, 0])),
        (-90.0, poles, Some([0, 0, 255])),
        (90.0, None, None),
    ] {
        let mut b = Bench::new([400, 400], 1.0);
        b.engine.set_projection(Projection::Globe);
        b.engine.jump(Camera {
            center: World::from_lnglat(20.0, lat),
            ..camera(0.5)
        });
        let picture = Picture { poles, ..world(3) };
        b.engine.set_picture("oval", Some(picture), true);
        settle(&mut b, "oval", |_| Some(plain(RED)));
        let px = b.picture();
        let y = if lat > 0.0 { -1.0 } else { 2.0 };
        let p = b.engine.view().project(World { x: 0.5, y }).unwrap();
        let (px0, py0) = (p[0], p[1]);
        let near = |a: [u8; 3], b: [u8; 3]| (0..3).all(|i| a[i].abs_diff(b[i]) < 12);
        assert!(
            middle.is_none_or(|m| near(at(&px, px0 as usize, py0 as usize), m)),
            "{lat}"
        );
        // Between them only the two colours, and all of the ground covered.
        let bare = (0..400)
            .flat_map(|x| (0..400).map(move |y| (x, y)))
            .filter(|&(x, y)| (x as f64 - px0).hypot(y as f64 - py0) < 12.0)
            .filter(|&(x, y)| {
                let sum: u32 = at(&px, x, y).iter().map(|v| u32::from(*v)).sum();
                !(248..=262).contains(&sum)
            })
            .count();
        assert_eq!(bare == 0, middle.is_some(), "{lat}: {bare} points");
    }
}
