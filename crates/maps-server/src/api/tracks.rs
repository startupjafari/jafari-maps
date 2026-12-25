//! Positions of devices. What is asked for and what comes back is personal
//! data: an error never repeats it, and looking at it is recorded.

use super::personal::{access_details, check_access};
use super::{nullable, sources, text, time};
use crate::App;
use crate::auth::{Ip, Principal};
use crate::error::{ApiError, ApiResult, Body, Path, Query};
use crate::events::store::TrackSettings;
use crate::net::Client;
use crate::store::{LayerAccess, StoreError};
use crate::tracks::filter::{Fix, Rejected, segments};
use crate::tracks::store::{Device, Put};
use crate::tracks::{cutoff, device_id};
use axum::body::Bytes;
use axum::extract::State;
use axum::extract::rejection::BytesRejection;
use axum::http::StatusCode;
use axum::{Extension, Json};
use dataengine::definition::Format;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::sync::Arc;

/// Points of one request.
const POINTS: usize = 1000;
/// A position is shown as an old one after this, milliseconds.
const STALE: i64 = 600_000;
/// Points in one answer.
const PAGE: usize = 10_000;

fn bad(message: &str) -> ApiError {
    ApiError::bad_request(message)
}

fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

fn parse_ms(s: &str) -> Option<i64> {
    Some(s.trim().parse::<jiff::Timestamp>().ok()?.as_millisecond())
}

fn time_ms(t: i64) -> String {
    jiff::Timestamp::from_millisecond(t)
        .unwrap_or_default()
        .to_string()
}

fn device_ok(id: &str) -> ApiResult<()> {
    if device_id(id) {
        Ok(())
    } else {
        Err(bad("a device is 1 to 64 characters: a-z A-Z 0-9 . _ : -"))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Points {
    device: String,
    points: Vec<Point>,
}

/// Trackers send more than we need: the rest is ignored.
#[derive(Deserialize)]
struct Point {
    at: String,
    position: [f64; 2],
    #[serde(default)]
    speed: Option<f64>,
    #[serde(default)]
    heading: Option<f64>,
}

impl App {
    /// Whether the organization may send `n` more points now.
    fn points_allowed(&self, org: &str, n: usize) -> ApiResult<()> {
        let (client, most) = (
            Client::Points(org.to_owned()),
            self.config.limits.track_points_per_min,
        );
        let r = self.limiter.owes_nothing(client.clone(), most);
        r.map_err(|s| {
            let n = &self.metrics.rate_limited;
            n.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            ApiError::rate_limited(s)
        })?;
        self.limiter.charge(client, most, n as f64);
        Ok(())
    }
}

/// A person writes only to devices this person sees. A new one is seen by
/// administrators, so only they and the keys of devices add it; to others a
/// hidden device and a missing one look the same.
fn not_hidden(app: &App, p: &Principal, device: &str) -> ApiResult<()> {
    use crate::tracks::store::{EVERYTHING, NEW_DEVICE};
    let who = p.reader();
    let known = match app.track_db(false).map_err(ApiError::internal)? {
        Some(db) => db.devices(p.org()?, &EVERYTHING)?,
        None => Vec::new(),
    };
    let known = known.iter().find(|d| d.id == device);
    if !known.map_or(&NEW_DEVICE, |d| &d.access).allows(&who) {
        return Err(ApiError::not_found());
    }
    Ok(())
}

/// Stores points of one device; blocking.
fn store(app: &App, p: &Principal, ip: Ip, device: &str, points: Vec<Fix>) -> ApiResult<Put> {
    let org = p.org()?;
    let days = app.tracks_on(org)?.days;
    app.track_space()?;
    let db = app.track_db(true).map_err(ApiError::internal)?;
    let db = db.ok_or_else(|| ApiError::internal("no file for tracks"))?;
    let quota = app.config.limits.devices_per_org;
    let put = db.put(org, device, points, now_ms(), cutoff(days), quota)?;
    if put.created {
        app.store
            .audit(p.event("device.create", ip).target(device))?;
    }
    Ok(put)
}

fn put_json(put: &Put) -> Json<Value> {
    Json(json!({ "accepted": put.accepted, "rejected": put.rejected }))
}

pub async fn points(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Body(b): Body<Points>,
) -> ApiResult<Json<Value>> {
    device_ok(&b.device)?;
    if !(1..=POINTS).contains(&b.points.len()) {
        return Err(bad("points is a list of 1 to 1000"));
    }
    app.points_allowed(p.org()?, b.points.len())?;
    let mut rejected = Rejected::default();
    let fixes = b.points.into_iter().filter_map(|p| {
        let at = parse_ms(&p.at);
        rejected.invalid += u64::from(at.is_none());
        Some(Fix {
            at: at?,
            position: p.position,
            speed: p.speed,
            heading: p.heading,
        })
    });
    let fixes: Vec<Fix> = fixes.collect();
    let shared = app.clone();
    let put = move || {
        // Keys are for the devices themselves: they write and do not see.
        if !matches!(p, Principal::Key(_)) {
            not_hidden(&shared, &p, &b.device)?;
        }
        store(&shared, &p, ip, &b.device, fixes)
    };
    let mut put = app.tracks.writer.run(put).await??;
    put.rejected.invalid += rejected.invalid;
    Ok(put_json(&put))
}

#[derive(Deserialize)]
pub struct ImportParams {
    device: String,
    format: FileFormat,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum FileFormat {
    Gpx,
    Csv,
}

/// The text of a cell or of an element, which may have attributes too.
fn cell(v: &Value) -> Option<&str> {
    let s = v.as_str().or_else(|| v.get("#text")?.as_str())?.trim();
    (!s.is_empty()).then_some(s)
}

/// By the end of the name: elements may have a prefix.
fn field<'a>(row: &'a Map<String, Value>, names: &[&str]) -> Option<&'a str> {
    let own = |k: &str| {
        let k = k.rsplit(':').next().unwrap_or(k);
        names.iter().any(|n| n.eq_ignore_ascii_case(k))
    };
    row.iter().find(|(k, _)| own(k)).and_then(|(_, v)| cell(v))
}

/// Speed and course of GPX 1.1 are in an extension, at any depth.
fn extension<'a>(row: &'a Map<String, Value>, names: &[&str], depth: u8) -> Option<&'a str> {
    field(row, names).or_else(|| {
        let mut inner = row.values().filter_map(Value::as_object);
        (depth > 0)
            .then(|| inner.find_map(|o| extension(o, names, depth - 1)))
            .flatten()
    })
}

fn row(v: &Value) -> Option<Fix> {
    let row = v.as_object()?;
    let number = |s: &str| s.parse::<f64>().ok();
    let at = field(row, &["time", "at", "timestamp", "datetime"])?;
    let at = match at.parse::<i64>() {
        // Seconds up to the year 5138, milliseconds from 1973 on.
        Ok(n) if n.abs() < 100_000_000_000 => n * 1000,
        Ok(n) => n,
        Err(_) => parse_ms(at)?,
    };
    // An optional number that is not one makes the row doubtful.
    let optional = |names: &[&str]| match extension(row, names, 3) {
        Some(s) => number(s).map(Some),
        None => Some(None),
    };
    Some(Fix {
        at,
        position: [
            number(field(row, &["@lon", "lon", "lng", "longitude"])?)?,
            number(field(row, &["@lat", "lat", "latitude"])?)?,
        ],
        speed: optional(&["speed"])?,
        heading: optional(&["heading", "course", "bearing"])?,
    })
}

fn read_file(format: FileFormat, data: &[u8], most: usize) -> ApiResult<(Vec<Fix>, u64)> {
    let (mut out, mut wrong, mut full) = (Vec::new(), 0, false);
    let (format, list) = match format {
        FileFormat::Gpx => (Format::Gpx, Some("trkpt")),
        FileFormat::Csv => (Format::Csv, None),
    };
    let limits = dataengine::formats::Limits::default();
    let read = dataengine::formats::rows(format, data, list, &limits, &mut |v| {
        match row(&v) {
            Some(f) => out.push(f),
            None => wrong += 1,
        }
        full = out.len() + wrong as usize > most;
        !full
    });
    if full {
        return Err(ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "too_large",
            "the file has too many points",
        ));
    }
    let invalid = || {
        ApiError::new(
            StatusCode::BAD_REQUEST,
            "invalid_file",
            "the file has no points with a time, a longitude and a latitude",
        )
    };
    read.map_err(|_| invalid())?;
    if out.is_empty() {
        return Err(invalid());
    }
    Ok((out, wrong))
}

pub async fn import(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Query(q): Query<ImportParams>,
    body: Result<Bytes, BytesRejection>,
) -> ApiResult<Json<Value>> {
    device_ok(&q.device)?;
    let body = body.map_err(|e| match e.status() {
        StatusCode::PAYLOAD_TOO_LARGE => ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "too_large",
            "the file is too large",
        ),
        _ => bad("the body could not be read"),
    })?;
    let permit = app.layer_permits.clone().acquire_owned().await;
    let permit = permit.map_err(ApiError::internal)?;
    let put = sources::blocking(&app, move |app| {
        let _permit = permit;
        let org = p.org()?;
        app.tracks_on(org)?;
        not_hidden(app, &p, &q.device)?;
        let (points, wrong) = read_file(q.format, &body, app.config.limits.track_import_points)?;
        app.points_allowed(org, points.len())?;
        let mut sum = Put::default();
        // In parts, so that the devices themselves do not wait for a file.
        for part in points.chunks(POINTS * 5) {
            let put = store(app, &p, ip, &q.device, part.to_vec())?;
            sum.accepted += put.accepted;
            let (all, new) = (&mut sum.rejected, put.rejected);
            all.invalid += new.invalid;
            all.future += new.future;
            all.too_old += new.too_old;
            all.repeated += new.repeated;
            all.too_fast += new.too_fast;
        }
        sum.rejected.invalid += wrong;
        let e = p.event("track.import", ip).target(&q.device);
        app.store
            .audit(e.details(json!({ "points": sum.accepted, "rejected": sum.rejected })))?;
        Ok(sum)
    })
    .await?;
    Ok(put_json(&put))
}

fn device_json(d: &Device) -> Value {
    json!({
        "id": d.id, "name": d.name, "access": d.access, "created": time(d.created),
        "last": d.last.map(time_ms),
    })
}

fn fix_json(f: &Fix) -> Value {
    json!({
        "at": time_ms(f.at), "position": f.position, "speed": f.speed, "heading": f.heading,
    })
}

#[derive(Deserialize)]
pub struct LatestParams {
    bbox: Option<String>,
}

pub async fn latest(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Query(q): Query<LatestParams>,
) -> ApiResult<Json<Value>> {
    let bbox = match q.bbox.as_deref().map(super::geo::parse_bbox) {
        Some(None) => return Err(bad("bbox is west,south,east,north")),
        b => b.flatten(),
    };
    let shared = app.clone();
    let work = move || {
        let app = &*shared;
        let org = p.org()?;
        let days = app.tracks_on(org)?.days;
        app.track_look(p.event("track.latest", ip), (0, 0))?;
        let list = match app.track_db(false).map_err(ApiError::internal)? {
            Some(db) => db.latest(org, &p.reader(), cutoff(days))?,
            None => Vec::new(),
        };
        let now = now_ms();
        let inside = |f: &Fix| {
            bbox.is_none_or(|[w, s, e, n]| {
                let [x, y] = f.position;
                x >= w && x <= e && y >= s && y <= n
            })
        };
        let list = list.iter().filter(|(_, f)| inside(f)).map(|(d, f)| {
            let mut v = fix_json(f);
            v["id"] = json!(d.id);
            v["name"] = json!(d.name);
            v["stale"] = json!(now - f.at > STALE);
            v
        });
        Ok(Json(json!({
            "devices": list.collect::<Vec<_>>(), "now": time_ms(now), "days": days,
        })))
    };
    app.source_pool.run(work).await?
}

#[derive(Deserialize)]
pub struct TrackParams {
    from: String,
    to: Option<String>,
    /// Seconds.
    step: Option<u32>,
    gap: Option<u32>,
    limit: Option<usize>,
}

pub async fn track(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(device): Path<String>,
    Query(q): Query<TrackParams>,
) -> ApiResult<Json<Value>> {
    let bad_time = || bad("from and to are times by RFC 3339");
    let from = parse_ms(&q.from).ok_or_else(bad_time)?;
    let to = match &q.to {
        Some(t) => parse_ms(t).ok_or_else(bad_time)?,
        None => now_ms(),
    };
    if from > to {
        return Err(bad("from is later than to"));
    }
    let (step, gap) = (q.step.unwrap_or(0), q.gap.unwrap_or(300));
    if step > 86_400 || !(1..=86_400).contains(&gap) {
        return Err(bad("step and gap are up to 86400 seconds"));
    }
    // With fewer points than the step the pauses would look like gaps.
    let gap = gap.max(step.saturating_mul(2));
    let limit = q.limit.unwrap_or(PAGE);
    if !(1..=PAGE).contains(&limit) {
        return Err(bad("limit is 1 to 10000"));
    }
    let shared = app.clone();
    let work = move || {
        let app = &*shared;
        let org = p.org()?;
        let oldest = cutoff(app.tracks_on(org)?.days);
        let db = app.track_db(false).map_err(ApiError::internal)?;
        let db = db.ok_or(StoreError::NotFound)?;
        let who = p.reader();
        // Nobody has looked at what does not exist.
        let id = db.device(org, &who, &device)?.id;
        let e = p.event("track.read", ip).target(&id);
        let e = e.details(json!({ "from": time_ms(from), "to": time_ms(to) }));
        app.track_look(e, (from, to))?;
        let span = (from.max(oldest), to);
        let (d, points, next) =
            db.track(org, &who, &device, span, i64::from(step) * 1000, limit)?;
        let parts = segments(&points, i64::from(gap) * 1000);
        let parts = parts.iter().map(|s| s.iter().map(fix_json).collect());
        Ok(Json(json!({
            "id": d.id, "name": d.name, "from": time_ms(from), "to": time_ms(to),
            "step": step, "gap": gap, "points": points.len(),
            "segments": parts.collect::<Vec<Vec<Value>>>(), "next": next.map(time_ms),
        })))
    };
    app.source_pool.run(work).await?
}

// ---------------------------------------------------------------- devices --

/// Also when nothing is collected: what is there can be deleted.
pub async fn devices(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
) -> ApiResult<Json<Vec<Value>>> {
    sources::blocking(&app, move |app| {
        let list = match app.track_db(false).map_err(ApiError::internal)? {
            Some(db) => db.devices(p.org()?, &p.reader())?,
            None => Vec::new(),
        };
        Ok(Json(list.iter().map(device_json).collect()))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditDevice {
    #[serde(default, deserialize_with = "nullable")]
    name: Option<Option<String>>,
    access: Option<LayerAccess>,
}

pub async fn device_update(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
    Body(b): Body<EditDevice>,
) -> ApiResult<Json<Value>> {
    let name = match b.name {
        Some(Some(n)) => Some(Some(text(&n, "the name", 120)?)),
        n => n,
    };
    let who = p.reader();
    if let Some(a) = &b.access {
        check_access(&who, a)?;
    }
    sources::blocking(&app, move |app| {
        let org = p.org()?;
        let db = app.track_db(false).map_err(ApiError::internal)?;
        let db = db.ok_or(StoreError::NotFound)?;
        db.device(org, &who, &id)?;
        if let Some(users) = b.access.as_ref().and_then(|a| a.users.as_ref()) {
            let known = app.store.users(org)?;
            if users.iter().any(|u| known.iter().all(|k| k.id != *u)) {
                return Err(StoreError::UnknownUser.into());
            }
        }
        // First the record: the two files have no common transaction.
        let e = p.event("device.update", ip).target(&id).details(json!({
            "name": name.is_some(), "access": b.access.as_ref().map(access_details),
        }));
        app.store.audit(e)?;
        let name = name.as_ref().map(|n| n.as_deref());
        let d = db.edit(org, &who, &id, name, b.access.as_ref())?;
        Ok(Json(device_json(&d)))
    })
    .await
}

pub async fn device_delete(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    sources::blocking(&app, move |app| {
        let (org, who) = (p.org()?, p.reader());
        let db = app.track_db(false).map_err(ApiError::internal)?;
        let db = db.ok_or(StoreError::NotFound)?;
        db.device(org, &who, &id)?;
        app.store.audit(p.event("device.delete", ip).target(&id))?;
        db.erase(org, &who, &id)?;
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}

// --------------------------------------------------------------- settings --

fn settings_json(app: &App, s: TrackSettings) -> Json<Value> {
    Json(json!({
        "enabled": s.enabled, "days": s.days, "most_days": app.config.limits.track_days,
    }))
}

/// Everybody in the organization may know whether it is done.
pub async fn settings(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
) -> ApiResult<Json<Value>> {
    sources::blocking(&app, move |app| {
        Ok(settings_json(app, app.track_settings(p.org()?)?))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditSettings {
    enabled: Option<bool>,
    days: Option<u32>,
}

pub async fn settings_update(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Body(b): Body<EditSettings>,
) -> ApiResult<Json<Value>> {
    let most = app.config.limits.track_days;
    if b.days.is_some_and(|d| !(1..=most).contains(&d)) {
        return Err(ApiError::bad_request(format!("days is 1 to {most}")));
    }
    sources::blocking(&app, move |app| {
        let org = p.org()?;
        let old = app.track_settings(org)?;
        let new = TrackSettings {
            enabled: b.enabled.unwrap_or(old.enabled),
            days: b.days.unwrap_or(old.days),
        };
        let e = p.event("track.settings", ip).details(json!(new));
        app.store.track_settings_set(org, new, e)?;
        if new.days < old.days {
            // Not in an hour: somebody wants it gone.
            app.sweep_tracks().map_err(ApiError::internal)?;
        }
        Ok(settings_json(app, new))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    const GPX: &str = r#"<gpx version="1.1" xmlns:g="x"><trk><name>T</name>
        <trkseg><trkpt lat="43.2" lon="76.9"><ele>700</ele><time>2026-12-23T10:00:00.5Z</time>
        <extensions><g:TrackPointExtension><g:speed>12.5</g:speed><g:course>90</g:course>
        </g:TrackPointExtension></extensions></trkpt>
        <trkpt lat="43.2" lon="76.9"/></trkseg></trk></gpx>"#;

    #[test]
    fn files() {
        let (f, wrong) = read_file(FileFormat::Gpx, GPX.as_bytes(), 10).unwrap();
        assert_eq!((f.len(), wrong), (1, 1));
        let expected = Fix {
            at: parse_ms("2026-12-23T10:00:00.5Z").unwrap(),
            position: [76.9, 43.2],
            speed: Some(12.5),
            heading: Some(90.0),
        };
        assert_eq!(f[0], expected);
        let csv = "Time;Longitude;Latitude;Speed\n1798000000;76.9;43.2;\n\
                   1798000000500;76.9;43.2;3\nyesterday;76.9;43.2;1\n1798000001;x;43.2;1\n";
        let (f, wrong) = read_file(FileFormat::Csv, csv.as_bytes(), 10).unwrap();
        assert_eq!((f.len(), wrong), (2, 2));
        assert_eq!(f[1].at - f[0].at, 500);
        assert_eq!((f[0].speed, f[1].speed), (None, Some(3.0)));
        for (format, data) in [
            (FileFormat::Gpx, "<gpx/>"),
            (FileFormat::Gpx, "<gpx><trk>"),
            (FileFormat::Csv, "a,b\n1,2\n"),
            (FileFormat::Csv, ""),
        ] {
            let e = read_file(format, data.as_bytes(), 10).unwrap_err();
            assert_eq!(e.code, "invalid_file", "{data}");
        }
        let e = read_file(FileFormat::Csv, csv.as_bytes(), 2).unwrap_err();
        assert_eq!(e.code, "too_large");
    }
}
