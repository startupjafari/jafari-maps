//! A finished map against the overview of the world: is there land in the
//! open sea, or sea in the middle of a land? Nobody looks at two hundred
//! countries, and a hole in the ocean is as large as it is easy to miss.

use crate::coast::{Cover, OPEN, Prior, cover};
use crate::rings;
use crate::tiles::is_built;
use anyhow::{Context, Result};
use geocore::{BBox, Class, Coord, Layer, Polygon, TileId, WorldPoint};
use geoformat::tile::{self, EXTENT, Tile};
use geoformat::{BlobReader, Container, FileKind};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Cells of the check; at this zoom a coast is exact to some metres.
const ZOOM: u8 = 10;
/// Points looked at in a cell, in each direction.
const SIDE: i32 = 3;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Seas {
    /// Points compared.
    pub points: u64,
    /// Points of land where the overview has open sea.
    pub land_in_sea: u64,
    /// Points of sea where the overview has nothing but land.
    pub sea_on_land: u64,
    /// Kilometres where sea and land part exactly along the edge of a cell: no
    /// shore does that.
    #[serde(default)]
    pub straight: f64,
    /// Points that are wrong some kilometres from the shore of the overview.
    #[serde(default)]
    pub near: u64,
    /// Middles of cells with sea on land, with land in the sea for the most
    /// part, or with such an edge: land first, edges last; longitude, latitude.
    pub cells: Vec<[f64; 2]>,
}

/// The overview is not wrong by more, unless a shore has changed.
const SHORE: f64 = 10_000.0;
/// Parts of the side of a cell that are looked at one by one: 5 km at the
/// equator. The cells of the coast are not cut into much smaller ones.
const PARTS: i32 = 8;
/// Points looked at in each of them.
const STEPS: i32 = 6;

/// Cells worth naming; the counts have all of them.
const LISTED: usize = 50;

/// Compares `tiles` within `limits` with `prior`. `bbox` is that of the
/// dataset: farther from it tiles are not made, and a coarser one stands in.
pub fn check(tiles: &Path, bbox: &BBox, limits: &[Polygon], prior: &Prior) -> Result<Seas> {
    let file = Container::open(tiles, FileKind::Tiles)
        .with_context(|| format!("reading {}", tiles.display()))?;
    let mut c = Check {
        blobs: file.blobs(tile::BLOBS)?,
        bbox,
        limits,
        prior,
        out: Seas::default(),
        dry: Vec::new(),
        wet: Vec::new(),
        cut: Vec::new(),
    };
    c.cell(TileId { z: 0, x: 0, y: 0 }, false)?;
    let Check {
        mut out,
        dry,
        wet,
        cut,
        ..
    } = c;
    out.cells = dry.into_iter().chain(wet).chain(cut).take(LISTED).collect();
    Ok(out)
}

struct Check<'a> {
    blobs: BlobReader<'a>,
    bbox: &'a BBox,
    limits: &'a [Polygon],
    prior: &'a Prior,
    out: Seas,
    dry: Vec<[f64; 2]>,
    wet: Vec<[f64; 2]>,
    cut: Vec<[f64; 2]>,
}

impl Check<'_> {
    fn cell(&mut self, id: TileId, inside: bool) -> Result<()> {
        let inside = inside
            || match cover(self.limits, &id.bbox()) {
                Cover::Out => return Ok(()),
                c => c == Cover::In,
            };
        if id.z < ZOOM {
            return id
                .children()
                .into_iter()
                .try_for_each(|c| self.cell(c, inside));
        }
        let (tile, from) = self.tile(id)?;
        let (x, y, side) = id.origin();
        let (mut dry, mut wet, mut near) = (0, 0, [0, 0]);
        for i in 0..SIDE * SIDE {
            let local = [i % SIDE, i / SIDE].map(|v| EXTENT * (2 * v + 1) / (2 * SIDE));
            let world = |o: u64, v: i32| (o + side * v as u64 / EXTENT as u64) as u32;
            let at = WorldPoint {
                x: world(x, local[0]),
                y: world(y, local[1]),
            }
            .to_coord();
            if !inside && !self.limits.iter().any(|p| rings::contains(p, at)) {
                continue;
            }
            self.out.points += 1;
            // The same place in the tile that stands for this one.
            let sea = is_sea(&tile, {
                let z = id.z - from;
                let of = |v: i32, t: u32| ((t as i32 & ((1 << z) - 1)) * EXTENT + v) >> z;
                [of(local[0], id.x), of(local[1], id.y)]
            });
            if self.prior.far(at, OPEN) == Some(!sea) {
                *(if sea { &mut wet } else { &mut dry }) += 1;
            } else if self.prior.beyond(at, SHORE) == Some(!sea) {
                self.out.near += 1;
                near[usize::from(sea)] += 1;
            }
        }
        self.out.land_in_sea += dry;
        self.out.sea_on_land += wet;
        let middle: Coord = id.bbox().center();
        let middle = [middle.lon_deg(), middle.lat_deg()].map(|v| (v * 1000.0).round() / 1000.0);
        let most = (SIDE * SIDE / 2) as u64;
        // Small islands are missing in the overview, but seas are not: one point
        // is enough.
        let told = dry + near[0] > most || wet + near[1] > 0;
        if dry + near[0] > most {
            self.dry.push(middle);
        } else if told {
            self.wet.push(middle);
        }
        let straight = if from == id.z {
            self.straight(id, &tile, inside)?
        } else {
            0.0
        };
        self.out.straight += straight;
        if straight > 0.0 && !told {
            self.cut.push(middle);
        }
        Ok(())
    }

    /// Kilometres where sea and land part along a line of a grid of the cell or
    /// along its eastern and southern side.
    fn straight(&mut self, id: TileId, tile: &Tile, inside: bool) -> Result<f64> {
        let ocean = tile.layer(Layer::Water).into_iter();
        let mut ocean = ocean
            .flat_map(|l| &l.features)
            .filter(|f| f.class == Class::OCEAN);
        if ocean.next().is_none() || tile.is_open_sea() {
            return Ok(0.0);
        }
        let limits = self.limits;
        let (x, y, side) = id.origin();
        let place = |p: [i32; 2]| {
            let world = |o: u64, v: i32| (o + side * v as u64 / EXTENT as u64) as u32;
            WorldPoint {
                x: world(x, p[0]),
                y: world(y, p[1]),
            }
            .to_coord()
        };
        let part = EXTENT / PARTS;
        // Simplified shores do not follow a line by less than this.
        const ASIDE: i32 = 6;
        let mut found = 0;
        for axis in 0..2 {
            for line in 1..=PARTS {
                let next = if line < PARTS {
                    None
                } else {
                    let mut n = id;
                    *(if axis == 0 { &mut n.x } else { &mut n.y }) += 1;
                    if n.x.max(n.y) >> n.z > 0 {
                        continue;
                    }
                    let (tile, from) = self.tile(n)?;
                    // Coarser ones have another shore.
                    if from < n.z && !tile.is_open_sea() && !tile.layers.is_empty() {
                        continue;
                    }
                    Some(tile)
                };
                for k in 0..PARTS {
                    let parted = (0..STEPS).all(|i| {
                        let along = k * part + part * (2 * i + 1) / (2 * STEPS);
                        let at = |v: i32| if axis == 0 { [v, along] } else { [along, v] };
                        let here = is_sea(tile, at(line * part - ASIDE));
                        let there = match &next {
                            Some(n) => is_sea(n, at(ASIDE)),
                            None => is_sea(tile, at(line * part + ASIDE)),
                        };
                        let own = |v: i32| {
                            let c = place(at(v));
                            inside || limits.iter().any(|p| rings::contains(p, c))
                        };
                        here != there && own(line * part - ASIDE) && own(line * part + ASIDE)
                    });
                    found += u32::from(parted);
                }
            }
        }
        let b = id.bbox();
        let wide = b.center().lat_deg().to_radians().cos() * 40_075.0 / f64::from(1u32 << id.z);
        Ok(f64::from(found) * wide / f64::from(PARTS))
    }

    /// The tile and the zoom it is of, as a reader has it: open sea is not
    /// written below open sea.
    fn tile(&self, id: TileId) -> Result<(Tile, u8)> {
        for z in (0..=id.z).rev() {
            let up = TileId {
                z,
                x: id.x >> (id.z - z),
                y: id.y >> (id.z - z),
            };
            if let Some(blob) = self.blobs.get(up.key())? {
                let tile = Tile::from_blob(blob)?;
                let whole = z == id.z || tile.is_open_sea() || !is_built(self.bbox, id);
                return Ok((if whole { tile } else { Tile::default() }, z));
            }
        }
        Ok((Tile::default(), id.z))
    }
}

fn is_sea(tile: &Tile, at: [i32; 2]) -> bool {
    let p = Coord::new(at[0], at[1]);
    let sea = tile
        .layer(Layer::Water)
        .into_iter()
        .flat_map(|l| &l.features);
    let odd = |parts: &[Vec<[i32; 2]>]| {
        let around = |r: &&Vec<[i32; 2]>| {
            let ring: Vec<Coord> = r.iter().map(|c| Coord::new(c[0], c[1])).collect();
            rings::locate(p, &ring) != rings::Side::Outside
        };
        parts.iter().filter(around).count() % 2 == 1
    };
    sea.filter(|f| f.class == Class::OCEAN)
        .any(|f| odd(&f.parts))
}
