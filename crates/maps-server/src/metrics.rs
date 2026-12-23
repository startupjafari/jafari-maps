//! Counters in the Prometheus text format. Labels are route templates, never
//! real paths: a tile address is a location.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

const BUCKETS: [f64; 9] = [0.001, 0.005, 0.02, 0.05, 0.1, 0.25, 1.0, 5.0, 15.0];

#[derive(Default)]
struct Timing {
    buckets: [u64; BUCKETS.len()],
    count: u64,
    sum: f64,
}

#[derive(Default)]
struct SourceRuns {
    /// The newest run that is counted.
    last: i64,
    ends: BTreeMap<&'static str, u64>,
}

#[derive(Default)]
pub struct Metrics {
    requests: Mutex<BTreeMap<(&'static str, String, u16), u64>>,
    timings: Mutex<BTreeMap<String, Timing>>,
    /// Finished runs of sources by how they ended.
    sources: Mutex<BTreeMap<String, SourceRuns>>,
    pub login_failures: AtomicU64,
    pub rate_limited: AtomicU64,
    pub directory_errors: AtomicU64,
    pub rejected_connections: AtomicU64,
}

fn method_label(m: &axum::http::Method) -> &'static str {
    // Extension methods are client-chosen text: an unbounded label.
    ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"]
        .into_iter()
        .find(|x| *x == m.as_str())
        .unwrap_or("other")
}

/// `None` while it is not over.
fn run_end(s: dataengine::RunState) -> Option<&'static str> {
    use dataengine::RunState as S;
    match s {
        S::Queued | S::Running => None,
        S::Done => Some("done"),
        S::Unchanged => Some("unchanged"),
        S::Failed => Some("failed"),
        S::Rejected => Some("rejected"),
        S::Cancelled => Some("cancelled"),
    }
}

impl Metrics {
    pub fn record(&self, method: &axum::http::Method, route: &str, status: u16, took: Duration) {
        let key = (method_label(method), route.to_owned(), status);
        *self
            .requests
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(key)
            .or_default() += 1;
        let secs = took.as_secs_f64();
        let mut t = self.timings.lock().unwrap_or_else(|e| e.into_inner());
        if !t.contains_key(route) {
            t.insert(route.to_owned(), Timing::default());
        }
        if let Some(t) = t.get_mut(route) {
            t.count += 1;
            t.sum += secs;
            if let Some(i) = BUCKETS.iter().position(|b| secs <= *b) {
                t.buckets[i] += 1;
            }
        }
    }

    /// Counts runs that ended since the last call. `runs` reads the newest
    /// ones and is called only when there is something new.
    pub fn count_runs(
        &self,
        source: &str,
        newest: &dataengine::Run,
        since: i64,
        runs: impl FnOnce() -> Vec<dataengine::Run>,
    ) {
        let mut all = self.sources.lock().unwrap_or_else(|e| e.into_inner());
        let known = all.entry(source.to_owned()).or_default();
        if newest.id <= known.last {
            return;
        }
        let mut list = runs();
        list.sort_by_key(|r| r.id);
        for r in list {
            if r.id <= known.last {
                continue;
            }
            let Some(end) = run_end(r.state) else { break };
            known.last = r.id;
            if r.started >= since {
                *known.ends.entry(end).or_default() += 1;
            }
        }
    }

    /// State of the sources; ids are `[a-z0-9-]`.
    pub fn render_sources(&self, list: &[std::sync::Arc<dataengine::SourceState>]) -> String {
        let mut o = String::new();
        let name = "jmaps_source_runs_total";
        let _ = writeln!(
            o,
            "# HELP {name} Finished runs of a source.\n# TYPE {name} counter"
        );
        for (id, r) in self
            .sources
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
        {
            for (end, n) in &r.ends {
                let _ = writeln!(o, "{name}{{source=\"{id}\",state=\"{end}\"}} {n}");
            }
        }
        let now = crate::store::now();
        type Value = fn(&dataengine::SourceState, i64) -> Option<i64>;
        let gauges: [(&str, &str, Value); 4] = [
            (
                "jmaps_source_age_seconds",
                "Time since the data was last compared with the source.",
                |s, now| Some((now - s.current.as_ref()?.fetched).max(0)),
            ),
            (
                "jmaps_source_stale",
                "1 when the data is older than it should be.",
                |s, _| {
                    s.current.as_ref()?;
                    Some(i64::from(s.status == dataengine::Status::Stale))
                },
            ),
            (
                "jmaps_source_last_run_failed",
                "1 when the last run brought no usable data.",
                |s, _| {
                    let end = run_end(s.last_run.as_ref()?.state)?;
                    Some(i64::from(["failed", "rejected"].contains(&end)))
                },
            ),
            (
                "jmaps_source_objects",
                "Objects of the current version.",
                |s, _| Some(s.current.as_ref()?.objects as i64),
            ),
        ];
        for (name, help, value) in gauges {
            let _ = writeln!(o, "# HELP {name} {help}\n# TYPE {name} gauge");
            for s in list {
                if let Some(v) = value(s, now) {
                    let _ = writeln!(o, "{name}{{source=\"{}\"}} {v}", s.definition.id);
                }
            }
        }
        o
    }

    pub fn render(&self, datasets: &[(String, String)], connections: usize) -> String {
        let mut o = String::new();
        let head = |o: &mut String, name: &str, kind: &str, help: &str| {
            let _ = writeln!(o, "# HELP {name} {help}\n# TYPE {name} {kind}");
        };
        head(
            &mut o,
            "jmaps_http_requests_total",
            "counter",
            "Finished requests.",
        );
        for ((m, r, s), n) in self
            .requests
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
        {
            let _ = writeln!(
                o,
                "jmaps_http_requests_total{{method=\"{m}\",route=\"{r}\",status=\"{s}\"}} {n}"
            );
        }
        let name = "jmaps_http_request_seconds";
        head(
            &mut o,
            name,
            "histogram",
            "Time to the start of the response.",
        );
        for (r, t) in self
            .timings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
        {
            let mut sum = 0;
            for (le, n) in BUCKETS.iter().zip(t.buckets) {
                sum += n;
                let _ = writeln!(o, "{name}_bucket{{route=\"{r}\",le=\"{le}\"}} {sum}");
            }
            let _ = writeln!(o, "{name}_bucket{{route=\"{r}\",le=\"+Inf\"}} {}", t.count);
            let _ = writeln!(o, "{name}_sum{{route=\"{r}\"}} {}", t.sum);
            let _ = writeln!(o, "{name}_count{{route=\"{r}\"}} {}", t.count);
        }
        for (name, help, v) in [
            (
                "jmaps_login_failures_total",
                "Failed sign-ins.",
                &self.login_failures,
            ),
            (
                "jmaps_rate_limited_total",
                "Requests refused by a rate limit.",
                &self.rate_limited,
            ),
            (
                "jmaps_directory_errors_total",
                "Failures of the LDAP directory.",
                &self.directory_errors,
            ),
            (
                "jmaps_rejected_connections_total",
                "Connections refused over the limit.",
                &self.rejected_connections,
            ),
        ] {
            head(&mut o, name, "counter", help);
            let _ = writeln!(o, "{name} {}", v.load(Relaxed));
        }
        head(&mut o, "jmaps_connections", "gauge", "Open connections.");
        let _ = writeln!(o, "jmaps_connections {connections}");
        head(
            &mut o,
            "jmaps_dataset_info",
            "gauge",
            "Served dataset versions.",
        );
        for (id, version) in datasets {
            let _ = writeln!(
                o,
                "jmaps_dataset_info{{dataset=\"{id}\",version=\"{version}\"}} 1"
            );
        }
        o
    }
}
