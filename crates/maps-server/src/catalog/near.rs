//! The objects of the map around a place, the nearest first.

use super::Part;
use super::index::world_box;
use geocore::mercator::WorldPoint;
use geocore::{BBox, Coord};
use serde::Serialize;

#[derive(Serialize)]
pub struct Neighbour {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: Option<String>,
    pub category: Option<String>,
    pub position: [f64; 2],
    pub distance_km: f64,
}

/// All within `km` by `distance` of the place of their mark, and how many
/// there are. `window` has to hold everything that near.
pub fn near(
    parts: &[Part],
    window: [f64; 4],
    km: f64,
    distance: impl Fn([f64; 2]) -> f64,
    most: usize,
    lang: usize,
) -> geoformat::Result<(u64, Vec<Neighbour>)> {
    let [w, s, e, n] = window;
    let window = world_box(&BBox {
        min: Coord::from_degrees(w, s),
        max: Coord::from_degrees(e, n),
    });
    let mut found: Vec<(f64, usize, usize, u8, [f64; 2])> = Vec::new();
    let mut count = 0;
    let columns = parts
        .iter()
        .map(|p| p.index.columns())
        .collect::<geoformat::Result<Vec<_>>>()?;
    let nearest = |all: &mut Vec<(f64, usize, usize, u8, [f64; 2])>| {
        all.sort_by(|a, b| a.0.total_cmp(&b.0).then((a.1, a.2).cmp(&(b.1, b.2))));
        all.truncate(most);
    };
    for (n, (p, c)) in parts.iter().zip(&columns).enumerate() {
        p.view.each(p.index, c, Some(window), |i, category| {
            let [x, y] = c.at[i];
            let at = WorldPoint { x, y };
            if p.own.as_ref().is_some_and(|own| !own(at)) {
                return;
            }
            let at = at.to_coord();
            let at = [at.lon_deg(), at.lat_deg()];
            let d = distance(at);
            if d <= km {
                count += 1;
                found.push((d, n, i, category, at));
                // Never more than a few thousand in memory.
                if found.len() >= most.max(1) * 4 {
                    nearest(&mut found);
                }
            }
        });
    }
    nearest(&mut found);
    let out = found.into_iter().map(|(d, n, i, category, position)| {
        let (c, all) = (&columns[n], &parts[n].view.categories);
        Neighbour {
            id: Some(crate::features::format_id(geocore::FeatureId(c.ids[i]))),
            name: c.name(c.names[i], lang).map(str::to_owned),
            category: all.get(usize::from(category)).map(|c| c.id.to_owned()),
            position,
            distance_km: d,
        }
    });
    Ok((count, out.collect()))
}
