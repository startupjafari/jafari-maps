//! What a route costs. Weights are in 0.1 s; for a car they equal the travel
//! time, for the others roads with heavy traffic weigh more than they last.

use crate::format::{Seg, class, flag, node};
use crate::slope::LEVEL;

pub const CAR: usize = 0;
pub const FOOT: usize = 1;
pub const BIKE: usize = 2;
pub const TRUCK: usize = 3;
pub const PROFILES: usize = 4;

/// Drives in the traffic, by its rules.
pub fn motor(profile: usize) -> bool {
    matches!(profile, CAR | TRUCK)
}

/// Metres per second along a directed segment; `None` when it is closed.
pub fn speed(s: &Seg, profile: usize, dir: usize) -> Option<f64> {
    let v = s.speed[profile * 2 + dir];
    let unit = if motor(profile) { 1.0 } else { 0.2 };
    (v > 0).then(|| f64::from(v) * unit / 3.6)
}

/// How much longer a directed segment takes because of its slopes. `grades`
/// is empty when heights are not known.
pub fn grade(grades: &[[u16; 4]], directed: u32, profile: usize) -> f64 {
    match grades.get(directed as usize / 2) {
        Some(g) if !motor(profile) => {
            f64::from(g[(profile - 1) * 2 + (directed & 1) as usize]) / f64::from(LEVEL)
        }
        _ => 1.0,
    }
}

/// Travel time in seconds; `grade` as given by [`grade`].
pub fn duration(s: &Seg, profile: usize, dir: usize, grade: f64) -> Option<f64> {
    speed(s, profile, dir).map(|v| s.metres() / v * grade)
}

fn dislike(s: &Seg, profile: usize) -> f64 {
    match (profile, s.class) {
        (FOOT, class::TRUNK) => 1.5,
        (FOOT, class::PRIMARY) => 1.15,
        (BIKE, class::TRUNK) => 1.9,
        (BIKE, class::PRIMARY) => 1.45,
        (BIKE, class::SECONDARY) => 1.2,
        (BIKE, class::CYCLEWAY) => 0.9,
        // Streets with houses and yards are no short cut for a truck.
        (TRUCK, class::RESIDENTIAL | class::LIVING_STREET | class::SERVICE | class::TRACK) => 1.5,
        _ => 1.0,
    }
}

pub fn weight(s: &Seg, profile: usize, dir: usize, grade: f64) -> Option<u32> {
    let t = duration(s, profile, dir, grade)? * dislike(s, profile);
    Some(((t * 10.0).round() as u32).max(1))
}

/// Extra weight, but not time, of a private gate: it keeps through traffic
/// away without cutting off the houses behind it.
pub fn gate_weight(flags: u16, profile: usize) -> u32 {
    let private = match profile {
        CAR => node::PRIVATE_CAR,
        TRUCK => node::PRIVATE_TRUCK,
        _ => node::PRIVATE_FOOT,
    };
    if flags & private != 0 { 3000 } else { 0 }
}

/// Cost of arriving at a junction on foot.
pub fn arrival(flags: u16) -> u32 {
    let gate = if flags & node::GATE != 0 { 20 } else { 0 };
    let border = if flags & node::BORDER != 0 { 6000 } else { 0 };
    gate + border + gate_weight(flags, FOOT)
}

/// Everything about passing from one directed segment to another.
pub struct Turn<'a> {
    pub from: &'a Seg,
    pub from_dir: usize,
    pub to: &'a Seg,
    pub reverse: bool,
    /// Degrees, clockwise positive, in `[-180, 180]`.
    pub angle: f64,
    pub node: u16,
    /// Roads the profile can use at this junction.
    pub roads: usize,
    /// Nothing but turning back is possible.
    pub dead_end: bool,
}

/// Cost of a turn, `None` when it is impossible. Traffic keeps to the right,
/// so left turns cross the oncoming flow and cost more.
pub fn turn(profile: usize, t: &Turn) -> Option<u32> {
    let mut s = 0.0;
    if t.reverse {
        let fast = t.from.flags & (flag::MOTORWAY | flag::LINK | flag::ROUNDABOUT) != 0;
        if motor(profile) && fast && !t.dead_end {
            return None;
        }
        s += match (profile, t.dead_end) {
            (CAR, true) => 15.0,
            (CAR, false) => 25.0,
            (TRUCK, true) => 60.0,
            (TRUCK, false) => 90.0,
            _ => 5.0,
        };
    } else {
        if t.node & node::block(profile) != 0 {
            return None;
        }
        let both_round = t.from.flags & t.to.flags & flag::ROUNDABOUT != 0;
        if t.roads > 2 && !both_round {
            // Nothing below 25 degrees, the full cost from a right angle on.
            let bend = ((t.angle.abs() - 25.0) / 65.0).clamp(0.0, 1.4);
            let full = match (profile, t.angle < 0.0) {
                (CAR, true) => 8.0,
                (CAR, false) => 4.0,
                (TRUCK, true) => 12.0,
                (TRUCK, false) => 8.0,
                (_, true) => 3.0,
                (_, false) => 1.0,
            };
            s += bend * full;
        }
    }
    let signal = [node::SIGNAL_FORWARD, node::SIGNAL_BACKWARD][t.from_dir];
    if t.node & signal != 0 {
        s += match profile {
            CAR => 9.0,
            TRUCK => 13.0,
            _ => 7.0,
        };
    }
    if t.node & node::GATE != 0 && !t.reverse {
        s += match profile {
            CAR => 8.0,
            TRUCK => 12.0,
            _ => 2.0,
        };
    }
    if t.node & node::TOLL != 0 && motor(profile) {
        s += 15.0;
    }
    if t.node & node::BORDER != 0 {
        s += if profile == TRUCK { 1800.0 } else { 600.0 };
    }
    if t.to.flags & flag::FERRY != 0 && t.from.flags & flag::FERRY == 0 {
        s += 300.0; // Waiting and boarding.
    }
    Some((s * 10.0) as u32 + gate_weight(t.node, profile))
}
