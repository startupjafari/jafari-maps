//! Turn-by-turn instructions.
//!
//! A manoeuvre is reported only where a driver has a choice; bends, side
//! yards and changes of road attributes are passed in silence.

use crate::cost::{FOOT, motor};
use crate::format::{Damaged, Seg, class, flag};
use crate::phrases::{Kind, Lang, Phrase, instruction};
use crate::route::{Engine, Maneuver, Modifier, Step, round};
use geocore::{Coord, geodesy};

/// A travelled piece of road.
pub struct Travel {
    pub segment: u32,
    /// Where it starts in the geometry of the route.
    pub index: usize,
    pub distance: f64,
    pub duration: f64,
}

pub struct Arrival {
    pub wanted: [f64; 2],
    pub snapped: [f64; 2],
    pub off: f64,
    pub last: bool,
}

/// Name for a language from the record `[name, kk, ru, en, ref]`.
pub fn localized<'a>(name: &[&'a str; 5], lang: Lang) -> &'a str {
    let own = match lang {
        Lang::Kk => name[1],
        Lang::Ru => name[2],
        Lang::En => name[3],
    };
    if own.is_empty() { name[0] } else { own }
}

struct Event {
    /// The manoeuvre happens before this piece.
    at: usize,
    maneuver: Maneuver,
    modifier: Option<Modifier>,
    exit: Option<u32>,
    angle: f64,
    /// The piece that names the road, if not `at`.
    named: usize,
    kind: Kind,
}

/// What to say, with the angle of the turn.
type Said = (Maneuver, Modifier, f64, Kind);

fn bend(angle: f64) -> Modifier {
    let a = angle.abs();
    let right = angle > 0.0;
    match (a, right) {
        (a, true) if a < 50.0 => Modifier::SlightRight,
        (a, false) if a < 50.0 => Modifier::SlightLeft,
        (a, true) if a <= 130.0 => Modifier::Right,
        (a, false) if a <= 130.0 => Modifier::Left,
        (_, true) => Modifier::SharpRight,
        (_, false) => Modifier::SharpLeft,
    }
}

impl Engine<'_> {
    fn is_round(&self, d: u32) -> Result<bool, Damaged> {
        Ok(self.profile != FOOT && self.view.seg(d)?.flags & flag::ROUNDABOUT != 0)
    }

    /// Are two pieces parts of one street?
    fn same_road(&self, a: &Seg, b: &Seg) -> Result<bool, Damaged> {
        if a.name == b.name {
            return Ok(a.name != 0);
        }
        let (a, b) = (self.view.name(a.name)?, self.view.name(b.name)?);
        let eq = |i: usize| !a[i].is_empty() && a[i] == b[i];
        // A numbered road keeps its number while streets change on it.
        Ok(eq(0) || (eq(4) && (a[0].is_empty() || b[0].is_empty())))
    }

    /// What to say at the junction between two pieces, if anything.
    fn decide(&self, a: u32, b: u32) -> Result<Option<Said>, Damaged> {
        let angle = self.view.angle(a, b)?;
        if b == a ^ 1 {
            return Ok(Some((Maneuver::Uturn, Modifier::Left, 180.0, Kind::Plain)));
        }
        let (sa, sb) = (&self.view.seg(a)?, &self.view.seg(b)?);
        let ferry = |s: &Seg| s.flags & flag::FERRY != 0;
        if ferry(sb) && !ferry(sa) {
            return Ok(Some((
                Maneuver::Continue,
                Modifier::Straight,
                angle,
                Kind::Ferry,
            )));
        }
        let car = self.profile != FOOT;
        let around = || -> Result<_, Damaged> { self.view.leaving(self.view.ends(b)?.0) };
        let mut others: Vec<(f64, Seg)> = Vec::new();
        for d in around()? {
            if d == b || d == a ^ 1 || !self.open(d) {
                continue;
            }
            let s = self.view.seg(d)?;
            // Yards and tracks beside a real road are not a choice.
            if car && s.class >= class::SERVICE && sb.class < class::SERVICE {
                continue;
            }
            others.push((self.view.angle(a, d)?, s));
        }
        let same = self.same_road(sa, sb)?;
        let renamed = || -> Result<_, Damaged> {
            let named =
                |s: &Seg| -> Result<bool, Damaged> { Ok(!self.view.name(s.name)?[0].is_empty()) };
            let before = ferry(sa) || named(sa)?;
            Ok((car && !same && before && named(sb)?).then_some((
                Maneuver::Continue,
                Modifier::Straight,
                angle,
                Kind::Plain,
            )))
        };
        let (from_link, to_link) = (sa.flags & flag::LINK != 0, sb.flags & flag::LINK != 0);
        if car && from_link && !to_link && angle.abs() < 45.0 {
            // Another carriageway flows into the same road.
            let mut joined = false;
            for d in around()? {
                let s = self.view.seg(d)?;
                joined |= d != a ^ 1
                    && d != b
                    && self.open(d ^ 1)
                    && s.flags & flag::LINK == 0
                    && s.class <= class::TERTIARY
                    && self.view.angle(d ^ 1, b)?.abs() < 45.0;
            }
            if joined {
                let side = if angle < 0.0 {
                    Modifier::SlightLeft
                } else {
                    Modifier::SlightRight
                };
                return Ok(Some((Maneuver::Merge, side, angle, Kind::Plain)));
            }
        }
        if others.is_empty() {
            return if angle.abs() < 50.0 {
                renamed()
            } else {
                Ok(None)
            };
        }
        // Rivals leave in nearly the same direction.
        let rival = others
            .iter()
            .filter(|o| o.0.abs() < 45.0)
            .min_by(|x, y| x.0.abs().total_cmp(&y.0.abs()));
        if car && to_link && !from_link {
            let modifier = match rival {
                Some(o) if angle.abs() < 50.0 && o.0 > angle => Modifier::SlightLeft,
                Some(_) if angle.abs() < 50.0 => Modifier::SlightRight,
                _ => bend(angle),
            };
            return Ok(Some((Maneuver::Ramp, modifier, angle, Kind::Plain)));
        }
        if angle.abs() < 35.0 {
            let Some((other, s)) = &rival else {
                return renamed();
            };
            let to_side = s.flags & flag::LINK != 0 && !to_link;
            let main = to_side || sb.class < s.class || same && !self.same_road(sa, s)?;
            if main && (to_side || angle.abs() <= other.abs() + 15.0)
                || angle.abs() + 20.0 < other.abs() && sb.class <= s.class
            {
                return renamed();
            }
            if !car && angle.abs() < 20.0 && angle.abs() <= other.abs() {
                return Ok(None);
            }
            let side = if *other > angle {
                Modifier::SlightLeft
            } else {
                Modifier::SlightRight
            };
            return Ok(Some((Maneuver::Turn, side, angle, Kind::Fork)));
        }
        // The main road itself bends.
        let main = others.iter().all(|o| o.1.class > sb.class);
        if same && main && rival.is_none() && angle.abs() < 60.0 {
            return Ok(None);
        }
        Ok(Some((Maneuver::Turn, bend(angle), angle, Kind::Plain)))
    }

    /// Exits passed at the end of a roundabout piece.
    fn exits(&self, d: u32) -> Result<u32, Damaged> {
        let mut n = 0;
        for o in self.view.leaving(self.view.ends(d)?.1)? {
            if self.open(o) && !self.is_round(o)? {
                n += 1;
            }
        }
        Ok(n)
    }

    fn events(&self, t: &[Travel]) -> Result<Vec<Event>, Damaged> {
        let mut out: Vec<Event> = Vec::new();
        let mut i = 1;
        // A route may begin on a roundabout.
        let mut inside = self.is_round(t[0].segment)?.then_some((0, 0));
        while i < t.len() || inside.is_some() {
            if let Some((entry, mut exit)) = inside.take() {
                // `entry` is the first piece on the circle.
                let mut k = entry;
                while k + 1 < t.len() && self.is_round(t[k + 1].segment)? {
                    exit += self.exits(t[k].segment)?;
                    k += 1;
                }
                let leaves = k + 1 < t.len();
                let angle = if entry > 0 && leaves {
                    self.view.angle(t[entry - 1].segment, t[k + 1].segment)?
                } else {
                    0.0
                };
                out.push(Event {
                    at: entry.max(1),
                    maneuver: Maneuver::Roundabout,
                    modifier: (entry > 0 && leaves).then(|| {
                        if angle.abs() < 35.0 {
                            Modifier::Straight
                        } else {
                            bend(angle)
                        }
                    }),
                    exit: leaves.then_some(exit + 1),
                    angle: 0.0,
                    named: if leaves { k + 1 } else { k },
                    kind: Kind::Plain,
                });
                if entry == 0 && !leaves {
                    out.pop(); // The whole leg is on the circle.
                }
                i = k + 2;
                continue;
            }
            if self.is_round(t[i].segment)? {
                inside = Some((i, 0));
                continue;
            }
            if let Some((maneuver, modifier, angle, kind)) =
                self.decide(t[i - 1].segment, t[i].segment)?
            {
                out.push(Event {
                    at: i,
                    maneuver,
                    modifier: (maneuver != Maneuver::Uturn).then_some(modifier),
                    exit: None,
                    angle,
                    named: i,
                    kind,
                });
            }
            i += 1;
        }
        Ok(out)
    }

    /// Joins manoeuvres that a driver performs as one: crossing the gap
    /// between carriageways, turning at a junction drawn with several nodes.
    fn join(&self, t: &[Travel], events: Vec<Event>, lang: Lang) -> Result<Vec<Event>, Damaged> {
        let name = |i: usize| -> Result<&str, Damaged> {
            let name = self.view.name(self.view.seg(t[i].segment)?.name)?;
            Ok(localized(&name, lang))
        };
        // Changes of name are worth a word only when they are visible in this
        // language and last: spellings differ from one block to the next.
        let mut kept: Vec<Event> = Vec::new();
        let mut current = name(0)?;
        let mut events = events.into_iter().peekable();
        while let Some(e) = events.next() {
            let new = name(e.named)?;
            if e.maneuver == Maneuver::Continue && e.kind != Kind::Ferry {
                let until = events.peek().map_or(t.len(), |n| n.at);
                let length: f64 = t[e.at..until].iter().map(|x| x.distance).sum();
                if new == current || length < 150.0 {
                    continue;
                }
            }
            current = new;
            kept.push(e);
        }
        let mut out: Vec<Event> = Vec::new();
        for e in kept {
            // Stepping aside to cross a street is not a change of direction.
            if let Some(p) = out.last()
                && !motor(self.profile)
                && p.maneuver == Maneuver::Turn
                && e.maneuver == Maneuver::Turn
                && p.angle * e.angle < 0.0
                && (p.angle + e.angle).abs() < 35.0
                && t[p.at..e.at].iter().map(|x| x.distance).sum::<f64>() < 25.0
            {
                out.pop();
                continue;
            }
            if let Some(p) = out.last_mut()
                && self.profile != FOOT
                && p.maneuver == Maneuver::Turn
                && e.maneuver == Maneuver::Turn
                && p.angle * e.angle > 0.0
            {
                let between: f64 = t[p.at..e.at].iter().map(|x| x.distance).sum();
                let total = p.angle + e.angle;
                let (a, b) = (
                    &self.view.seg(t[p.at - 1].segment)?,
                    &self.view.seg(t[e.at].segment)?,
                );
                if between < 45.0 && total.abs() > 150.0 && self.same_road(a, b)? {
                    p.maneuver = Maneuver::Uturn;
                    p.modifier = None;
                    (p.angle, p.named) = (total, e.at);
                    continue;
                }
                if between < 20.0 && total.abs() < 135.0 {
                    p.modifier = Some(bend(total));
                    p.kind = Kind::Plain;
                    (p.angle, p.named) = (total, e.at);
                    continue;
                }
            }
            out.push(e);
        }
        Ok(out)
    }
}

/// Bearing of the route at a point of its geometry.
fn bearing_at(geometry: &[[f64; 2]], index: usize) -> f64 {
    let c = |p: &[f64; 2]| Coord::from_degrees(p[0], p[1]);
    let Some(start) = geometry.get(index).map(c) else {
        return 0.0;
    };
    let mut end = start;
    for p in geometry[index + 1..].iter().take(20).map(c) {
        end = p;
        if geodesy::haversine(start, p) >= 10.0 {
            break;
        }
    }
    if end == start {
        return 0.0;
    }
    geodesy::bearing(start, end)
}

pub(crate) fn steps(
    engine: &Engine,
    t: &[Travel],
    geometry: &[[f64; 2]],
    start: usize,
    arrival: &Arrival,
    lang: Lang,
) -> Result<Vec<Step>, Damaged> {
    let mut events = vec![Event {
        at: 0,
        maneuver: Maneuver::Depart,
        modifier: None,
        exit: None,
        angle: 0.0,
        named: 0,
        kind: Kind::Plain,
    }];
    let found = engine.events(t)?;
    events.extend(engine.join(t, found, lang)?);
    let mut out = Vec::with_capacity(events.len() + 1);
    for (i, e) in events.iter().enumerate() {
        let until = events.get(i + 1).map_or(t.len(), |n| n.at);
        let part = &t[e.at..until];
        let index = if e.at == 0 { start } else { t[e.at].index };
        // The bearing after a roundabout is the one on the way out.
        let after = if e.maneuver == Maneuver::Depart {
            start
        } else {
            t[e.named].index
        };
        let bearing = bearing_at(geometry, after);
        let name = engine
            .view
            .name(engine.view.seg(t[e.named].segment)?.name)?;
        let (name, reference) = (localized(&name, lang), name[4]);
        out.push(Step {
            maneuver: e.maneuver,
            modifier: e.modifier,
            exit: e.exit,
            name: name.to_owned(),
            reference: reference.to_owned(),
            distance: round(part.iter().map(|p| p.distance).sum()),
            duration: round(part.iter().map(|p| p.duration).sum()),
            position: geometry[index],
            geometry_index: index,
            bearing_after: bearing.round() as u16 % 360,
            instruction: instruction(
                lang,
                &Phrase {
                    maneuver: e.maneuver,
                    modifier: e.modifier,
                    exit: e.exit,
                    name,
                    reference,
                    bearing,
                    last: arrival.last,
                    kind: e.kind,
                },
            ),
        });
    }
    // Arrival.
    let end = geometry.len() - 1;
    let mut before = end;
    while before > start && geometry[before] == geometry[end] {
        before -= 1;
    }
    let point = |p: [f64; 2]| Coord::from_degrees(p[0], p[1]);
    let (a, z) = (point(geometry[before]), point(geometry[end]));
    let heading = if a == z { 0.0 } else { geodesy::bearing(a, z) };
    // Too close to the axis of the road to speak about its sides.
    let modifier = (arrival.off > 5.0 && a != z).then(|| {
        let to = geodesy::bearing(point(arrival.snapped), point(arrival.wanted));
        if crate::import::normalize(to - heading) > 0.0 {
            Modifier::Right
        } else {
            Modifier::Left
        }
    });
    let name = match t.last() {
        Some(l) => engine.view.name(engine.view.seg(l.segment)?.name)?,
        None => [""; 5],
    };
    let (name, reference) = (localized(&name, lang), name[4]);
    out.push(Step {
        maneuver: Maneuver::Arrive,
        modifier,
        exit: None,
        name: name.to_owned(),
        reference: reference.to_owned(),
        distance: 0.0,
        duration: 0.0,
        position: geometry[end],
        geometry_index: end,
        bearing_after: heading.round() as u16 % 360,
        instruction: instruction(
            lang,
            &Phrase {
                maneuver: Maneuver::Arrive,
                modifier,
                exit: None,
                name,
                reference,
                bearing: heading,
                last: arrival.last,
                kind: Kind::Plain,
            },
        ),
    });
    Ok(out)
}
