//! `docs/openapi.yaml` describes exactly the routes that exist.

use crate::auth::Access;
use crate::routes::routes;
use std::collections::BTreeMap;

/// `(method, path)` to the text of the operation. The file keeps a fixed
/// layout: paths indented by two spaces, methods by four.
fn operations(yaml: &str) -> BTreeMap<(String, String), String> {
    let mut out: BTreeMap<_, String> = BTreeMap::new();
    let (mut path, mut key) = (String::new(), None);
    let body = yaml
        .split_once("\npaths:\n")
        .and_then(|(_, b)| b.split_once("\ncomponents:"))
        .unwrap()
        .0;
    for line in body.lines() {
        let indent = line.len() - line.trim_start().len();
        let name = line.trim().trim_end_matches(':');
        match indent {
            2 if name.starts_with('/') => (path, key) = (name.to_owned(), None),
            4 => {
                let method = ["get", "post", "put", "patch", "delete"].contains(&name);
                key = method.then(|| (name.to_uppercase(), path.clone()));
                if let Some(k) = &key {
                    out.insert(k.clone(), String::new());
                }
            }
            _ => {
                if let Some(text) = key.as_ref().and_then(|k| out.get_mut(k)) {
                    text.push_str(line);
                    text.push('\n');
                }
            }
        }
    }
    out
}

#[test]
fn openapi_matches_router() {
    let yaml = include_str!("../../../../docs/openapi.yaml");
    let mut documented = operations(yaml);
    for r in routes() {
        let key = (r.method.to_string(), r.path.to_owned());
        let text = documented
            .remove(&key)
            .unwrap_or_else(|| panic!("{key:?} is not in docs/openapi.yaml"));
        let has = |s: &str| text.contains(s);
        // The described credentials are the ones the route accepts.
        let (session, api_key, anonymous) = match r.access {
            Access::Open => (false, false, true),
            Access::Map { .. } => (true, true, true),
            Access::User(_) | Access::Data { .. } => (true, false, false),
            Access::Org { .. } => (true, true, false),
        };
        if r.path != "/metrics" {
            assert_eq!(has("session: []"), session, "session of {key:?}");
            assert_eq!(has("apiKey: []"), api_key, "apiKey of {key:?}");
            assert_eq!(has("- {}") || has("security: []"), anonymous, "{key:?}");
        }
        if let Access::User(role) | Access::Org { role, .. } = r.access {
            let line = format!("x-role: {}", role.name());
            assert!(has(&line), "{key:?} must have `{line}`");
        }
        if matches!(r.access, Access::Data { .. }) {
            assert!(has("x-role: admin"), "{key:?} must have `x-role: admin`");
        }
        if let Access::Map { scope: Some(s), .. } | Access::Org { scope: s, .. } = r.access {
            let line = format!("x-scope: {}", serde_json::to_string(&s).unwrap());
            assert!(has(&line), "{key:?} must have `{line}`");
        }
    }
    assert!(documented.is_empty(), "no such routes: {documented:?}");
}
