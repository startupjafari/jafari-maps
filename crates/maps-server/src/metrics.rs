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
pub struct Metrics {
    requests: Mutex<BTreeMap<(&'static str, String, u16), u64>>,
    timings: Mutex<BTreeMap<String, Timing>>,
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
