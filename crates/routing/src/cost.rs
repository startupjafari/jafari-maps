//! What a route costs. Weights are in 0.1 s; for a car they equal the travel
//! time, for the others roads with heavy traffic weigh more than they last.

use crate::format::{Seg, class, flag, node};

pub const CAR: usize = 0;
pub const FOOT: usize = 1;
pub const BIKE: usize = 2;
pub const PROFILES: usize = 3;

/// Metres per second along a directed segment; `None` when it is closed.
pub fn speed(s: &Seg, profile: usize, dir: usize) -> Option<f64> {
    let v = s.speed[profile * 2 + dir];
    let unit = if profile == CAR { 1.0 } else { 0.2 };
    (v > 0).then(|| f64::from(v) * unit / 3.6)
}

/// Travel time in seconds.
pub fn duration(s: &Seg, profile: usize, dir: usize) -> Option<f64> {
    speed(s, profile, dir).map(|v| s.metres() / v)
}

fn dislike(s: &Seg, profile: usize) -> f64 {
    match (profile, s.class) {
        (FOOT, class::TRUNK) => 1.5,
        (FOOT, class::PRIMARY) => 1.15,
        (BIKE, class::TRUNK) => 1.9,
        (BIKE, class::PRIMARY) => 1.45,
        (BIKE, class::SECONDARY) => 1.2,
        (BIKE, class::CYCLEWAY) => 0.9,
        _ => 1.0,
    }
}

pub fn weight(s: &Seg, profile: usize, dir: usize) -> Option<u32> {
    let t = duration(s, profile, dir)? * dislike(s, profile);
    Some(((t * 10.0).round() as u32).max(1))
}

/// Extra weight, but not time, of a private gate: it keeps through traffic
/// away without cutting off the houses behind it.
pub fn gate_weight(flags: u16, profile: usize) -> u32 {
    let private = if profile == CAR {
        node::PRIVATE_CAR
    } else {
        node::PRIVATE_FOOT
    };
    if flags & private != 0 { 3000 } else { 0 }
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
        if profile == CAR && fast && !t.dead_end {
            return None;
        }
        s += match (profile, t.dead_end) {
            (CAR, true) => 15.0,
            (CAR, false) => 25.0,
            _ => 5.0,
        };
    } else {
        if t.node & (node::BLOCK_CAR << profile) != 0 {
            return None;
        }
        let both_round = t.from.flags & t.to.flags & flag::ROUNDABOUT != 0;
        if t.roads > 2 && !both_round {
            // Nothing below 25 degrees, the full cost from a right angle on.
            let bend = ((t.angle.abs() - 25.0) / 65.0).clamp(0.0, 1.4);
            let full = match (profile, t.angle < 0.0) {
                (CAR, true) => 8.0,
                (CAR, false) => 4.0,
                (_, true) => 3.0,
                (_, false) => 1.0,
            };
            s += bend * full;
        }
    }
    let signal = [node::SIGNAL_FORWARD, node::SIGNAL_BACKWARD][t.from_dir];
    if t.node & signal != 0 {
        s += if profile == CAR { 9.0 } else { 7.0 };
    }
    if t.node & node::GATE != 0 && !t.reverse {
        s += if profile == CAR { 8.0 } else { 2.0 };
    }
    if t.node & node::TOLL != 0 && profile == CAR {
        s += 15.0;
    }
    if t.node & node::BORDER != 0 {
        s += 600.0;
    }
    if t.to.flags & flag::FERRY != 0 && t.from.flags & flag::FERRY == 0 {
        s += 300.0; // Waiting and boarding.
    }
    Some((s * 10.0) as u32 + gate_weight(t.node, profile))
}
