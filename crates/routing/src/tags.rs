//! OSM tags to routing attributes: classes, access, speeds, barriers.

use crate::cost;
use crate::format::{class, flag, node};
use crate::truck;
use geosource::pbf::Tags;

/// Permission of one travel mode on a way or a barrier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    No,
    Yes,
    /// Only as the beginning or the end of a route.
    Restricted,
}

pub fn access_value(v: &str) -> Option<Access> {
    Some(match v {
        "yes" | "permissive" | "designated" | "official" | "public" | "allowed" => Access::Yes,
        "destination" | "private" | "customers" | "delivery" | "permit" | "residents"
        | "residential" | "employees" => Access::Restricted,
        "no"
        | "agricultural"
        | "forestry"
        | "agricultural;forestry"
        | "military"
        | "emergency"
        | "use_sidepath"
        | "psv"
        | "bus"
        | "restricted"
        | "none" => Access::No,
        _ => return None,
    })
}

/// The most specific tag wins; `keys` go from specific to general.
fn access(tags: Tags, keys: &[&str], default: Access) -> Access {
    explicit(tags, keys).unwrap_or(default)
}

pub fn explicit(tags: Tags, keys: &[&str]) -> Option<Access> {
    keys.iter().find_map(|k| tags.get(k).and_then(access_value))
}

const CAR: [&str; 4] = ["motorcar", "motor_vehicle", "vehicle", "access"];
const BIKE: [&str; 3] = ["bicycle", "vehicle", "access"];
const FOOT: [&str; 2] = ["foot", "access"];

/// Routing attributes of a way that do not depend on its surroundings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct WayAttr {
    pub class: u8,
    pub flags: u32,
    /// Bits `profile * 2 + direction`: travel is allowed.
    pub open: u8,
    /// Posted limit by direction, km/h; 0 when unknown.
    pub limit: [u8; 2],
    /// The same for trucks only.
    pub truck_limit: [u8; 2],
    /// Speed the surface allows a car, km/h.
    pub cap: u8,
    /// Fixed car speed (service roads, tracks, ferries), km/h; 0 when unset.
    pub fixed: u8,
    /// Speeds in 0.2 km/h.
    pub foot: u8,
    pub bike: u8,
    /// Ferry crossing time in seconds; 0 when unknown.
    pub crossing: u32,
}

/// Units of the walking and cycling speeds: 0.2 km/h.
fn slow(kmh: f32) -> u8 {
    (kmh * 5.0).round().clamp(1.0, 255.0) as u8
}

/// General limits by the traffic code of a country (km/h).
fn zone_limit(v: &str) -> Option<f64> {
    let (country, zone) = v.split_once(':')?;
    if let Ok(n) = zone.trim_start_matches("zone").parse::<f64>() {
        return Some(n);
    }
    Some(match (country, zone) {
        (_, "living_street") => 20.0,
        (_, "walk") => 5.0,
        ("KZ" | "RU" | "BY" | "KG" | "TJ" | "TM" | "UZ" | "AZ" | "AM" | "GE" | "MD", "urban") => {
            60.0
        }
        (_, "urban") => 50.0,
        ("UZ", "rural") => 100.0,
        (_, "rural") => 90.0,
        ("KZ", "motorway") => 140.0,
        (_, "motorway") => 110.0,
        ("KZ", "trunk") => 110.0,
        (_, "trunk") => 90.0,
        _ => return None,
    })
}

/// `maxspeed` value in km/h.
pub fn parse_speed(v: &str) -> Option<u8> {
    let v = v.split([';', '|']).next()?.trim();
    let kmh = match v {
        "none" => 140.0,
        "walk" => 5.0,
        _ => {
            let digits = v
                .find(|c: char| !c.is_ascii_digit() && c != '.')
                .unwrap_or(v.len());
            if digits == 0 {
                zone_limit(v)?
            } else {
                let n: f64 = v[..digits].parse().ok()?;
                match v[digits..].trim() {
                    "" | "km/h" | "kmh" | "kph" | "км/ч" => n,
                    "mph" => n * 1.609_344,
                    "knots" => n * 1.852,
                    _ => return None,
                }
            }
        }
    };
    (kmh >= 1.0).then(|| kmh.round().min(160.0) as u8)
}

/// `duration` as `MM`, `HH:MM`, `HH:MM:SS` or `PT1H30M`, in seconds.
fn parse_duration(v: &str) -> Option<u32> {
    if let Some(iso) = v.strip_prefix("PT") {
        let (mut total, mut n) = (0u32, 0u32);
        for c in iso.chars() {
            match c {
                '0'..='9' => n = n.checked_mul(10)?.checked_add(c as u32 - 48)?,
                'H' | 'M' | 'S' => {
                    let unit = match c {
                        'H' => 3600,
                        'M' => 60,
                        _ => 1,
                    };
                    total = total.checked_add(n.checked_mul(unit)?)?;
                    n = 0;
                }
                _ => return None,
            }
        }
        return Some(total);
    }
    let mut parts = [0u32; 3];
    let mut n = 0;
    for p in v.split(':') {
        *parts.get_mut(n)? = p.trim().parse().ok().filter(|v| *v < 10_000)?;
        n += 1;
    }
    Some(match n {
        1 => parts[0] * 60,
        2 => parts[0] * 3600 + parts[1] * 60,
        _ => parts[0] * 3600 + parts[1] * 60 + parts[2],
    })
}

/// `(car cap, bicycle cap, unpaved)` of a surface.
fn surface(v: &str) -> Option<(u8, f32, bool)> {
    Some(match v {
        "asphalt" | "paved" | "concrete" | "chipseal" => (255, 30.0, false),
        "concrete:lanes" | "concrete:plates" | "metal" | "wood" => (60, 15.0, false),
        "paving_stones" | "bricks" => (50, 16.0, false),
        "sett" | "cobblestone" | "unhewn_cobblestone" => (30, 11.0, false),
        "compacted" => (60, 15.0, true),
        "fine_gravel" => (50, 14.0, true),
        "gravel" | "unpaved" | "pebblestone" => (45, 11.0, true),
        "dirt" | "ground" | "earth" | "soil" | "clay" | "rock" | "stone" => (30, 10.0, true),
        "grass" | "grass_paver" | "salt" | "snow" | "ice" | "woodchips" => (20, 8.0, true),
        "sand" => (15, 5.0, true),
        "mud" => (10, 4.0, true),
        _ => return None,
    })
}

/// Whether it is one of the roads that a light map has.
pub fn between_towns(a: &WayAttr) -> bool {
    matches!(
        a.class,
        class::MOTORWAY
            | class::TRUNK
            | class::PRIMARY
            | class::SECONDARY
            | class::TERTIARY
            | class::FERRY
    )
}

/// Attributes of a way, or `None` when nobody can travel along it.
pub fn way(tags: Tags) -> Option<(WayAttr, truck::Rules)> {
    let ferry = tags.get("route") == Some("ferry");
    let highway = tags.get("highway");
    let mut a = WayAttr {
        cap: 255,
        foot: slow(5.0),
        bike: slow(16.0),
        ..WayAttr::default()
    };
    // Defaults when no access tag says otherwise: [car, foot, bicycle].
    let (yes, no) = (Access::Yes, Access::No);
    let mut default = [yes; 3];
    if ferry {
        a.class = class::FERRY;
        a.flags |= flag::FERRY;
        a.crossing = tags.get("duration").and_then(parse_duration).unwrap_or(0);
        a.fixed = 12;
        a.foot = slow(12.0);
        a.bike = slow(12.0);
        // Cars only where the map says so: most small boats carry people.
        let car = matches!(
            tags.get("ferry"),
            Some("trunk" | "primary" | "secondary" | "tertiary" | "unclassified")
        );
        default = [if car { yes } else { no }, yes, yes];
    } else if let Some(h) = highway {
        let (base, link) = match h.strip_suffix("_link") {
            Some(b) => (b, true),
            None => (h, false),
        };
        if link {
            a.flags |= flag::LINK;
        }
        a.class = match base {
            "motorway" => class::MOTORWAY,
            "trunk" => class::TRUNK,
            "primary" => class::PRIMARY,
            "secondary" => class::SECONDARY,
            "tertiary" => class::TERTIARY,
            "unclassified" | "road" => class::UNCLASSIFIED,
            "residential" => class::RESIDENTIAL,
            "living_street" => class::LIVING_STREET,
            "service" => class::SERVICE,
            "track" => class::TRACK,
            "pedestrian" => class::PEDESTRIAN,
            "footway" | "corridor" | "platform" => class::FOOTWAY,
            "path" | "bridleway" => class::PATH,
            "cycleway" => class::CYCLEWAY,
            "steps" => class::STEPS,
            _ => return None,
        };
        match a.class {
            class::MOTORWAY => {
                a.flags |= flag::MOTORWAY;
                default = [yes, no, no];
            }
            class::LIVING_STREET => a.fixed = 12,
            class::SERVICE => {
                a.fixed = match tags.get("service") {
                    Some("parking_aisle" | "driveway" | "drive-through") => 10,
                    _ => 15,
                };
                if tags.get("service") == Some("emergency_access") {
                    default = [no, yes, yes];
                }
            }
            class::TRACK => {
                a.fixed = match tags.get("tracktype") {
                    Some("grade1") => 35,
                    Some("grade2") => 25,
                    Some("grade4") => 12,
                    Some("grade5") => 8,
                    _ => 18,
                };
                a.foot = slow(4.5);
                a.bike = slow(11.0);
            }
            // Pushing a bicycle along is walking.
            class::PEDESTRIAN | class::FOOTWAY => {
                default = [no, yes, yes];
                a.bike = slow(4.0);
            }
            class::PATH => {
                default = [no, yes, yes];
                a.bike = slow(10.0);
                a.foot = slow(4.5);
            }
            class::CYCLEWAY => {
                default = [no, yes, yes];
                a.bike = slow(18.0);
            }
            class::STEPS => {
                default = [no, yes, no];
                a.foot = slow(2.5);
            }
            _ => {}
        }
    } else if tags.get("man_made") == Some("pier") || tags.get("railway") == Some("platform") {
        a.class = class::FOOTWAY;
        default = [no, yes, no];
    } else {
        return None;
    }
    if tags.get("motorroad") == Some("yes") {
        default[1] = no;
        default[2] = no;
    }
    if tags.get("winter_road") == Some("yes")
        || tags.get("ice_road") == Some("yes")
        || matches!(tags.get("smoothness"), Some("impassable"))
    {
        default[0] = no;
    }

    let mut car = access(tags, &CAR, default[0]);
    let truck = truck::way(tags, default[0]);
    let mut foot = access(tags, &FOOT, default[1]);
    let mut bike = access(tags, &BIKE, default[2]);
    // A general `access=yes` does not turn a footpath into a road.
    if default[0] == no && explicit(tags, &CAR[..3]).is_none() && !ferry {
        car = no;
    }
    if a.class == class::MOTORWAY || tags.get("motorroad") == Some("yes") {
        if tags.get("foot").is_none() {
            foot = no;
        }
        if tags.get("bicycle").is_none() {
            bike = no;
        }
    }
    if a.class == class::STEPS && tags.get("bicycle").is_none() {
        bike = no;
    }
    if tags.get("bicycle") == Some("dismount") {
        bike = foot;
        a.bike = slow(4.0);
    } else if matches!(a.class, class::PEDESTRIAN | class::FOOTWAY)
        && matches!(
            tags.get("bicycle"),
            Some("yes" | "designated" | "permissive")
        )
    {
        a.bike = slow(12.0);
    }
    match tags.get("sac_scale") {
        Some("mountain_hiking") => a.foot = a.foot.min(slow(3.5)),
        Some("demanding_mountain_hiking") => a.foot = a.foot.min(slow(2.5)),
        // Climbing routes are not something to send a pedestrian along.
        Some("alpine_hiking" | "demanding_alpine_hiking" | "difficult_alpine_hiking") => foot = no,
        _ => {}
    }

    // Surface.
    let known = tags.get("surface").and_then(|v| {
        let v = v.split(';').next().unwrap_or(v).trim();
        surface(v)
    });
    match known {
        Some((cap, bike_cap, unpaved)) => {
            a.cap = cap;
            a.bike = a.bike.min(slow(bike_cap));
            if unpaved {
                a.flags |= flag::UNPAVED;
            }
        }
        None if a.class == class::TRACK && tags.get("tracktype") != Some("grade1") => {
            a.flags |= flag::UNPAVED;
        }
        None => {}
    }
    let smooth: Option<(u8, f32)> = match tags.get("smoothness") {
        Some("bad") => Some((40, 12.0)),
        Some("very_bad") => Some((20, 8.0)),
        Some("horrible") => Some((10, 5.0)),
        Some("very_horrible" | "impassable") => Some((5, 4.0)),
        _ => None,
    };
    if let Some((c, b)) = smooth {
        a.cap = a.cap.min(c);
        a.bike = a.bike.min(slow(b));
    }

    // Direction.
    let round = matches!(tags.get("junction"), Some("roundabout" | "circular"));
    if round {
        a.flags |= flag::ROUNDABOUT;
    }
    let oneway = |v: Option<&str>| match v {
        Some("yes" | "true" | "1") => Some(0b01u8),
        Some("-1" | "reverse") => Some(0b10),
        Some("no" | "false" | "0" | "alternating") => Some(0b11),
        // The direction depends on the time of day, which is not modelled.
        Some("reversible") => Some(0),
        _ => None,
    };
    let general = oneway(tags.get("oneway")).unwrap_or(
        if round || (a.class == class::MOTORWAY && a.flags & flag::LINK == 0) {
            0b01
        } else {
            0b11
        },
    );
    let truck_dirs = oneway(tags.get("oneway:hgv"))
        .or(oneway(tags.get("oneway:motor_vehicle")))
        .unwrap_or(general);
    let truck_open = (0..2)
        .filter(|d| truck.access[*d] != no)
        .fold(0, |m, d| m | 1 << d);
    // The strictest of two directions; `truck::way` leaves a street to
    // residents only as a whole.
    let truck_access = match truck.access {
        [Access::Restricted, _] | [_, Access::Restricted] => Access::Restricted,
        [Access::No, Access::No] => no,
        _ => yes,
    };
    let car_dirs = oneway(tags.get("oneway:motor_vehicle"))
        .or(oneway(tags.get("oneway:motorcar")))
        .unwrap_or(general);
    let contraflow = [
        "cycleway",
        "cycleway:left",
        "cycleway:right",
        "cycleway:both",
    ]
    .iter()
    .any(|k| tags.get(k).is_some_and(|v| v.starts_with("opposite")))
        || matches!(tags.get("cycleway:left:oneway"), Some("-1" | "no"))
        || matches!(tags.get("cycleway:right:oneway"), Some("-1" | "no"));
    let bike_dirs =
        oneway(tags.get("oneway:bicycle")).unwrap_or(if contraflow { 0b11 } else { general });
    let foot_dirs = oneway(tags.get("oneway:foot")).unwrap_or(0b11);
    for (p, acc, dirs) in [
        (cost::CAR, car, car_dirs),
        (cost::FOOT, foot, foot_dirs),
        (cost::BIKE, bike, bike_dirs),
        (cost::TRUCK, truck_access, truck_dirs & truck_open),
    ] {
        if acc != no {
            a.open |= dirs << (p * 2);
            if acc == Access::Restricted {
                a.flags |= flag::restricted(p);
            }
        }
    }
    if a.open == 0 {
        return None;
    }
    if ["bridge", "tunnel"]
        .iter()
        .any(|k| tags.get(k).is_some_and(|v| v != "no"))
    {
        a.flags |= flag::STRUCTURE;
    }

    let limit = [
        "maxspeed",
        "maxspeed:type",
        "source:maxspeed",
        "zone:maxspeed",
        "zone:traffic",
    ]
    .iter()
    .find_map(|k| tags.get(k).and_then(parse_speed));
    for (i, k) in ["maxspeed:forward", "maxspeed:backward"].iter().enumerate() {
        a.limit[i] = tags.get(k).and_then(parse_speed).or(limit).unwrap_or(0);
    }
    let own = |k: &str| tags.get(k).and_then(parse_speed);
    let hgv = own("maxspeed:hgv");
    a.truck_limit =
        ["maxspeed:hgv:forward", "maxspeed:hgv:backward"].map(|k| own(k).or(hgv).unwrap_or(0));
    Some((a, truck))
}

/// Truck speed in km/h.
pub fn truck_speed(a: &WayAttr, dir: usize, urban: bool) -> u8 {
    let mut b = *a;
    if a.truck_limit[dir] > 0 {
        b.limit[dir] = a.truck_limit[dir];
    }
    let car = car_speed(&b, dir, urban);
    if a.fixed > 0 && a.class != class::TRACK {
        return car; // Yards and ferries: nobody hurries there.
    }
    // The traffic code of Kazakhstan, 10.3: over 3.5 t no more than 90 km/h on
    // motorways and 70 elsewhere outside settlements. The share of the limit
    // really driven is the same as for cars.
    let cap = match (a.class, urban) {
        (class::MOTORWAY, _) => 85,
        (_, false) => 66,
        (_, true) => 51,
    };
    // Heavy vehicles gather speed slowly and suffer more from bad surfaces.
    let share = if a.flags & flag::UNPAVED != 0 {
        0.8
    } else if urban || a.flags & flag::LINK != 0 {
        0.9
    } else {
        1.0
    };
    ((f32::from(car) * share).round() as u8).min(cap).max(3)
}

/// Car speed in km/h once it is known whether the road is in a settlement.
pub fn car_speed(a: &WayAttr, dir: usize, urban: bool) -> u8 {
    // Typical free-flow speeds for roads without a posted limit under the
    // general limits of Kazakhstan: 60 in settlements, 90 outside, 140 on
    // motorways. Junction delays are counted separately.
    let default = match (a.class, a.flags & flag::LINK != 0) {
        (_, _) if a.fixed > 0 => a.fixed,
        (class::MOTORWAY, false) => [120, 85][usize::from(urban)],
        (class::MOTORWAY, true) => [60, 50][usize::from(urban)],
        (class::TRUNK, false) => [85, 54][usize::from(urban)],
        (class::PRIMARY, false) => [82, 50][usize::from(urban)],
        (class::SECONDARY, false) => [78, 46][usize::from(urban)],
        (class::TERTIARY, false) => [68, 42][usize::from(urban)],
        (_, true) => [50, 40][usize::from(urban)],
        (class::UNCLASSIFIED, _) => [50, 35][usize::from(urban)],
        (class::RESIDENTIAL, _) => 28,
        _ => 15,
    };
    let v = match a.limit[dir] {
        0 => default,
        limit => {
            let real = f32::from(limit) * if urban { 0.85 } else { 0.94 };
            let real = real.round().max(3.0) as u8;
            match a.class {
                // A high limit on a yard road or a track is not its speed.
                class::RESIDENTIAL => real.min(40),
                class::LIVING_STREET | class::SERVICE | class::TRACK => real.min(a.fixed.max(20)),
                _ => real,
            }
        }
    };
    v.min(a.cap).max(3)
}

/// Routing flags of a node.
pub fn node(tags: Tags) -> u16 {
    let mut f = 0;
    if tags.get("highway") == Some("traffic_signals")
        || tags.get("crossing") == Some("traffic_signals")
    {
        f |= match tags
            .get("traffic_signals:direction")
            .or_else(|| tags.get("direction"))
        {
            Some("forward") => node::SIGNAL_FORWARD,
            Some("backward") => node::SIGNAL_BACKWARD,
            _ => node::SIGNAL_FORWARD | node::SIGNAL_BACKWARD,
        };
    }
    let Some(barrier) = tags.get("barrier") else {
        return f;
    };
    let car_default = match barrier {
        "bollard"
        | "block"
        | "jersey_barrier"
        | "log"
        | "debris"
        | "cycle_barrier"
        | "kissing_gate"
        | "turnstile"
        | "full-height_turnstile"
        | "stile"
        | "chain"
        | "motorcycle_barrier"
        | "planter"
        | "bump_gate"
        | "wicket_gate"
        | "rope"
        | "fence"
        | "wall"
        | "barrier_board"
        | "tyres" => Access::No,
        _ => Access::Yes,
    };
    let foot_default = match barrier {
        "fence" | "wall" => Access::No,
        _ => Access::Yes,
    };
    let bike_default = match barrier {
        "fence" | "wall" | "turnstile" | "full-height_turnstile" | "stile" => Access::No,
        _ => Access::Yes,
    };
    if matches!(
        barrier,
        "gate" | "lift_gate" | "swing_gate" | "sliding_gate" | "sally_port"
    ) {
        f |= node::GATE;
    }
    if barrier == "toll_booth" {
        f |= node::TOLL;
    }
    if barrier == "border_control" {
        f |= node::BORDER;
    }
    let locked = tags.get("locked") == Some("yes");
    for (keys, default, block, private) in [
        (&CAR[..], car_default, node::BLOCK_CAR, node::PRIVATE_CAR),
        (
            &FOOT[..],
            foot_default,
            node::BLOCK_FOOT,
            node::PRIVATE_FOOT,
        ),
        (
            &BIKE[..],
            bike_default,
            node::BLOCK_BIKE,
            node::PRIVATE_FOOT,
        ),
    ] {
        // `access=yes` on a bollard is about people, not cars.
        let mut a = match explicit(tags, keys) {
            Some(Access::Yes)
                if default == Access::No && explicit(tags, &keys[..keys.len() - 1]).is_none() =>
            {
                Access::No
            }
            Some(v) => v,
            None => default,
        };
        if locked && a == Access::Yes {
            a = Access::Restricted;
        }
        match a {
            Access::No => f |= block,
            Access::Restricted => f |= private,
            Access::Yes => {}
        }
    }
    // Trucks follow the same rules under names of their own.
    let mut a = truck::barrier(tags).unwrap_or(car_default);
    let own = ["hgv", "motor_vehicle", "vehicle"];
    if car_default == Access::No && explicit(tags, &own).is_none() {
        a = Access::No;
    }
    if locked && a == Access::Yes {
        a = Access::Restricted;
    }
    match a {
        Access::No => f |= node::BLOCK_TRUCK,
        Access::Restricted => f |= node::PRIVATE_TRUCK,
        Access::Yes => {}
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speeds() {
        assert_eq!(parse_speed("60"), Some(60));
        assert_eq!(parse_speed("60 km/h"), Some(60));
        assert_eq!(parse_speed("40 mph"), Some(64));
        assert_eq!(parse_speed("KZ:urban"), Some(60));
        assert_eq!(parse_speed("KZ:rural"), Some(90));
        assert_eq!(parse_speed("KZ:motorway"), Some(140));
        assert_eq!(parse_speed("RU:zone30"), Some(30));
        assert_eq!(parse_speed("KZ:40"), Some(40));
        assert_eq!(parse_speed("80;60"), Some(80));
        for bad in ["", "signals", "0", "fast", "60 parsec", "nan"] {
            assert_eq!(parse_speed(bad), None, "{bad}");
        }
    }

    #[test]
    fn durations() {
        assert_eq!(parse_duration("20"), Some(1200));
        assert_eq!(parse_duration("01:30"), Some(5400));
        assert_eq!(parse_duration("00:10:30"), Some(630));
        assert_eq!(parse_duration("PT1H5M"), Some(3900));
        for bad in ["", "x", "1:2:3:4", "PT9X", "99999999999"] {
            assert_eq!(parse_duration(bad), None, "{bad}");
        }
    }
}
