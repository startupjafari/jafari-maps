//! What the map says about trucks: access, sizes, weights and conditions on
//! them. The rules of reading are explained in `docs/ROUTING.md`.

use crate::tags::{Access, access_value, explicit};
use crate::vehicle::{AXLE, HEIGHT, LENGTH, Limits, WEIGHT, WIDTH};
use geosource::pbf::Tags;

/// From specific to general. `goods` is about light vans, but `goods=no`
/// without a word about trucks forbids them all the more.
const KEYS: [&str; 5] = ["hgv", "goods", "motor_vehicle", "vehicle", "access"];
const GENERAL: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rules {
    /// By direction along the way.
    pub access: [Access; 2],
    /// What passes at all.
    pub hard: [Limits; 2],
    /// What passes through and not only to an address on this street.
    pub through: [Limits; 2],
    /// Conditions that cannot be checked, mostly hours and seasons.
    pub skipped: u32,
}

/// Nobody passes.
const NOBODY: Limits = Limits {
    size: [0; 5],
    hazmat: 0,
};

/// Rules of a way. `default` is what its class allows without access tags.
pub fn way(tags: Tags, default: Access) -> Rules {
    let special = tags.iter().any(|(k, _)| {
        (k.starts_with("max") && !k.starts_with("maxspeed"))
            || ["hgv", "goods", "hazmat"].iter().any(|p| k.starts_with(p))
            || k.contains(":conditional")
            || k.ends_with("ward") // forward, backward
    });
    if !special {
        let own = match explicit(tags, &KEYS[2..]) {
            // A general `access=yes` does not turn a footpath into a road.
            _ if default == Access::No && explicit(tags, &KEYS[2..GENERAL]).is_none() => Access::No,
            found => found.unwrap_or(default),
        };
        return Rules {
            access: [own; 2],
            hard: [Limits::NONE; 2],
            through: [Limits::NONE; 2],
            skipped: 0,
        };
    }
    let mut out = Rules {
        access: [Access::No; 2],
        hard: [Limits::NONE; 2],
        through: [Limits::NONE; 2],
        skipped: 0,
    };
    for (dir, side) in ["forward", "backward"].into_iter().enumerate() {
        let mut r = Side {
            tags,
            side: Some(side),
            hard: Limits::NONE,
            through: Limits::NONE,
            skipped: 0,
        };
        out.access[dir] = r.access(default);
        r.sizes();
        r.hazmat();
        (out.hard[dir], out.through[dir]) = (r.hard, r.through);
        out.skipped = out.skipped.max(r.skipped);
    }
    // Being only for residents is a property of the whole street; when it is
    // so in one direction, nobody passes through in that direction.
    let [a, b] = out.access;
    if (a == Access::Restricted) != (b == Access::Restricted) {
        for dir in 0..2 {
            if out.access[dir] == Access::Restricted && out.access[1 - dir] == Access::Yes {
                out.access[dir] = Access::Yes;
                out.through[dir] = NOBODY;
            }
        }
    }
    for dir in 0..2 {
        // A through limit that adds nothing to the hard one is not needed.
        if out.through[dir].covers(&out.hard[dir]) {
            out.through[dir] = Limits::NONE;
        }
    }
    out
}

/// Limits of a point on the road: a height bar, posts, a gate.
pub fn node(tags: Tags) -> Limits {
    if !tags
        .iter()
        .any(|(k, _)| k.starts_with("max") || k.starts_with("hazmat"))
    {
        return Limits::NONE;
    }
    let mut r = Side {
        tags,
        side: None,
        hard: Limits::NONE,
        through: Limits::NONE,
        skipped: 0,
    };
    r.sizes();
    r.hazmat();
    // A point has no addresses to be let through to.
    r.hard
}

/// May trucks pass a barrier, by its own tags?
pub fn barrier(tags: Tags) -> Option<Access> {
    named(tags, None).map(|a| a.0)
}

/// Access from the most specific key, and which key that was.
fn named(tags: Tags, side: Option<&str>) -> Option<(Access, usize)> {
    KEYS.iter().enumerate().find_map(|(i, k)| {
        let own = side.and_then(|s| tags.get(&format!("{k}:{s}")));
        let a = own.or_else(|| tags.get(k)).and_then(access_value)?;
        (KEYS[i] != "goods" || a != Access::Yes).then_some((a, i))
    })
}

struct Side<'a> {
    tags: Tags<'a>,
    /// `forward` or `backward`; none for points.
    side: Option<&'static str>,
    hard: Limits,
    through: Limits,
    skipped: u32,
}

impl<'a> Side<'a> {
    /// Values of a key and of its variants, the most specific first.
    fn variants(&self, key: &str, end: &str) -> [Option<&'a str>; 4] {
        let get = |middle: &str| self.tags.get(&format!("{key}{middle}{end}"));
        let sided = |mode: &str| self.side.and_then(|s| get(&format!("{mode}:{s}")));
        [sided(":hgv"), get(":hgv"), sided(""), get("")]
    }

    fn access(&mut self, default: Access) -> Access {
        let found = named(self.tags, self.side);
        let (mut own, rank) = match found {
            Some((_, GENERAL)) if default == Access::No => (Access::No, GENERAL),
            Some(f) => f,
            None => (default, GENERAL),
        };
        // More specific conditions have the last word.
        for i in (0..=rank).rev() {
            let list = {
                let get = |middle: &str| {
                    let k = format!("{}{middle}:conditional", KEYS[i]);
                    self.tags.get(&k)
                };
                [get(""), self.side.and_then(|s| get(&format!(":{s}")))]
            };
            for (value, when) in list.into_iter().flatten().flat_map(clauses) {
                let Some(a) = access_value(value) else {
                    self.skipped += 1;
                    continue;
                };
                let Some(when) = When::read(when) else {
                    self.skipped += 1;
                    continue;
                };
                self.condition(&mut own, a, &when);
            }
        }
        own
    }

    fn condition(&mut self, own: &mut Access, a: Access, w: &When) {
        let destination = |l: &mut Limits| {
            if let Some((q, x)) = w.over {
                l.size[q] = l.size[q].min(x);
            } else {
                l.hazmat = 0;
            }
        };
        match a {
            // A ban for vehicles both heavy and long is read as one for all
            // the heavy ones: too strict rather than too lax.
            Access::No if w.usage || w.under.is_some() => self.skipped += 1,
            Access::No if w.over.is_some() || w.hazmat => destination(&mut self.hard),
            Access::No => *own = Access::No,
            Access::Restricted if w.under.is_some() => self.skipped += 1,
            Access::Restricted if w.over.is_some() || w.hazmat => destination(&mut self.through),
            Access::Restricted => *own = Access::Restricted,
            Access::Yes if w.over.is_some() || w.hazmat => self.skipped += 1,
            Access::Yes => {
                let was = *own;
                if let Some((q, x)) = w.under {
                    // Small ones pass, the others live by the general rule.
                    let to = match was {
                        Access::Yes => return,
                        Access::No => &mut self.hard,
                        Access::Restricted => &mut self.through,
                    };
                    to.size[q] = to.size[q].min(x);
                    *own = if w.usage {
                        Access::Restricted
                    } else {
                        Access::Yes
                    };
                } else if !w.usage {
                    *own = Access::Yes;
                } else if was == Access::No {
                    *own = Access::Restricted;
                }
            }
        }
    }

    fn sizes(&mut self) {
        const TONNES: [&str; 4] = [
            "maxweight",
            "maxweightrating",
            "maxgcweight",
            "maxgcweightrating",
        ];
        let keys = [
            (HEIGHT, "maxheight"),
            (WIDTH, "maxwidth"),
            (LENGTH, "maxlength"),
            (AXLE, "maxaxleload"),
        ];
        let all = keys
            .into_iter()
            .chain(TONNES.into_iter().map(|k| (WEIGHT, k)));
        for (q, key) in all {
            let read = |v: &str| {
                if q == WEIGHT || q == AXLE {
                    tonnes(v)
                } else {
                    metres(v)
                }
            };
            let mut hard = self.variants(key, "").into_iter().flatten().find_map(read);
            let mut through = None;
            let list = self.variants(key, ":conditional");
            // General first, so that specific ones have the last word.
            for (value, when) in list.into_iter().rev().flatten().flat_map(clauses) {
                let limit = read(value);
                let known = limit.is_some() || matches!(value, "none" | "no" | "unlimited");
                match When::read(when) {
                    Some(w) if known && w.under.is_none() && !w.hazmat => {
                        if w.usage {
                            // The limit is for those who drive through.
                            through = through.or(hard);
                            hard = limit;
                        } else if limit.is_some() {
                            // Even if only heavy ones must be short: too
                            // strict rather than too lax.
                            hard = [hard, limit].into_iter().flatten().min();
                        } else if w.over.is_none() {
                            hard = None;
                        }
                    }
                    _ => self.skipped += 1,
                }
            }
            // The size of the hole itself counts whatever the sign says.
            for end in [":physical", ":legal"] {
                let v = self.tags.get(&format!("{key}{end}")).and_then(read);
                hard = [hard, v].into_iter().flatten().min();
            }
            let put = |l: &mut Limits, v: Option<u16>| {
                l.size[q] = l.size[q].min(v.unwrap_or(u16::MAX));
            };
            put(&mut self.hard, hard);
            put(&mut self.through, through);
        }
    }

    fn hazmat(&mut self) {
        // Classes of goods and of tunnels are not told apart: a ban of any
        // of them is a ban.
        let side = self.side;
        let ours = |k: &str| match k.strip_prefix("hazmat") {
            Some("" | ":water" | ":A" | ":B" | ":C" | ":D" | ":E") => true,
            Some(rest) => side.is_some_and(|s| rest.strip_prefix(':') == Some(s)),
            None => false,
        };
        for (k, v) in self.tags.iter() {
            if !ours(k) {
                continue;
            }
            match access_value(v) {
                Some(Access::No) => self.hard.hazmat = 0,
                Some(Access::Restricted) => self.through.hazmat = 0,
                _ => {}
            }
        }
        for v in self
            .variants("hazmat", ":conditional")
            .into_iter()
            .flatten()
        {
            self.skipped += clauses(v).count() as u32;
        }
    }
}

/// A turn forbidden to trucks of some size is taken as forbidden to all.
pub fn turn<'a>(tags: Tags<'a>) -> Option<&'a str> {
    ["restriction:hgv:conditional", "restriction:conditional"]
        .iter()
        .find_map(|k| tags.get(k))
        .into_iter()
        .flat_map(clauses)
        .find(|(_, when)| {
            When::read(when).is_some_and(|w| w.under.is_none() && !w.usage && !w.hazmat)
        })
        .map(|c| c.0)
}

// ------------------------------------------------------------- conditions --

/// `value @ (condition); value @ condition`.
fn clauses(v: &str) -> impl Iterator<Item = (&str, &str)> {
    let mut rest = v;
    std::iter::from_fn(move || {
        while !rest.is_empty() {
            let mut depth = 0;
            let end = rest
                .char_indices()
                .find(|(_, c)| {
                    depth += i32::from(*c == '(') - i32::from(*c == ')');
                    *c == ';' && depth <= 0
                })
                .map_or(rest.len(), |(i, _)| i);
            let part = &rest[..end];
            rest = rest.get(end + 1..).unwrap_or("");
            if let Some((value, when)) = part.split_once('@') {
                let when = when.trim();
                let inner = when.strip_prefix('(').and_then(|w| w.strip_suffix(')'));
                return Some((value.trim(), inner.unwrap_or(when)));
            }
        }
        None
    })
}

/// A condition made of what we know about the truck and the trip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct When {
    /// For vehicles larger than this ...
    over: Option<(usize, u16)>,
    /// ... or not larger.
    under: Option<(usize, u16)>,
    /// On the way to an address here.
    usage: bool,
    hazmat: bool,
}

impl When {
    /// `None` when there is something else in it: hours, seasons, weather.
    fn read(v: &str) -> Option<Self> {
        let mut out = Self::default();
        let mut rest = v;
        loop {
            // "AND" is written in capitals, but not by everyone.
            let at = rest
                .as_bytes()
                .windows(5)
                .position(|w| w.eq_ignore_ascii_case(b" and "));
            let atom = at.map_or(rest, |i| &rest[..i]).trim();
            out.atom(atom)?;
            match at {
                Some(i) => rest = &rest[i + 5..],
                None => return Some(out),
            }
        }
    }

    fn atom(&mut self, v: &str) -> Option<()> {
        match v {
            "hgv" | "goods" | "motor_vehicle" | "vehicle" => return Some(()),
            "destination" | "delivery" => {
                self.usage = true;
                return Some(());
            }
            "hazmat" => {
                self.hazmat = true;
                return Some(());
            }
            _ => {}
        }
        let at = v.find(['<', '>'])?;
        let more = v.as_bytes()[at] == b'>';
        let value = &v[at + 1..];
        let (value, equal) = match value.strip_prefix('=') {
            Some(v) => (v, true),
            None => (value, false),
        };
        let q = match v[..at].trim() {
            "height" => HEIGHT,
            "width" => WIDTH,
            "length" => LENGTH,
            "weight" | "weightrating" | "maxweight" | "maxweightrating" | "gcweight"
            | "gcweightrating" => WEIGHT,
            "axleload" => AXLE,
            _ => return None,
        };
        let x = if q == WEIGHT || q == AXLE {
            tonnes(value)?
        } else {
            metres(value)?
        };
        // The largest vehicle on the small side of the comparison.
        let x = if more == equal { x.checked_sub(1)? } else { x };
        let to = if more {
            &mut self.over
        } else {
            &mut self.under
        };
        to.get_or_insert((q, x));
        Some(())
    }
}

// ------------------------------------------------------------------ units --

/// A number in front and the rest; a decimal comma is common in the region.
fn number(v: &str) -> Option<(f64, &str)> {
    let v = v.trim();
    let end = v
        .find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',')
        .unwrap_or(v.len());
    let n: f64 = v[..end].replace(',', ".").parse().ok()?;
    Some((n, v[end..].trim()))
}

/// Hundredths, rounded down; more than fits is no limit for any vehicle.
fn hundredths(v: f64) -> Option<u16> {
    (v.is_finite() && v >= 0.0).then(|| (v * 100.0 + 1e-6).min(65_534.0) as u16)
}

/// Length in cm. Without a unit — metres.
fn metres(v: &str) -> Option<u16> {
    let (n, unit) = number(v)?;
    let m = match unit {
        "" | "m" | "м" | "metre" | "metres" | "meter" | "meters" => n,
        "cm" | "см" => n / 100.0,
        "mm" | "мм" => n / 1000.0,
        "ft" | "feet" => n * 0.3048,
        "in" | "\"" => n * 0.0254,
        _ => {
            // 12'6"
            let rest = unit.strip_prefix('\'')?.trim();
            let inches = if rest.is_empty() {
                0.0
            } else {
                let (i, end) = number(rest)?;
                if !matches!(end, "" | "\"" | "in") {
                    return None;
                }
                i
            };
            (n * 12.0 + inches) * 0.0254
        }
    };
    hundredths(m)
}

/// Weight in units of 10 kg. Without a unit — tonnes.
fn tonnes(v: &str) -> Option<u16> {
    let (n, unit) = number(v)?;
    let t = match unit {
        "" | "t" | "т" | "tonnes" | "mt" => n,
        "kg" | "кг" => n / 1000.0,
        "st" => n * 0.907_184_74,
        "lt" => n * 1.016_046_908_8,
        "lbs" | "lb" => n * 0.000_453_592_37,
        "cwt" => n * 0.050_802_345_44,
        _ => return None,
    };
    hundredths(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units() {
        for (v, cm) in [
            ("3.5", 350),
            ("3,5", 350),
            ("4.0 m", 400),
            ("350 cm", 350),
            ("12'6\"", 381),
            ("12'", 365),
            ("12 ft", 365),
            ("4.1", 410),
            ("725", 65_534),
        ] {
            assert_eq!(metres(v), Some(cm), "{v}");
        }
        for (v, t) in [
            ("3.5", 350),
            ("3.5t", 350),
            ("7500 kg", 750),
            ("20 st", 1814),
            ("10000 lbs", 453),
        ] {
            assert_eq!(tonnes(v), Some(t), "{v}");
        }
        for bad in [
            "",
            "default",
            "none",
            "Not set",
            "below_default",
            "-3",
            "3.5.1",
            "4 parsec",
            "1'x",
            ".",
            "é",
        ] {
            assert_eq!(metres(bad), None, "{bad}");
            assert_eq!(tonnes(bad), None, "{bad}");
        }
    }

    #[test]
    fn conditions() {
        let when = |v| When::read(v);
        let over = |q, x| When {
            over: Some((q, x)),
            ..When::default()
        };
        assert_eq!(when("weight>7.5"), Some(over(WEIGHT, 750)));
        assert_eq!(when("weight >= 7.5"), Some(over(WEIGHT, 749)));
        assert_eq!(when("length > 12 m and hgv"), Some(over(LENGTH, 1200)));
        assert_eq!(
            when("weight<3.5").and_then(|w| w.under),
            Some((WEIGHT, 349))
        );
        assert_eq!(
            when("weight<=3.5").and_then(|w| w.under),
            Some((WEIGHT, 350))
        );
        assert!(when("destination").is_some_and(|w| w.usage));
        for unknown in [
            "Mo-Fr 08:00-10:30",
            "10:00-20:00 AND temperature>+25℃",
            "weight>7.5 AND Mo-Fr",
            "weight>x",
            "",
            ">",
            "weight>",
            "axles>2",
        ] {
            assert_eq!(when(unknown), None, "{unknown}");
        }
        let list: Vec<_> = clauses("no @ (Mo-Fr 08:00-10:00; Sa); yes @ hgv; junk;; x@").collect();
        assert_eq!(
            list,
            [("no", "Mo-Fr 08:00-10:00; Sa"), ("yes", "hgv"), ("x", "")]
        );
    }
}
