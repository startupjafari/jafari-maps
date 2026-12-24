//! Pixels of real frames, drawn without a window.

use geocore::{Class, FeatureId, Layer, SourceKind, TileId};
use geoformat::tile::{Tile, TileFeature, TileGeom, TileLayer, Value, keys};
use mapengine::camera::{Camera, Projection, World};
use mapengine::cover::Coverage;
use mapengine::prepare::prepare;
use mapengine::style::{SCENE, Theme};

mod common;
use common::Bench;

const ID: TileId = TileId {
    z: 14,
    x: 11692,
    y: 6011,
};

fn center() -> World {
    let n = f64::from(1u32 << 14);
    World {
        x: (f64::from(ID.x) + 0.5) / n,
        y: (f64::from(ID.y) + 0.5) / n,
    }
}

fn feature(
    i: u64,
    class: Class,
    geom: TileGeom,
    points: Vec<[i32; 2]>,
    attrs: &[(&str, i64)],
) -> TileFeature {
    TileFeature {
        id: FeatureId::new(SourceKind::Way, i),
        class,
        geom,
        parts: vec![points],
        attrs: attrs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), Value::Int(*v)))
            .collect(),
    }
}

/// Half water (west), a building in the middle of the east, a vertical road.
fn sample() -> Tile {
    Tile {
        layers: vec![
            TileLayer {
                layer: Layer::Water,
                features: vec![feature(
                    1,
                    Class::LAKE,
                    TileGeom::Polygon,
                    vec![[-128, -128], [2048, -128], [2048, 4224], [-128, 4224]],
                    &[],
                )],
            },
            TileLayer {
                layer: Layer::Road,
                features: vec![feature(
                    2,
                    Class::MOTORWAY,
                    TileGeom::Line,
                    vec![[3000, -128], [3000, 4224]],
                    &[],
                )],
            },
            TileLayer {
                layer: Layer::Building,
                features: vec![feature(
                    3,
                    Class::BUILDING,
                    TileGeom::Polygon,
                    vec![[2200, 1900], [2500, 1900], [2500, 2200], [2200, 2200]],
                    &[(keys::HEIGHT, 600)],
                )],
            },
        ],
    }
}

fn bench(camera: Camera) -> Bench {
    let mut b = Bench::new([400, 400], 1.0);
    b.engine.jump(camera);
    b.frame(16.0);
    settle(&mut b);
    b
}

fn settle(b: &mut Bench) {
    for _ in 0..50 {
        for id in b.engine.wanted().to_vec() {
            if id == ID {
                b.engine
                    .tile_ready(id, prepare(14, &sample()), sample().to_blob().unwrap());
            } else {
                b.engine.tile_empty(id);
            }
        }
        b.frame(100.0);
        if b.engine.idle() {
            return;
        }
    }
    panic!("the map never settles");
}

fn at(px: &[u8], x: usize, y: usize) -> u32 {
    let i = (y * 400 + x) * 4;
    u32::from(px[i]) << 16 | u32::from(px[i + 1]) << 8 | u32::from(px[i + 2])
}

fn flat() -> Camera {
    Camera {
        center: center(),
        zoom: 14.0,
        bearing: 0.0,
        pitch: 0.0,
    }
}

#[test]
fn shapes_land_on_the_right_pixels() {
    let mut b = bench(flat());
    let px = b.picture();
    // One tile unit is 1/8 of a pixel; the centre of the tile is at 200,200.
    assert_eq!(at(&px, 100, 100), 0x102a4c, "water");
    assert_eq!(at(&px, 197, 300), 0x102a4c, "water up to its edge");
    assert_eq!(at(&px, 203, 300), SCENE.land[0], "land");
    assert_eq!(at(&px, 200 + (3000 - 2048) / 8, 40), 0x6f9fe8, "road");
    assert_ne!(at(&px, 200 + 300 / 8, 200), SCENE.land[0], "building");
    b.engine.set_theme(Theme::Light);
    b.frame(16.0);
    assert_eq!(at(&b.picture(), 203, 300), SCENE.land[1]);
}

#[test]
fn nothing_is_drawn_at_rest() {
    let mut b = bench(flat());
    assert!(!b.engine.needs_frame());
    b.engine.jump(flat());
    assert!(!b.engine.needs_frame(), "the same camera is no change");
    let mut c = flat();
    c.zoom = 14.5;
    b.engine.ease(c, b.now, 300.0);
    let mut frames = 0;
    while b.engine.needs_frame() {
        b.frame(16.0);
        frames += 1;
        assert!(frames < 100);
    }
    assert!(frames > 15 && (b.engine.camera().zoom - 14.5).abs() < 1e-9);
}

#[test]
fn street_zoom_is_sharp_and_exact() {
    // The shore passes through the centre at every zoom.
    for zoom in [16.0, 19.3, 22.0] {
        let b = bench(Camera { zoom, ..flat() });
        let px = b.picture();
        assert_eq!(at(&px, 197, 390), 0x102a4c, "{zoom}");
        assert_eq!(at(&px, 202, 390), SCENE.land[0], "{zoom}");
    }
}

#[test]
fn buildings_rise_with_pitch_and_are_picked_by_their_walls() {
    let c = Camera {
        zoom: 16.0,
        pitch: 60.0,
        ..flat()
    };
    let mut b = bench(c);
    let view = b.engine.view();
    let n = f64::from(1u32 << 14) * 4096.0;
    let world = |x: f64, y: f64| World {
        x: (f64::from(ID.x) * 4096.0 + x) / n,
        y: (f64::from(ID.y) * 4096.0 + y) / n,
    };
    let foot = view.local(world(2350.0, 2050.0));
    let h = 60.0 / view.meters_per_pixel();
    let roof = view.project_raised(foot, h).unwrap();
    let hit = b.engine.query([roof[0], roof[1]], 0.0);
    assert_eq!(hit[0].class, Class::BUILDING);
    // Without height the same pixel shows the ground behind.
    b.engine.set_buildings_3d(false);
    settle(&mut b);
    assert!(
        b.engine
            .query([roof[0], roof[1]], 0.0)
            .iter()
            .all(|p| p.class != Class::BUILDING)
    );
}

#[test]
fn picking_finds_lines_and_areas() {
    let mut b = bench(flat());
    let at = |b: &mut Bench, x| b.engine.query([x, 300.0], 3.0).first().map(|p| p.class);
    assert_eq!(at(&mut b, 100.0), Some(Class::LAKE));
    assert_eq!(at(&mut b, 200.0 + 952.0 / 8.0), Some(Class::MOTORWAY));
    assert_eq!(at(&mut b, 260.0), None);
}

#[test]
fn a_parent_stands_in_until_the_tile_arrives() {
    let mut b = bench(flat());
    b.engine.jump(Camera {
        zoom: 15.0,
        ..flat()
    });
    b.frame(16.0);
    assert!(b.engine.wanted().is_empty(), "data ends at zoom 14");
    // Zooming out: the loaded child is shown in the place of its parent.
    b.engine.jump(Camera {
        zoom: 13.2,
        ..flat()
    });
    b.frame(16.0);
    assert!(!b.engine.wanted().is_empty());
    assert_eq!(at(&b.picture(), 190, 200), 0x102a4c);
}

#[test]
fn old_tiles_leave_when_memory_is_short() {
    let mut b = bench(flat());
    assert_eq!(b.engine.tile_count(), 1);
    b.engine.budget = 1;
    b.frame(16.0);
    assert_eq!(b.engine.tile_count(), 1, "visible tiles stay");
    let mut c = flat();
    c.center = World::from_lnglat(71.4, 51.1);
    b.engine.jump(c);
    b.frame(16.0);
    b.frame(16.0);
    assert_eq!(b.engine.tile_count(), 0);
}

#[test]
fn damaged_tiles_are_not_asked_for_again() {
    let mut b = Bench::new([400, 400], 1.0);
    b.engine.jump(flat());
    b.frame(16.0);
    assert!(b.engine.wanted().contains(&ID));
    assert!(b.engine.tile_blob(ID, vec![1, 2, 3]).is_err());
    b.frame(16.0);
    assert!(!b.engine.wanted().contains(&ID));
}

#[test]
fn the_globe_is_round() {
    let mut b = Bench::new([400, 400], 1.0);
    b.engine.set_projection(Projection::Globe);
    b.engine.jump(Camera {
        center: World::from_lnglat(67.0, 48.0),
        zoom: 0.5,
        bearing: 0.0,
        pitch: 0.0,
    });
    settle(&mut b);
    let view = b.engine.view();
    assert_eq!(view.globe, 1.0);
    let r = view.radius;
    assert!(r < 190.0, "{r}");
    let px = b.picture();
    // Dark space in the corners, no ground beyond the horizon.
    assert!(at(&px, 2, 2) != SCENE.land[0]);
    assert!(view.unproject([5.0, 5.0]).is_none());
    assert!(view.unproject([200.0, 200.0]).is_some());
}

#[test]
fn translucent_lines_do_not_darken_at_joints() {
    use mapengine::overlay::{Overlay, OverlayKind};
    let mut b = Bench::new([400, 400], 1.0);
    b.engine.jump(Camera {
        zoom: 14.0,
        center: World { x: 0.1, y: 0.1 },
        ..flat()
    });
    let s = 1.0 / (512.0 * 16384.0);
    let points = [
        (-150.0, 0.0),
        (-60.0, 60.0),
        (0.0, 0.0),
        (70.0, 80.0),
        (150.0, 0.0),
    ];
    let part = points
        .map(|(x, y)| World {
            x: 0.1 + x * s,
            y: 0.1 + y * s,
        })
        .to_vec();
    b.engine.set_overlay(
        "a",
        Some(Overlay {
            kind: OverlayKind::Line,
            parts: vec![part],
            polygons: Vec::new(),
            color: [1.0, 1.0, 1.0, 0.5],
            width: 24.0,
            outline_color: [0.0; 4],
            outline: 0.0,
            order: 0,
        }),
    );
    settle(&mut b);
    let px = b.picture();
    let body = at(&px, 100, 233);
    let brightest = (0..400 * 400).map(|i| u32::from(px[i * 4])).max().unwrap();
    assert!(brightest <= (body >> 16) + 2, "{brightest} {:x}", body);
    assert_eq!(
        at(&px, 200, 200) >> 16,
        body >> 16,
        "the joint is covered once"
    );
}

/// Every tile is water from edge to edge, so any other pixel is a hole.
fn sea(camera: Camera, projection: Projection) -> Bench {
    let world = Coverage {
        min: World { x: 0.0, y: 0.0 },
        max: World { x: 1.0, y: 1.0 },
        min_zoom: 0,
        max_zoom: 14,
    };
    let mut b = Bench::over([200, 120], 1.0, world);
    b.engine.set_projection(projection);
    b.engine.jump(camera);
    fill(&mut b);
    b
}

fn fill(b: &mut Bench) {
    let mut water = sample();
    water.layers.truncate(1);
    water.layers[0].features[0].class = Class::OCEAN;
    water.layers[0].features[0].parts =
        vec![vec![[-128, -128], [4224, -128], [4224, 4224], [-128, 4224]]];
    for _ in 0..50 {
        b.frame(100.0);
        for id in b.engine.wanted().to_vec() {
            b.engine
                .tile_ready(id, prepare(id.z, &water), water.to_blob().unwrap());
        }
        if b.engine.idle() {
            return;
        }
    }
    panic!("the map never settles");
}

/// Pixels that differ from the one in the corner.
fn holes(b: &Bench) -> usize {
    let px = b.picture();
    px.chunks(4).filter(|p| *p != &px[..4]).count()
}

/// The edge between two tiles may fall on the centre of a pixel, and each of them may say it is not its own.
#[test]
fn no_line_between_tiles_wherever_their_edge_falls() {
    let mut bad = Vec::new();
    let mut b = sea(flat(), Projection::Mercator);
    for zoom in 0..=16 {
        for part in [0.0, 0.5] {
            let zoom = f64::from(zoom) + part;
            let size = 512.0 * f64::exp2(zoom);
            // An edge of tiles of every zoom, and the one between two copies of the world.
            for (name, edge) in [("180", 1.0), ("usual", 0.5), ("quarter", 0.75)] {
                let mut n = 0;
                for i in -20..=20 {
                    let shift = 20.5 + f64::from(i) / 2048.0;
                    b.engine.jump(Camera {
                        center: World {
                            x: edge - shift / size,
                            y: 0.45,
                        },
                        zoom,
                        bearing: 0.0,
                        pitch: 0.0,
                    });
                    fill(&mut b);
                    n += usize::from(holes(&b) > 0);
                }
                if n > 0 {
                    bad.push((name, zoom, n));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

#[test]
fn no_line_between_tiles_of_a_tilted_or_turned_map_and_of_the_globe() {
    let mut bad = Vec::new();
    for projection in [Projection::Mercator, Projection::Globe] {
        let mut b = sea(flat(), projection);
        for zoom in [2.0, 4.3, 6.0, 9.5, 13.0, 16.0] {
            // The rim of the globe is not water.
            if projection == Projection::Globe && zoom < 4.0 {
                continue;
            }
            for (bearing, pitch) in [
                (0.0, 0.0),
                (0.0, 30.0),
                (90.0, 0.0),
                (90.0, 40.0),
                (37.0, 0.0),
                (45.0, 30.0),
                (180.0, 20.0),
            ] {
                for edge in [1.0, 0.5] {
                    let mut n = 0;
                    for i in 0..16 {
                        let shift = 0.5 + (f64::from(i) - 8.0) / 1024.0;
                        b.engine.jump(Camera {
                            center: World {
                                x: edge - shift / (512.0 * f64::exp2(zoom)),
                                y: 0.5 - 0.5 / (512.0 * f64::exp2(zoom)),
                            },
                            zoom,
                            bearing,
                            pitch,
                        });
                        fill(&mut b);
                        n += holes(&b);
                    }
                    if n > 0 {
                        bad.push((
                            projection == Projection::Globe,
                            zoom,
                            bearing,
                            pitch,
                            edge,
                            n,
                        ));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}
