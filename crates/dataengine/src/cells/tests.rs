//! The form of a block.

use super::*;
use geocore::Coord;

fn at(lon: f64, lat: f64, r: u8) -> Cell {
    Cell::at(Coord::from_degrees(lon, lat), r).unwrap()
}

#[test]
fn a_block_there_and_back() {
    let block = at(76.9, 43.2, BLOCK);
    let every: Vec<Cell> = block.children(8).collect();
    for (step, unit) in [(1, PARTS), (7, PARTS), (3, 1)] {
        let parts = every.iter().step_by(step).zip(1..);
        let parts: Vec<Part> = parts.map(|(c, n)| (*c, n * unit)).collect();
        let body = encode(8, &parts);
        let mut out = Vec::new();
        let n = decode(block, 8, &body, &mut |p| out.push(p)).unwrap();
        assert_eq!((n as usize, &out), (parts.len(), &parts));
        // Of another block, resolution or a cut one.
        assert!(decode(block, 7, &body, &mut |_| {}).is_none());
        for n in [0, 2, 3, 5, body.len() - 1] {
            assert!(decode(block, 8, &body[..n], &mut |_| {}).is_none(), "{n}");
        }
        let longer = [&body[..], &[0]].concat();
        assert!(decode(block, 8, &longer, &mut |_| {}).is_none());
    }
}

/// One content has one form, and nothing hostile gets further than this.
#[test]
fn other_forms_are_refused() {
    let block = at(76.9, 43.2, BLOCK);
    let read = |b: &[u8]| decode(block, 8, b, &mut |_| {});
    assert_eq!(read(&[1, 8, 0, 2, 0, 5, 1, 6]), Some(2));
    for bad in [
        &[][..],
        &[2, 8, 0, 1, 0, 5],                                 // form
        &[1, 8, 1, 1, 0, 5],                                 // decimals
        &[1, 8, 0, 0],                                       // no cells
        &[1, 8, 0, 1, 7, 5],                                 // no such digit
        &[1, 8, 0, 1, 0, 0],                                 // nobody
        &[1, 8, 0, 2, 0, 5, 0, 5],                           // the same cell
        &[1, 8, 0, 1, 128, 0, 5],                            // a long zero
        &[1, 8, 3, 1, 0, 0xd0, 0x0f],                        // 2000 thousandths
        &[1, 8, 0, 1, 255, 255, 255, 255, 255, 255, 255, 5], // far away
        &[1, 8, 0, 255, 255, 255, 255, 15, 0, 5],            // more than there are
        &[1, 8, 0, 1, 0, 255, 255, 255, 255, 255, 255, 255, 255, 127],
    ] {
        assert_eq!(read(bad), None, "{bad:?}");
    }
    let mut seed = blake3::Hasher::new().finalize_xof();
    let mut noise = [0; 64];
    for _ in 0..20_000 {
        seed.fill(&mut noise);
        noise[..3].copy_from_slice(&[1, 8, 0]);
        noise[3] %= 8;
        read(&noise[..usize::from(noise[63] % 60) + 4]);
    }
}

#[test]
fn outlines_at_the_180th_meridian_and_the_poles() {
    let area = |rings: &[Vec<[f64; 2]>]| -> f64 {
        let one = |r: &Vec<[f64; 2]>| -> f64 {
            assert_eq!(r.first(), r.last());
            assert!(r.iter().all(|p| p[0].abs() <= 180.0 && p[1].abs() <= 90.0));
            let all = r.windows(2);
            all.map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1])
                .sum::<f64>()
                / 2.0
        };
        rings.iter().map(one).sum()
    };
    let here = outline(at(76.9, 43.2, 8));
    assert_eq!(here.len(), 1);
    let over = (0..200)
        .map(|n| at(180.0, -20.0 + f64::from(n) * 0.01, 7))
        .find(|c| outline(*c).len() == 2)
        .unwrap();
    let sides = outline(over);
    // Together as large as its neighbour that is not cut.
    let other = area(&outline(at(178.0, -19.0, 7)));
    assert!((area(&sides) / other - 1.0).abs() < 0.1);
    let pole = outline(at(0.0, 90.0, 3));
    assert!(pole.iter().flatten().any(|p| p[1] == 90.0));
    assert!((area(&pole) - 360.0 * 0.5).abs() < 180.0, "{}", area(&pole));
}
