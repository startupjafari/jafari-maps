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
use std::collections::{HashMap, HashSet};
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
    /// Points of ice where the overview has sea: it has the shore of the rock,
    /// a map that of the ice shelf in front of it. No reason to worry, and not
    /// among the counts above.
    #[serde(default)]
    pub ice: u64,
    /// Middles of cells with a sea on land that has no shore of its own, with
    /// land in the sea for the most part, or with such an edge: land first, edges last; longitude, latitude.
    pub cells: Vec<[f64; 2]>,
}

/// The overview is not wrong by more, unless a shore has changed.
const SHORE: f64 = 10_000.0;
/// Parts of the side of a cell that are looked at one by one: 2.4 km at the
/// equator, a cell of zoom 14. Those of the coast are seldom cut smaller.
const PARTS: i32 = 16;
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
        bare: HashMap::new(),
    };
    c.cell(TileId { z: 0, x: 0, y: 0 }, false)?;
    c.small()?;
    c.forgive()?;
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
    /// Points of land in the sea by cell: far from the shore and near it.
    bare: HashMap<TileId, [u64; 2]>,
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
        let (mut dry, mut wet, mut near, mut looked) = (0, 0, [0, 0], 0);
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
            looked += 1;
            // The same place in the tile that stands for this one.
            let place = {
                let z = id.z - from;
                let of = |v: i32, t: u32| ((t as i32 & ((1 << z) - 1)) * EXTENT + v) >> z;
                [of(local[0], id.x), of(local[1], id.y)]
            };
            let sea = is_sea(&tile, place);
            let open = self.prior.far(at, OPEN) == Some(!sea);
            let differs = open || self.prior.beyond(at, SHORE) == Some(!sea);
            // A lagoon of the overview's sea that is a lake here.
            if differs && !sea && is_water(&tile, place) {
                continue;
            }
            // A sea that is missing has no ice drawn on it either.
            if differs && !sea && covers(&tile, Layer::Land, Class::GLACIER, place) {
                self.out.ice += 1;
            } else if open {
                *(if sea { &mut wet } else { &mut dry }) += 1;
            } else if differs {
                self.out.near += 1;
                near[usize::from(sea)] += 1;
            }
        }
        if dry + near[0] > 0 {
            self.bare.insert(id, [dry, near[0]]);
        }
        self.out.land_in_sea += dry;
        self.out.sea_on_land += wet;
        let middle = middle(id);
        let most = (SIDE * SIDE / 2) as u64;
        // Small islands are missing in the overview, but seas are not: one point
        // is enough. A fjord or the arms of a delta may be missing too, but they
        // have shores; a flood ends along the edges of cells or nowhere.
        let flood = wet + near[1];
        let straight = self.straight(id, &tile, inside)?;
        let flood = flood > 0 && (flood == looked || straight > 0.0);
        let told = dry + near[0] > most || flood;
        if dry + near[0] > most {
            self.dry.push(middle);
        } else if told {
            self.wet.push(middle);
        }
        if from == id.z {
            self.out.straight += straight;
            // One piece may be a straight beach.
            if straight > 1.5 * part_km(id) && !told {
                self.cut.push(middle);
            }
        }
        Ok(())
    }

    /// All of Monaco is smaller than a cell: such a country is looked at once
    /// more, as closely as the cells of its coast are.
    fn small(&mut self) -> Result<()> {
        const CLOSE: u8 = 14;
        /// Degrees.
        const LARGEST: f64 = 1.0;
        /// Parts of a side; quays are seldom so long and so exactly in line.
        const LONG: f64 = 3.5;
        let b = BBox::of(self.limits.iter().flat_map(|p| p.outer.iter().copied()));
        let (min, max) = (b.min, b.max);
        let wide = (max.lon_deg() - min.lon_deg()).max(max.lat_deg() - min.lat_deg());
        if self.limits.is_empty() || wide > LARGEST {
            return Ok(());
        }
        let at = |lon, lat| TileId::containing(WorldPoint::from_coord(Coord::new(lon, lat)), CLOSE);
        let (first, last) = (at(min.lon, max.lat), at(max.lon, min.lat));
        for (x, y) in (first.x..=last.x).flat_map(|x| (first.y..=last.y).map(move |y| (x, y))) {
            let id = TileId { z: CLOSE, x, y };
            let cover = cover(self.limits, &id.bbox());
            if cover == Cover::Out {
                continue;
            }
            let (tile, _) = self.tile(id)?;
            let straight = self.straight(id, &tile, cover == Cover::In)?;
            if straight > LONG * part_km(id) {
                self.out.straight += straight;
                self.cut.push(middle(id));
            }
        }
        Ok(())
    }

    /// Land that is enclosed by ice, rock that the overview does not have, is
    /// no hole in the sea: that would touch the sea around it.
    fn forgive(&mut self) -> Result<()> {
        let mut seen: HashSet<TileId> = HashSet::new();
        let mut starts: Vec<TileId> = self.bare.keys().copied().collect();
        starts.sort_unstable_by_key(|t| t.key());
        for start in starts {
            if !seen.insert(start) {
                continue;
            }
            // Cells that hang together, and what is around them.
            let (mut group, mut next) = (vec![start], 0);
            let (mut sea, mut ice) = (false, false);
            while let Some(&id) = group.get(next) {
                next += 1;
                for n in with_neighbours(id) {
                    if self.bare.contains_key(&n) && seen.insert(n) {
                        group.push(n);
                    }
                    if !sea {
                        let (tile, _) = self.tile(n)?;
                        // Beyond the end of the region there may be one.
                        sea = has(&tile, Layer::Water, Class::OCEAN)
                            || cover(self.limits, &n.bbox()) != Cover::In;
                        ice |= has(&tile, Layer::Land, Class::GLACIER);
                    }
                }
            }
            if sea || !ice {
                continue;
            }
            for id in group {
                let [far, near] = self.bare[&id];
                self.out.land_in_sea -= far;
                self.out.near -= near;
                self.out.ice += far + near;
                let middle = middle(id);
                self.dry.retain(|m| *m != middle);
            }
        }
        Ok(())
    }

    /// Kilometres where sea and land part along a line of a grid of the cell or
    /// along its eastern and southern side.
    fn straight(&self, id: TileId, tile: &Tile, inside: bool) -> Result<f64> {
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
                    // A country may be no wider than a cell, so that half of a
                    // side has to do.
                    let mut own_steps = 0;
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
                        let own = own(line * part - ASIDE) && own(line * part + ASIDE);
                        own_steps += i32::from(own);
                        !own || here != there
                    });
                    found += u32::from(parted && own_steps * 2 >= STEPS);
                }
            }
        }
        Ok(f64::from(found) * part_km(id))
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

/// Length of a part of the side of a cell.
fn part_km(id: TileId) -> f64 {
    let around = id.bbox().center().lat_deg().to_radians().cos() * 40_075.0;
    around / f64::from(1u32 << id.z) / f64::from(PARTS)
}

fn middle(id: TileId) -> [f64; 2] {
    let c: Coord = id.bbox().center();
    [c.lon_deg(), c.lat_deg()].map(|v| (v * 1000.0).round() / 1000.0)
}

/// A cell and the eight around it, also over the 180th meridian.
fn with_neighbours(id: TileId) -> impl Iterator<Item = TileId> {
    let n = 1i64 << id.z;
    let all = (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (dx, dy)));
    all.filter_map(move |(dx, dy)| {
        let y = i64::from(id.y) + dy;
        (0..n).contains(&y).then(|| TileId {
            z: id.z,
            x: (i64::from(id.x) + dx).rem_euclid(n) as u32,
            y: y as u32,
        })
    })
}

fn has(tile: &Tile, layer: Layer, class: Class) -> bool {
    let mut all = tile.layer(layer).into_iter().flat_map(|l| &l.features);
    all.any(|f| f.class == class)
}

fn is_sea(tile: &Tile, at: [i32; 2]) -> bool {
    covers(tile, Layer::Water, Class::OCEAN, at)
}

/// Is a place of a tile in an area of this class?
fn covers(tile: &Tile, layer: Layer, class: Class, at: [i32; 2]) -> bool {
    lies_in(tile, layer, |c| c == class, at)
}

fn is_water(tile: &Tile, at: [i32; 2]) -> bool {
    lies_in(tile, Layer::Water, |c| c != Class::OCEAN, at)
}

fn lies_in(tile: &Tile, layer: Layer, class: impl Fn(Class) -> bool, at: [i32; 2]) -> bool {
    let p = Coord::new(at[0], at[1]);
    let all = tile.layer(layer).into_iter().flat_map(|l| &l.features);
    let odd = |parts: &[Vec<[i32; 2]>]| {
        let around = |r: &&Vec<[i32; 2]>| {
            let ring: Vec<Coord> = r.iter().map(|c| Coord::new(c[0], c[1])).collect();
            rings::locate(p, &ring) != rings::Side::Outside
        };
        parts.iter().filter(around).count() % 2 == 1
    };
    all.filter(|f| class(f.class)).any(|f| odd(&f.parts))
}
