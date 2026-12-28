//! `docs/openapi.yaml` as a contract. [`check`] stands behind the client of
//! the tests, so every answer of every test is held against the description:
//! its status, its error code, its fields and the fields of the request.

use saphyr::{LoadableYamlNode, Scalar, Yaml};
use serde_json::{Map, Value, json};
use std::sync::LazyLock;

pub static SPEC: LazyLock<Value> = LazyLock::new(|| {
    let text = include_str!("../../../../docs/openapi.yaml");
    value(&Yaml::load_from_str(text).unwrap()[0])
});

fn value(y: &Yaml) -> Value {
    match y {
        Yaml::Value(Scalar::Null) => Value::Null,
        Yaml::Value(Scalar::Boolean(v)) => json!(v),
        Yaml::Value(Scalar::Integer(v)) => json!(v),
        Yaml::Value(Scalar::FloatingPoint(v)) => json!(v.into_inner()),
        Yaml::Value(Scalar::String(v)) => json!(v),
        Yaml::Sequence(v) => v.iter().map(value).collect(),
        Yaml::Mapping(m) => {
            let mut out = Map::new();
            for (k, v) in m {
                let Value::String(k) = value(k) else {
                    panic!("a key that is not text: {k:?}");
                };
                assert!(out.insert(k.clone(), value(v)).is_none(), "{k} twice");
            }
            Value::Object(out)
        }
        other => panic!("not plain YAML: {other:?}"),
    }
}

/// The target of a reference, or the value itself.
pub fn resolve(v: &Value) -> &Value {
    match v["$ref"].as_str() {
        Some(r) => {
            let path = r.strip_prefix('#').unwrap();
            let v = SPEC.pointer(path);
            resolve(v.unwrap_or_else(|| panic!("no {r}")))
        }
        None => v,
    }
}

/// References and `allOf` put into one object.
fn flat(schema: &Value) -> Value {
    let schema = resolve(schema);
    let Some(parts) = schema["allOf"].as_array() else {
        return schema.clone();
    };
    let (mut properties, mut required) = (Map::new(), Vec::new());
    for p in parts {
        let p = flat(p);
        properties.extend(p["properties"].as_object().cloned().unwrap_or_default());
        required.extend(p["required"].as_array().cloned().unwrap_or_default());
    }
    json!({"type": "object", "properties": properties, "required": required})
}

fn is(v: &Value, kind: &str) -> bool {
    match kind {
        "null" => v.is_null(),
        "boolean" => v.is_boolean(),
        "integer" => v.is_i64() || v.is_u64(),
        "number" => v.is_number(),
        "string" => v.is_string(),
        "array" => v.is_array(),
        "object" => v.is_object(),
        other => panic!("unknown type {other}"),
    }
}

/// What is wrong with `v`. A property that the schema does not name is wrong
/// too: whoever reads the description must learn about it.
pub fn mismatch(schema: &Value, v: &Value, at: &str) -> Result<(), String> {
    let s = flat(schema);
    let fail = |what: String| Err(format!("{at}: {what}"));
    if let Some(any) = s["oneOf"].as_array() {
        let errors: Vec<_> = any
            .iter()
            .filter_map(|s| mismatch(s, v, at).err())
            .collect();
        return match any.len() - errors.len() {
            1 => Ok(()),
            n => fail(format!("{n} variants fit: {errors:?}")),
        };
    }
    let fits = match &s["type"] {
        Value::String(t) => is(v, t),
        Value::Array(t) => t.iter().any(|t| is(v, t.as_str().unwrap())),
        _ => true,
    };
    if !fits {
        return fail(format!("{v} is not {}", s["type"]));
    }
    if s.get("const").is_some_and(|c| c != v)
        || s["enum"].as_array().is_some_and(|e| !e.contains(v))
    {
        return fail(format!("{v} is not a listed value"));
    }
    if let Some(n) = v.as_f64() {
        let bound = |k: &str| s[k].as_f64();
        if bound("minimum").is_some_and(|m| n < m)
            || bound("maximum").is_some_and(|m| n > m)
            || bound("exclusiveMinimum").is_some_and(|m| n <= m)
        {
            return fail(format!("{n} is out of range"));
        }
    }
    if let Some(text) = v.as_str() {
        let n = text.chars().count() as u64;
        if s["minLength"].as_u64().is_some_and(|m| n < m)
            || s["maxLength"].as_u64().is_some_and(|m| n > m)
        {
            return fail(format!("{n} characters"));
        }
        if s["format"] == "date-time" && text.parse::<jiff::Timestamp>().is_err() {
            return fail(format!("{text} is not RFC 3339"));
        }
    }
    if let Some(items) = v.as_array() {
        let n = items.len() as u64;
        if s["minItems"].as_u64().is_some_and(|m| n < m)
            || s["maxItems"].as_u64().is_some_and(|m| n > m)
        {
            return fail(format!("{n} items"));
        }
        if let Some(schema) = s.get("items") {
            for (i, v) in items.iter().enumerate() {
                mismatch(schema, v, &format!("{at}[{i}]"))?;
            }
        }
    }
    if let Some(fields) = v.as_object() {
        for r in s["required"].as_array().into_iter().flatten() {
            if !fields.contains_key(r.as_str().unwrap()) {
                return fail(format!("no {r}"));
            }
        }
        let known = s["properties"].as_object();
        for (k, v) in fields {
            let at = format!("{at}.{k}");
            match known.and_then(|p| p.get(k)) {
                Some(schema) => mismatch(schema, v, &at)?,
                None => match &s["additionalProperties"] {
                    Value::Bool(true) => {}
                    Value::Null if known.is_none() => {}
                    schema @ Value::Object(_) => mismatch(schema, v, &at)?,
                    _ => return Err(format!("{at}: not described")),
                },
            }
        }
    }
    Ok(())
}

/// The described operation that a request is for.
fn operation(method: &str, uri: &str) -> Option<(String, &'static Value)> {
    let path = uri.split('?').next().unwrap();
    let parts: Vec<_> = path.split('/').collect();
    let fits = |t: &str| {
        let t: Vec<_> = t.split('/').collect();
        // Whatever is left of the path is one parameter there.
        let rest = t.contains(&"models") && t.last() == Some(&"{file}") && t.len() < parts.len();
        (rest || t.len() == parts.len())
            && t.iter().zip(&parts).all(|(t, p)| t == p || t.contains('{'))
    };
    let all = SPEC["paths"].as_object().unwrap();
    // As in the router, an exact word is better than a parameter.
    let (template, item) = all
        .iter()
        .filter(|(t, _)| fits(t))
        .min_by_key(|(t, _)| t.matches('{').count())?;
    let op = item.get(method.to_ascii_lowercase())?;
    Some((format!("{method} {template}"), op))
}

pub fn check(method: &str, uri: &str, request: &[u8], status: u16, kind: &str, body: &[u8]) {
    // The web application, and what a browser asks before a foreign request.
    let found = operation(method, uri);
    if method == "OPTIONS" || found.is_none() && !uri.starts_with("/api/") {
        return;
    }
    // What was not made for a known operation has only the common form.
    let Some((name, op)) = found else {
        assert!((400..500).contains(&status), "{method} {uri}: {status}");
        return;
    };
    let answer = &op["responses"][status.to_string()];
    assert!(!answer.is_null(), "{name}: {status} is not described");
    let answer = resolve(answer);
    let kind = kind.split(';').next().unwrap();
    match answer["content"].as_object() {
        None => assert!(body.is_empty(), "{name}: {status} has an undescribed body"),
        Some(content) => {
            let any = format!("{}/*", kind.split('/').next().unwrap());
            let c = content
                .get(kind)
                .or_else(|| content.get(&any))
                .unwrap_or_else(|| panic!("{name}: {status} is {kind}, not described"));
            if kind.ends_with("json") {
                let mut plain = Vec::new();
                // Packed for a client that asked for it.
                let body = if body.starts_with(&[0x1f, 0x8b]) {
                    let mut z = flate2::read::GzDecoder::new(body);
                    std::io::Read::read_to_end(&mut z, &mut plain).unwrap();
                    &plain
                } else {
                    body
                };
                let v: Value = serde_json::from_slice(body).unwrap();
                if let Err(e) = mismatch(&c["schema"], &v, "answer") {
                    panic!("{name}: {status}: {e}");
                }
                if status >= 400 && answer.get("x-codes").is_some() {
                    let codes = answer["x-codes"].as_array().unwrap();
                    let code = &v["error"]["code"];
                    assert!(codes.contains(code), "{name}: {status} {code}");
                }
            }
        }
    }
    let schema = &resolve(&op["requestBody"])["content"]["application/json"]["schema"];
    if status < 300 && !request.is_empty() && !schema.is_null() {
        let v: Value = serde_json::from_slice(request).unwrap();
        if let Err(e) = mismatch(schema, &v, "request") {
            panic!("{name} was accepted, but {e}");
        }
    }
}

/// Every example in the file fits the schema next to it.
#[test]
fn examples_fit_their_schemas() {
    fn walk(v: &Value, at: &str, seen: &mut usize) {
        if let Some(e) = v.get("example") {
            let schema = v.get("schema").unwrap_or(v);
            if let Err(e) = mismatch(schema, e, at) {
                panic!("{e}");
            }
            *seen += 1;
        }
        match v {
            Value::Object(m) => m.iter().for_each(|(k, v)| {
                if k != "example" {
                    walk(v, &format!("{at}/{k}"), seen);
                }
            }),
            Value::Array(a) => a.iter().for_each(|v| walk(v, at, seen)),
            _ => {}
        }
    }
    let mut seen = 0;
    walk(&SPEC, "", &mut seen);
    assert!(seen > 20, "{seen}");
}

/// The codes of [`crate::error::CODES`], of the description and of the table
/// in `docs/API.md` are the same, and each is used.
#[test]
fn error_codes_are_the_same_everywhere() {
    let table = include_str!("../../../../docs/API.md");
    let sources = sources();
    for (status, codes) in crate::error::CODES {
        let want: Vec<&str> = codes.to_vec();
        let described: Vec<&str> = SPEC["components"]["responses"][format!("E{status}")]["x-codes"]
            .as_array()
            .unwrap_or_else(|| panic!("no x-codes of {status}"))
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert_eq!(described, want, "openapi.yaml, {status}");
        let row = table
            .lines()
            .find(|l| l.starts_with(&format!("| {status} |")))
            .unwrap_or_else(|| panic!("no {status} in API.md"));
        let written: Vec<&str> = row.split('`').skip(1).step_by(2).collect();
        let written: Vec<&str> = written
            .into_iter()
            .filter(|w| *w != "Retry-After")
            .collect();
        assert_eq!(written, want, "API.md, {status}");
        for c in codes.iter() {
            assert!(sources.contains(&format!("\"{c}\"")), "{c} is never sent");
        }
    }
}

/// Every code that is written out next to its status is in the list: a code
/// that is not would be found only by the request that gets it.
#[test]
fn codes_in_the_program_are_listed() {
    let text = sources();
    let mut seen = 0;
    for part in text.split("StatusCode::").skip(1) {
        let Some((name, rest)) = part.split_once(',') else {
            continue;
        };
        let rest = rest.trim_start();
        let Some((code, _)) = rest.strip_prefix('"').and_then(|r| r.split_once('"')) else {
            continue;
        };
        let word = |s: &str, more: u8| s.bytes().all(|b| b.is_ascii_alphabetic() || b == more);
        if !word(name, b'_') || !word(code, b'_') {
            continue;
        }
        use axum::http::StatusCode as S;
        let status = (400..600)
            .filter_map(|n| S::from_u16(n).ok())
            .find(|s| {
                let known = s.canonical_reason().unwrap_or_default();
                known.to_uppercase().replace([' ', '-'], "_") == name
            })
            .unwrap_or_else(|| panic!("which status is {name}?"));
        let listed = crate::error::CODES
            .iter()
            .any(|(n, codes)| *n == status.as_u16() && codes.contains(&code));
        assert!(listed, "{name} {code} is not in CODES");
        seen += 1;
    }
    assert!(seen > 40, "{seen}");
}

/// The program without its tests, without the list of codes itself and with
/// the crates whose codes are passed on.
fn sources() -> String {
    fn read(dir: &std::path::Path, out: &mut String) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() && !p.ends_with("tests") {
                read(&p, out);
            } else if p.extension().is_some_and(|e| e == "rs") && !p.ends_with("error.rs") {
                out.push_str(&std::fs::read_to_string(&p).unwrap());
            }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut out = String::new();
    for c in ["maps-server", "dataengine", "mappackage", "routing"] {
        read(&root.join("..").join(c).join("src"), &mut out);
    }
    let codes = std::fs::read_to_string(root.join("src/error.rs")).unwrap();
    out.push_str(codes.split_once("\n];").unwrap().1);
    out
}
