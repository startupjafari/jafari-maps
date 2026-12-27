//! The Data Hub: one list of everything, and one order to install it.

use super::mapdata::{build, publish};
use super::sources::{Site, add, definition, records, server, state};
use super::updates::{DATA, Office, trust};
use super::*;
use datahub::repo::Entry;
use mappackage::{PackOptions, TrustStore};
use std::time::Instant;

const HUB: &str = "/api/v1/hub";
const INSTALL: &str = "/api/v1/hub/install";

/// Adds the package to those of the repository.
fn offer(office: &Office, site: &Site, file: &Path, list: &mut Vec<Entry>) {
    let name = file.file_name().unwrap().to_str().unwrap();
    let data = std::fs::read(file).unwrap();
    let none = TrustStore::open(&office.dir.path().join("none")).unwrap();
    let info = mappackage::inspect(file, &none).unwrap();
    let hash = blake3::hash(&data).to_hex().to_string();
    list.push(Entry::new(name, hash, info));
    site.put(&format!("/hub/packages/{name}"), data);
}

fn issue(office: &Office, site: &Site, list: &[Entry]) {
    let text = json!({"schema": 1, "issued": "2026-12-25T00:00:00Z", "packages": list}).to_string();
    let sig = office.key.sign_text(text.as_bytes()).unwrap().to_vec();
    site.put("/hub/catalog.json", text);
    site.put("/hub/catalog.json.sig", sig);
}

/// A package of a version of the map, on top of another one.
fn pack(office: &Office, id: &str, version: &str, base: Option<&str>) -> std::path::PathBuf {
    let made = office.dir.path().join("made");
    let dir = build(&made, id, version);
    let out = office.dir.path().join(format!("{id}-{version}.jmp"));
    let o = PackOptions {
        base: base.map(|b| made.join("datasets").join(id).join(b)),
        ..PackOptions::default()
    };
    mappackage::create(&dir, &out, &office.key, &o, &()).unwrap();
    out
}

async fn items(c: &mut Client, query: &str) -> Vec<Value> {
    let r = c.get(&format!("{HUB}?{query}")).await;
    assert_eq!(r.status, 200, "{query}: {r:?}");
    r.json()["items"].as_array().unwrap().clone()
}

async fn ids(c: &mut Client, query: &str) -> Vec<String> {
    let all = items(c, query).await;
    all.iter()
        .map(|i| i["id"].as_str().unwrap().to_owned())
        .collect()
}

async fn item(c: &mut Client, id: &str) -> Value {
    let all = items(c, "").await;
    let i = all.iter().find(|i| i["id"] == id);
    i.unwrap_or_else(|| panic!("no {id}")).clone()
}

/// Waits for all jobs; what each one ended with.
async fn jobs(c: &mut Client) -> Vec<(String, String, Value)> {
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        let all = c.get(&format!("{DATA}/jobs")).await.json();
        let all = all.as_array().unwrap().clone();
        let state = |j: &Value| j["state"].as_str().unwrap().to_owned();
        if !(all.iter()).any(|j| ["queued", "running"].contains(&&*state(j))) {
            let name = |j: &Value| {
                let word = |f: &str| j[f].as_str().unwrap().to_owned();
                format!("{} {}", word("kind"), word("target"))
            };
            let mut done: Vec<_> = (all.iter())
                .map(|j| (name(j), state(j), j["error"].clone()))
                .collect();
            done.sort_by(|a, b| a.0.cmp(&b.0));
            return done;
        }
        assert!(Instant::now() < end, "{all:?}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_map_and_layers_are_found_and_installed_in_one_order() {
    let (office, site) = (Office::new(), Site::new().await);
    let mut list = Vec::new();
    let whole = pack(&office, "kazakhstan", "2", None);
    offer(&office, &site, &whole, &mut list);
    let next = pack(&office, "kazakhstan", "3", Some("2"));
    offer(&office, &site, &next, &mut list);
    // This version has heights, says the repository.
    let mut dem = list[1].sources[0].clone();
    (dem.id, dem.license) = ("copernicus-dem".into(), "LicenseRef-DEM".into());
    list[1].sources.push(dem);
    let monaco = pack(&office, "monaco", "1", None);
    offer(&office, &site, &monaco, &mut list);
    let layers = office.layers(office.dir.path(), "l2.jmp", 2, crate::store::now(), 20);
    offer(&office, &site, &layers, &mut list);
    issue(&office, &site, &list);
    let s = server(|d, c| {
        publish(&d.join("data"), "kazakhstan", "1");
        trust(c, &office);
        c.updates_url = Some(site.url("/hub"));
    })
    .await;
    let mut c = s.org("owner").await;

    let r = c.get(HUB).await.json();
    assert_eq!(r["repository"]["error"], Value::Null, "{r}");
    assert!(r["disk"]["free"].as_u64() > r["disk"]["reserve"].as_u64());
    let kz = item(&mut c, "map:kazakhstan").await;
    let bytes = list[0].bytes + list[1].bytes;
    for (field, want) in [
        ("kind", json!("map")),
        ("installed", json!("1")),
        ("version", json!("3")),
        ("update", json!("3")),
        ("state", json!("update")),
        ("bytes", json!(bytes)),
        ("license", json!("LicenseRef-DEM AND ODbL-1.0")),
        ("origin", json!("repository")),
        ("busy", json!(false)),
    ] {
        assert_eq!(kz[field], want, "{field} of {kz}");
    }
    let heights = item(&mut c, "terrain:kazakhstan").await;
    assert_eq!(
        (&heights["state"], &heights["license"], &heights["bytes"]),
        (&json!("available"), &json!("LicenseRef-DEM"), &json!(bytes)),
        "{heights}"
    );
    let offered = item(&mut c, "package:layers").await;
    assert_eq!(
        (&offered["state"], &offered["license"]),
        (&json!("available"), &json!("CC-BY-4.0")),
        "{offered}"
    );
    // A country the repository does not have is still to be found.
    let fr = item(&mut c, "map:france-north").await;
    assert_eq!(
        (&fr["state"], &fr["reason"]),
        (&json!("unavailable"), &json!("not_offered"))
    );

    // Words of any language, the territory, the state, the size, the license.
    let (kz, only) = (
        "map:kazakhstan".to_owned(),
        "group=map&state=update,available",
    );
    for (query, want) in [
        (
            "group=map&q=%D0%90%D0%9D%D0%94%D0%9E%D0%A0%D0%A0",
            vec!["map:andorra".into()],
        ),
        ("group=map&q=andorra%20map", vec!["map:andorra".into()]),
        ("group=map&bbox=76.8,43.2,77,43.3", vec![kz.clone()]),
        ("group=map&country=KZ", vec![kz.clone()]),
        ("group=map&state=update", vec![kz.clone()]),
        (only, vec![kz.clone(), "map:monaco".into()]),
        ("group=map&max_bytes=1", vec![]),
        ("license=odbl-1.0&state=update", vec![kz.clone()]),
        ("group=map&license=CC0-1.0", vec![]),
    ] {
        assert_eq!(ids(&mut c, query).await, want, "{query}");
    }
    for bad in [
        "bbox=1,2,3",
        "group=roads",
        "state=",
        "country=kz",
        "country=ZZ",
        "size=1",
    ] {
        let r = c.get(&format!("{HUB}?{bad}")).await;
        let want = if bad == "state=" { 200 } else { 400 };
        assert_eq!(r.status, want, "{bad}: {r:?}");
    }

    // Everything needed, in its order; the map in use is switched at the end.
    let order = json!({"ids": ["map:kazakhstan", "package:layers", "terrain:kazakhstan"]});
    let r = c.post(INSTALL, order).await;
    assert_eq!(r.status, 202, "{r:?}");
    assert_eq!(r.json()["jobs"].as_array().unwrap().len(), 6, "{r:?}");
    let done = jobs(&mut c).await;
    let want = ["kazakhstan-2.jmp", "kazakhstan-3.jmp", "l2.jmp"];
    let names: Vec<_> = (["download", "install"].iter())
        .flat_map(|k| want.iter().map(move |f| format!("{k} {f}")))
        .collect();
    assert_eq!(
        done.iter().map(|j| &j.0).collect::<Vec<_>>(),
        names.iter().collect::<Vec<_>>()
    );
    assert!(done.iter().all(|j| j.1 == "done"), "{done:?}");
    let now = item(&mut c, "map:kazakhstan").await;
    assert_eq!(
        (&now["installed"], &now["state"], &now["update"]),
        (&json!("3"), &json!("installed"), &Value::Null),
        "{now}"
    );
    assert_eq!(item(&mut c, "package:layers").await["state"], "installed");
    assert_eq!(state(&mut c, "office").await["current"]["objects"], 20);

    // Once more: nothing to do.
    let order = json!({"ids": ["map:kazakhstan", "package:layers"]});
    let r = c.post(INSTALL, order).await;
    assert_eq!((r.status, &r.json()["jobs"]), (202, &json!([])), "{r:?}");
    let log = c.get("/api/v1/audit?limit=500").await;
    let log = String::from_utf8_lossy(&log.body).into_owned();
    assert_eq!(log.matches("data.job.create").count(), 6, "{log}");
}

/// `jmaps light` leaves the day of the map as it was, so the detailed one of
/// the same day is the newer of the two.
#[tokio::test(flavor = "multi_thread")]
async fn a_light_country_becomes_detailed_with_one_order() {
    let (office, site) = (Office::new(), Site::new().await);
    let mut list = Vec::new();
    offer(
        &office,
        &site,
        &pack(&office, "kazakhstan", "1", None),
        &mut list,
    );
    issue(&office, &site, &list);
    let s = server(|d, c| {
        publish(&d.join("data"), "kazakhstan", "1-light");
        trust(c, &office);
        c.updates_url = Some(site.url("/hub"));
    })
    .await;
    let mut c = s.org("owner").await;
    let kz = item(&mut c, "map:kazakhstan").await;
    assert_eq!(
        (&kz["installed"], &kz["update"], &kz["state"]),
        (&json!("1-light"), &json!("1"), &json!("update")),
        "{kz}"
    );
    let r = c.post(INSTALL, json!({"ids": ["map:kazakhstan"]})).await;
    assert_eq!(r.status, 202, "{r:?}");
    let done = jobs(&mut c).await;
    assert!(done.iter().all(|j| j.1 == "done"), "{done:?}");
    let kz = item(&mut c, "map:kazakhstan").await;
    assert_eq!(
        (&kz["installed"], &kz["state"]),
        (&json!("1"), &json!("installed")),
        "{kz}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_order_that_cannot_be_done_starts_nothing() {
    let (office, site) = (Office::new(), Site::new().await);
    let mut list = Vec::new();
    offer(
        &office,
        &site,
        &pack(&office, "monaco", "1", None),
        &mut list,
    );
    // On top of a version that nobody has.
    pack(&office, "kazakhstan", "2", None);
    let lone = pack(&office, "kazakhstan", "3", Some("2"));
    offer(&office, &site, &lone, &mut list);
    // Larger than any disk, and one whose file is gone.
    offer(
        &office,
        &site,
        &pack(&office, "andorra", "1", None),
        &mut list,
    );
    list[2].bytes = 1 << 60;
    offer(
        &office,
        &site,
        &pack(&office, "malta", "1", None),
        &mut list,
    );
    list[3].file = "gone.jmp".into();
    issue(&office, &site, &list);
    let s = server(|_, c| {
        trust(c, &office);
        c.updates_url = Some(site.url("/hub"));
    })
    .await;
    let mut c = s.org("owner").await;
    let mut order = async |ids: Value| {
        let r = c.post(INSTALL, json!({ "ids": ids })).await;
        let left = c.get(&format!("{DATA}/jobs")).await.json();
        (
            r.status,
            r.json()["error"]["code"].clone(),
            left.as_array().unwrap().len(),
        )
    };
    for (ids, status, code) in [
        (json!(["map:monaco", "map:andorra"]), 507, "no_space"),
        (json!(["map:monaco", "map:kazakhstan"]), 409, "unavailable"),
        (json!(["map:monaco", "map:atlantis"]), 404, "not_found"),
        (json!(["../etc"]), 404, "not_found"),
        (json!([]), 400, "bad_request"),
        (json!(vec!["a"; 0]), 400, "bad_request"),
    ] {
        assert_eq!(order(ids.clone()).await, (status, json!(code), 0), "{ids}");
    }
    // What fails on the way fails what waits for it, and does not hang.
    assert_eq!(order(json!(["map:malta"])).await.0, 202);
    let done = jobs(&mut c).await;
    assert_eq!(done.len(), 2);
    assert!(
        done.iter().all(|j| j.1 == "failed" && j.2 != "internal"),
        "{done:?}"
    );
    assert_eq!(item(&mut c, "map:malta").await["state"], "available");
}

#[tokio::test(flavor = "multi_thread")]
async fn sources_are_in_the_list_and_only_for_administrators() {
    let site = Site::new().await;
    site.put("/list", records(12, 1, json!({})));
    let s = server(|_, _| ()).await;
    let mut c = s.org("owner").await;
    add(&mut c, &definition("office", &site.url("/list"))).await;
    // There is no repository: its part is absent, the rest is here.
    let r = c.get(&format!("{HUB}?q=office")).await.json();
    assert_eq!(r["repository"], json!({"configured": false}));
    let i = &r["items"][0];
    for (field, want) in [
        ("id", json!("source:office")),
        ("kind", json!("layer")),
        ("bbox", json!([46.0, 40.0, 88.0, 56.0])),
        ("state", json!("available")),
        ("origin", json!("source")),
        ("license", json!("CC-BY-4.0")),
    ] {
        assert_eq!(i[field], want, "{field} of {i}");
    }
    // Closed networks do not ask the world.
    let far = item(&mut c, "source:usgs-earthquakes").await;
    assert_eq!(
        (&far["state"], &far["reason"]),
        (&json!("unavailable"), &json!("air_gapped"))
    );
    assert!(
        ids(&mut c, "group=layer&country=PT&q=office")
            .await
            .is_empty()
    );
    assert_eq!(
        ids(&mut c, "group=layer&country=KZ&q=office").await.len(),
        1
    );

    let order = json!({"ids": ["source:office"]});
    let mut editor = s.user(&mut c, "editor", "editor").await;
    let mut guest = s.client();
    for (who, status) in [(&mut editor, 403), (&mut guest, 401)] {
        assert_eq!(who.get(HUB).await.status, status);
        assert_eq!(who.post(INSTALL, order.clone()).await.status, status);
    }
    let r = c.post(INSTALL, order).await;
    assert_eq!(
        (r.status, r.json()),
        (
            202,
            json!({"jobs": [], "sources": [{"source": "office", "error": null}]})
        )
    );
    let end = Instant::now() + Duration::from_secs(30);
    while item(&mut c, "source:office").await["state"] != "installed" {
        assert!(Instant::now() < end);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(state(&mut c, "office").await["current"]["objects"], 12);
}
