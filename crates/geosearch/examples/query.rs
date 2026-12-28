//! Asks an index: `query INDEX "абая 10 алматы" [LANG] [LAT,LON]`, or
//! `query INDEX @43.2389,76.8897 [LANG]` for the reverse direction.
use geocore::Coord;
use geosearch::{SearchIndex, SearchQuery};

fn point(s: &str) -> Option<(f64, f64)> {
    let (a, b) = s.split_once(',')?;
    Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [path, text, rest @ ..] = &args[..] else {
        anyhow::bail!("usage: query INDEX TEXT|@LAT,LON [LANG] [LAT,LON]");
    };
    let index = SearchIndex::open(path.as_ref())?;
    let lang = rest.first().map_or("ru", |l| l.as_str());
    let start = std::time::Instant::now();
    let hits = match text.strip_prefix('@').and_then(point) {
        Some((lat, lon)) => index.reverse(Coord::from_degrees(lon, lat), lang, 10)?,
        None => {
            let from = rest.get(1).and_then(|p| point(p));
            index.search(&SearchQuery {
                q: text.clone(),
                lang: lang.into(),
                lat: from.map(|f| f.0),
                lon: from.map(|f| f.1),
                ..Default::default()
            })?
        }
    };
    let time = start.elapsed();
    for h in &hits {
        println!(
            "{:.3} {:<14} {:<16} {} | {} | {:.5},{:.5} {}",
            h.score,
            h.id,
            h.class,
            h.name,
            h.address,
            h.position[1],
            h.position[0],
            h.distance.map_or(String::new(), |d| format!("{d} m"))
        );
    }
    println!("{time:?}");
    Ok(())
}
