//! The daily changes of the whole world: where they are, and which of them an
//! extract needs.

use super::{Broken, State, place};
use crate::fetch::{Checksum, Client, FetchError, Plan, Remote};
use crate::pbf::Header;
use crate::registry;

/// Names the stream in the header of an extract, as other programs do.
/// Nothing is downloaded from there: its robots.txt does not want programs.
pub const STREAM: &str = "https://planet.openstreetmap.org/replication/day";
/// The same files in the Registry of Open Data on AWS, published for programs:
/// <https://registry.opendata.aws/osm/>.
const MIRROR: &str = "https://osm-planet-eu-central-1.s3.dualstack.eu-central-1.amazonaws.com/planet/replication/day";

pub const DAY: i64 = 86_400;
/// An extract older than this is not worth its changes, about 100 MB a day.
pub const MOST_DAYS: usize = 370;
/// Requests or files looked at to find the first change.
const MOST_STEPS: usize = 60;
const STATE_LIMIT: u64 = 4096;

/// Directory of a day under `sources/osm/`.
pub const REGION: &str = "changes-day";

pub fn latest(client: &Client) -> Result<State, FetchError> {
    parse(&client.text(&format!("{MIRROR}/state.txt"), STATE_LIMIT)?)
}

fn parse(text: &str) -> Result<State, FetchError> {
    State::parse(text).ok_or(FetchError::Unknown("the state of the changes"))
}

fn url(sequence: i64, extension: &str) -> Result<String, FetchError> {
    let place = place(sequence).ok_or(FetchError::Unknown("the number of the changes"))?;
    Ok(format!("{MIRROR}/{place}.{extension}"))
}

pub fn state(client: &Client, sequence: i64) -> Result<State, FetchError> {
    parse(&client.text(&url(sequence, "state.txt")?, STATE_LIMIT)?)
}

/// The changes of one day, ready to download.
pub fn plan(client: &Client, sequence: i64) -> Result<Plan, FetchError> {
    let url = url(sequence, "osc.gz")?;
    let bytes = client.head(&url)?.size()?;
    Ok(Plan {
        source: &registry::OSM,
        region: REGION.into(),
        version: sequence.to_string(),
        files: vec![Remote {
            name: file_name(sequence),
            url,
            bytes,
            checksum: Checksum::Unpublished,
        }],
    })
}

pub fn file_name(sequence: i64) -> String {
    format!("{sequence}.osc.gz")
}

/// The states of all changes that an extract needs, the oldest first; none
/// if it has everything up to `last`. `state` gives those of any number; a
/// number that is not there is its error and ends the work.
pub fn needed<E: From<super::OscError>>(
    extract: &Header,
    last: State,
    mut state: impl FnMut(i64) -> Result<Option<State>, E>,
    missing: impl Fn(i64) -> E,
) -> Result<Vec<State>, E> {
    let had = extract
        .replication_timestamp
        .ok_or(Broken("the extract does not say from when it is"))?;
    let mut get = |n: i64| -> Result<Option<State>, E> {
        let Some(s) = state(n)? else { return Ok(None) };
        if s.sequence != n {
            return Err(Broken("a state has the number of another").into());
        }
        // Days end at midnight. Hours and minutes would leave gaps unseen.
        if s.timestamp % DAY != 0 {
            return Err(Broken("these are not daily changes").into());
        }
        Ok(Some(s))
    };
    let own = (extract.replication_url.as_deref() == Some(STREAM))
        .then_some(extract.replication_sequence)
        .flatten();
    let mut first = match own {
        Some(n) => n + 1,
        None if last.timestamp <= had => return Ok(Vec::new()),
        None => (last.sequence - (last.timestamp - had) / DAY).max(0),
    };
    if own.is_none() {
        // The numbers follow the days nearly always: look around the guess.
        for step in 0.. {
            if step > MOST_STEPS {
                return Err(Broken("no change of the day of the extract").into());
            }
            let s = get(first)?.ok_or_else(|| missing(first))?;
            if s.timestamp <= had {
                first += 1;
                continue;
            }
            match get(first - 1)? {
                Some(before) if before.timestamp > had => first -= 1,
                Some(_) => break,
                None if s.timestamp - had <= DAY => break,
                None => return Err(missing(first - 1)),
            }
        }
    }
    if last.sequence - first >= MOST_DAYS as i64 {
        return Err(Broken("the extract is too old: bring a new one").into());
    }
    let (mut out, mut before) = (Vec::new(), had);
    for n in first..=last.sequence {
        let s = get(n)?.ok_or_else(|| missing(n))?;
        if s.timestamp <= before {
            return Err(Broken("the time of the changes goes back").into());
        }
        before = s.timestamp;
        out.push(s);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::osc::OscError;

    const T: i64 = 1_798_156_800;

    fn at(n: i64) -> State {
        State {
            sequence: n,
            timestamp: T + (n - 5217) * DAY,
        }
    }

    fn find(timestamp: i64, own: Option<i64>, here: &[i64]) -> Result<Vec<i64>, i64> {
        let h = Header {
            replication_timestamp: Some(timestamp),
            replication_sequence: own.or(Some(77)),
            replication_url: own.map(|_| STREAM.into()),
            ..Header::default()
        };
        /// The number that is missing; 0: anything else.
        struct Gap(i64);
        impl From<OscError> for Gap {
            fn from(_: OscError) -> Self {
                Self(0)
            }
        }
        let state = |n| Ok(here.contains(&n).then(|| at(n)));
        let last = at(*here.iter().max().unwrap());
        match needed(&h, last, state, Gap) {
            Ok(l) => Ok(l.iter().map(|s| s.sequence).collect()),
            Err(Gap(n)) => Err(n),
        }
    }

    #[test]
    fn exactly_the_changes_since_the_extract() {
        let all: Vec<i64> = (5200..=5217).collect();
        // One hour into the day whose changes are number 5215.
        let had = at(5214).timestamp + 3600;
        assert_eq!(find(had, None, &all), Ok(vec![5215, 5216, 5217]));
        assert_eq!(
            find(at(5214).timestamp, None, &all),
            Ok(vec![5215, 5216, 5217])
        );
        assert_eq!(
            find(had, None, &[5215, 5216, 5217]),
            Ok(vec![5215, 5216, 5217])
        );
        assert_eq!(
            find(at(5215).timestamp, Some(5215), &all),
            Ok(vec![5216, 5217])
        );
        assert_eq!(find(at(5217).timestamp, Some(5217), &all), Ok(vec![]));
        assert_eq!(find(T + 5, None, &all), Ok(vec![]));
        assert_eq!(find(at(5190).timestamp, Some(5217), &all), Ok(vec![]));
    }

    #[test]
    fn a_gap_is_named_and_ends_the_work() {
        let had = at(5214).timestamp + 3600;
        assert_eq!(find(had, None, &[5215, 5217]), Err(5216));
        assert_eq!(find(had, None, &[5216, 5217]), Err(5215));
        assert_eq!(
            find(at(5214).timestamp, Some(5214), &[5216, 5217]),
            Err(5215)
        );
        // A year of days that nobody wants to download.
        assert_eq!(find(at(4000).timestamp, Some(4000), &[5217]), Err(0));
    }

    #[test]
    fn states_that_lie_are_refused() {
        let h = |url: Option<&str>| Header {
            replication_timestamp: Some(at(5215).timestamp),
            replication_sequence: Some(5215),
            replication_url: url.map(Into::into),
            ..Header::default()
        };
        let run = |h: &Header, f: &dyn Fn(i64) -> State| {
            needed(h, at(5217), |n| Ok(Some(f(n))), |_| Broken("gap")).is_err()
        };
        assert!(!run(&h(Some(STREAM)), &at));
        assert!(run(&h(Some(STREAM)), &|_| at(5216)));
        let same = |n| State {
            timestamp: T,
            ..at(n)
        };
        assert!(run(&h(Some(STREAM)), &same));
        let hour = |n| State {
            timestamp: at(n).timestamp + 3600,
            ..at(n)
        };
        assert!(run(&h(Some(STREAM)), &hour));
        assert!(run(&h(None), &|n| State {
            sequence: n,
            timestamp: 0
        }));
        assert!(run(&Header::default(), &at));
    }
}
