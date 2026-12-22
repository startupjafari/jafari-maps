//! Our own symbols, drawn on a 24 × 24 grid with y down.
//!
//! A drawing is a list of shapes separated by `;`. `F` fills a path, `S<w>`
//! strokes it with a round pen of width w, and a leading `-` cuts the shape
//! out of everything before it. Path commands are absolute: `M L Q C Z`, and
//! `O cx cy r` for a circle.

use crate::sdf::{Shape, ShapeKind};

macro_rules! icons {
    ($($name:ident = $art:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[repr(u8)]
        pub enum Icon { $($name),* }
        impl Icon {
            pub const ALL: &'static [Icon] = &[$(Icon::$name),*];
            const ART: &'static [&'static str] = &[$($art),*];
        }
    };
}

icons! {
    Fork = "S1.8 M5 3 L5 8 Q5 11 7.5 11 Q10 11 10 8 L10 3; S1.8 M7.5 3 L7.5 21; F M15 3 Q20 4 20 11 L20 14 L17 14 L17 21 L15 21 Z",
    Cup = "F M4 7 L17 7 L16 16 Q15.7 19 13 19 L8 19 Q5.3 19 5 16 Z; S1.8 M17 9 Q21 9 21 11.5 Q21 14.5 16.5 14.5; S1.6 M8 4.5 L8 2.5; S1.6 M12.5 4.5 L12.5 2.5",
    Glass = "F M4 4 L20 4 L12 14 Z; S2 M12 13 L12 20; S2 M7.5 20.5 L16.5 20.5",
    Bag = "F M5 8 L19 8 L20 21 L4 21 Z; S2 M8.5 10 L8.5 6.5 Q8.5 3 12 3 Q15.5 3 15.5 6.5 L15.5 10; -S1.5 M8.5 10.5 L8.5 11.5; -S1.5 M15.5 10.5 L15.5 11.5",
    Cart = "S2 M2 4 L5 4 L7.5 15 L18.5 15; F M6 6.5 L21 6.5 L19 13 L7.4 13 Z; F O 9 19 2; F O 17 19 2",
    Cross = "F M9 3 L15 3 L15 9 L21 9 L21 15 L15 15 L15 21 L9 21 L9 15 L3 15 L3 9 L9 9 Z",
    Hospital = "S3.6 M6.5 4 L6.5 20; S3.6 M17.5 4 L17.5 20; S3.6 M6.5 12 L17.5 12",
    Pill = "S8 M8.2 15.8 L15.8 8.2; -S1.6 M8.8 8.8 L15.2 15.2",
    Cap = "F M12 4 L23 9.5 L12 15 L1 9.5 Z; F M5.5 13.2 L12 16.6 L18.5 13.2 L18.5 17 Q12 21.5 5.5 17 Z; S1.6 M21.5 10 L21.5 16",
    Book = "F M11.2 6 Q7 3.5 2.5 4.5 L2.5 18.5 Q7 17.5 11.2 20 Z; F M12.8 6 Q17 3.5 21.5 4.5 L21.5 18.5 Q17 17.5 12.8 20 Z",
    Blocks = "F M8 3 L16 3 L16 11 L8 11 Z; F M3 13 L11 13 L11 21 L3 21 Z; F O 17 17 4.2",
    Coin = "F O 12 12 9.5; -S2 M8.5 7.8 L15.5 7.8; -S2 M8.5 11.2 L15.5 11.2; -S2 M12 11.2 L12 17.5",
    Letter = "F M2.5 5.5 L21.5 5.5 L21.5 18.5 L2.5 18.5 Z; -S1.8 M3 6.5 L12 13.5 L21 6.5",
    Columns = "F M12 2.5 L22 8.5 L2 8.5 Z; S2.4 M5.5 10.5 L5.5 17; S2.4 M12 10.5 L12 17; S2.4 M18.5 10.5 L18.5 17; S2.4 M3.5 20.3 L20.5 20.3",
    Shield = "F M12 2 L20.5 5 L20.5 11 Q20.5 18 12 22 Q3.5 18 3.5 11 L3.5 5 Z; -F M12 7 L13.4 10.2 L17 10.5 L14.3 12.8 L15.1 16.2 L12 14.4 L8.9 16.2 L9.7 12.8 L7 10.5 L10.6 10.2 Z",
    Flame = "F M12.5 1.5 Q13.5 6 17 9 Q20 12 20 15 Q20 22 12 22 Q4 22 4 15 Q4 11 7.5 8 Q8 11 9.8 11.5 Q9 6 12.5 1.5 Z; -F M12 13 Q15.5 16 15 18 Q14.5 20 12 20 Q9.5 20 9 18 Q8.8 15.6 12 13 Z",
    Flag = "S2.2 M5.5 3 L5.5 21; F M7 4 Q11 2 14 4.2 Q17 6 20.5 4.4 L20.5 13 Q17 14.6 14 13 Q11 11 7 13 Z",
    Case = "F M2.5 8 L21.5 8 L21.5 20 L2.5 20 Z; S2 M8.5 8 L8.5 5 L15.5 5 L15.5 8; -S1.6 M2.5 13.5 L21.5 13.5",
    Bed = "S2.4 M2.8 5 L2.8 19; S2.4 M21.2 12 L21.2 19; F M3 12.5 L21.5 12.5 L21.5 16.5 L3 16.5 Z; F M10.5 7.5 L18 7.5 Q21.5 7.5 21.5 11 L10.5 11 Z; F O 6.8 9.2 2.2",
    Star = "F M12 1.8 L15 8.7 L22.4 9.3 L16.8 14.2 L18.5 21.5 L12 17.6 L5.5 21.5 L7.2 14.2 L1.6 9.3 L9 8.7 Z",
    Obelisk = "F M12 1.5 L15 5 L16 17 L8 17 L9 5 Z; S2.6 M5.5 20 L18.5 20",
    Eye = "F M1.5 12 Q12 0.5 22.5 12 Q12 23.5 1.5 12 Z; -F O 12 12 4.8; F O 12 12 2.6",
    Mask = "F M3 4 Q12 7.5 21 4 L21 11 Q20.5 18 12 22 Q3.5 18 3 11 Z; -S2.4 M7.5 10.2 L9.5 10.2; -S2.4 M14.5 10.2 L16.5 10.2; -S1.8 M8 15 Q12 18.5 16 15",
    Film = "F M2.5 4.5 L21.5 4.5 L21.5 19.5 L2.5 19.5 Z; -F M10 8.5 L16 12 L10 15.5 Z; -S1.6 M5.2 8 L5.2 8.1; -S1.6 M5.2 12 L5.2 12.1; -S1.6 M5.2 16 L5.2 16.1; -S1.6 M18.8 8 L18.8 8.1; -S1.6 M18.8 12 L18.8 12.1; -S1.6 M18.8 16 L18.8 16.1",
    Ball = "F O 12 12 10; -F M12 7.6 L16.2 10.6 L14.6 15.5 L9.4 15.5 L7.8 10.6 Z; -S1.4 M12 7.6 L12 2; -S1.4 M16.2 10.6 L21.6 9; -S1.4 M14.6 15.5 L18 20; -S1.4 M9.4 15.5 L6 20; -S1.4 M7.8 10.6 L2.4 9",
    Tree = "F M12 1.5 L18.5 10 L15.5 10 L20.5 17.5 L3.5 17.5 L8.5 10 L5.5 10 Z; S2.8 M12 17 L12 21.5",
    Crescent = "F O 11 12 9.5; -F O 14.8 10.6 7.8; F M17.6 7 L18.7 9.6 L21.4 9.8 L19.3 11.6 L20 14.3 L17.6 12.8 L15.2 14.3 L15.9 11.6 L13.8 9.8 L16.5 9.6 Z",
    Christian = "S3 M12 2.5 L12 21.5; S3 M6 8 L18 8",
    Fuel = "F M4 3 L14 3 L14 21 L4 21 Z; -F M6.3 5.5 L11.7 5.5 L11.7 10 L6.3 10 Z; S1.9 M14 12.5 Q17 12.5 17 15 L17 17 Q17 19 18.7 19 Q20.4 19 20.4 17 L20.4 9.5 L17 6",
    Bolt = "F M14 1.5 L4.5 13.5 L11 13.5 L9.5 22.5 L19.5 9.8 L13 9.8 Z",
    Parking = "S3.6 M7.5 4 L7.5 20.5; S3.6 M7.5 4.5 L12.5 4.5 Q17.5 4.5 17.5 9 Q17.5 13.5 12.5 13.5 L7.5 13.5",
    Wrench = "S4.2 M5 19 L13.5 10.5; F O 16 8 6; -F M16.2 8.2 L13.6 5.4 L18 1 L23 6 L18.8 10.4 Z",
    Drop = "F M12 1.5 Q19.5 10.5 19.5 14.8 Q19.5 22 12 22 Q4.5 22 4.5 14.8 Q4.5 10.5 12 1.5 Z",
    Tent = "F M12 3.5 L23 20.5 L1 20.5 Z; -F M12 11 L16.5 20.6 L7.5 20.6 Z",
    Dot = "F O 12 12 5",
    Peak = "F M12 3.5 L22.5 20.5 L1.5 20.5 Z",
    Pass = "S3.4 M3 5 Q8 19 12 19 Q16 19 21 5",
    Plane = "F M12 1 Q13.8 1 13.8 4 L13.8 9 L22.5 14.5 L22.5 17 L13.8 14.2 L13.8 19 L16.5 21.2 L16.5 23 L12 21.8 L7.5 23 L7.5 21.2 L10.2 19 L10.2 14.2 L1.5 17 L1.5 14.5 L10.2 9 L10.2 4 Q10.2 1 12 1 Z",
    Train = "F M5 6 Q5 2 12 2 Q19 2 19 6 L19 15 Q19 18 16 18 L8 18 Q5 18 5 15 Z; -F M7.4 6 L16.6 6 L16.6 11 L7.4 11 Z; -F O 8.6 14.6 1.3; -F O 15.4 14.6 1.3; S1.9 M8 18.5 L5.5 22; S1.9 M16 18.5 L18.5 22",
    Metro = "S3.4 M4.5 20 L4.5 5 L12 15.5 L19.5 5 L19.5 20",
    Bus = "F M3.5 6 Q3.5 3 7 3 L17 3 Q20.5 3 20.5 6 L20.5 18.5 L3.5 18.5 Z; -F M5.9 6.5 L18.1 6.5 L18.1 12 L5.9 12 Z; -F O 7.4 15.2 1.3; -F O 16.6 15.2 1.3; S2.6 M7 19 L7 20.6; S2.6 M17 19 L17 20.6",
}

impl Icon {
    pub fn shapes(self) -> Vec<Shape> {
        parse(Self::ART[self as usize]).unwrap_or_default()
    }
}

fn parse(art: &str) -> Option<Vec<Shape>> {
    let mut out = Vec::new();
    for item in art.split(';') {
        let item = item.trim();
        let (cut, item) = item.strip_prefix('-').map_or((false, item), |s| (true, s));
        let mut words = item.split_whitespace();
        let head = words.next()?;
        let kind = if head == "F" {
            ShapeKind::Fill
        } else {
            ShapeKind::Stroke(head.strip_prefix('S')?.parse().ok()?)
        };
        let mut shape = Shape::new(kind, cut);
        let mut words = words.peekable();
        while let Some(w) = words.next() {
            // The command letter may be glued to its first number.
            let (cmd, glued) = w.split_at(1);
            let n = match cmd {
                "M" | "L" => 2,
                "Q" => 4,
                "C" => 6,
                "O" => 3,
                "Z" => 0,
                _ => return None,
            };
            let mut v = [0f32; 6];
            let mut i = 0;
            if !glued.is_empty() {
                v[0] = glued.parse().ok()?;
                i = 1;
            }
            while i < n {
                v[i] = words.next()?.parse().ok()?;
                i += 1;
            }
            match cmd {
                "M" => shape.move_to([v[0], v[1]]),
                "L" => shape.line_to([v[0], v[1]]),
                "Q" => shape.quad_to([v[0], v[1]], [v[2], v[3]]),
                "C" => shape.cubic_to([v[0], v[1]], [v[2], v[3]], [v[4], v[5]]),
                "O" => shape.circle([v[0], v[1]], v[2]),
                _ => shape.close(),
            }
        }
        out.push(shape);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_parses_and_stays_on_the_grid() {
        for &i in Icon::ALL {
            let shapes = parse(Icon::ART[i as usize]).unwrap_or_else(|| panic!("{i:?}"));
            assert!(!shapes.is_empty());
            for p in shapes.iter().flat_map(Shape::points) {
                assert!(
                    (0.0..=24.0).contains(&p[0]) && (0.0..=24.0).contains(&p[1]),
                    "{i:?}"
                );
            }
        }
    }
}
