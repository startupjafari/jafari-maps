//! Packages of maps and layers, the repository, the history and trust.

use super::mapdata::{build, publish};
use super::sources::{Site, add, definition, records, server, state, sync};
use super::*;
use mappackage::{LayerRecord, LayersMeta, SigningKey, create_layers};
use std::path::PathBuf;
use std::time::Instant;

pub const DATA: &str = "/api/v1/data";

fn code(r: &Reply) -> (u16, String) {
    (r.status, r.code())
}

fn refusal(status: u16, code: &str) -> (u16, String) {
    (status, code.to_owned())
}

pub async fn job(c: &mut Client, body: Value) -> Value {
    let r = c.post(&format!("{DATA}/jobs"), body).await;
    assert_eq!(r.status, 202, "{r:?}");
    let id = r.json()["id"].clone();
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        let all = c.get(&format!("{DATA}/jobs")).await.json();
        let j = all
            .as_array()
            .unwrap()
            .iter()
            .find(|j| j["id"] == id)
            .unwrap()
            .clone();
        if !["queued", "running"].contains(&j["state"].as_str().unwrap()) {
            return j;
        }
        assert!(Instant::now() < end, "{j}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

pub async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(f).await.unwrap()
}

/// The office that makes packages: a key and an engine of its own.
pub struct Office {
    pub dir: tempfile::TempDir,
    pub key: SigningKey,
}

impl Office {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let key = SigningKey::generate(&dir.path().join("office.key")).unwrap();
        Self { dir, key }
    }

    fn line(&self) -> String {
        self.key.public().line("office")
    }

    /// A package with one layer whose data is of the time `fetched`.
    pub fn layers(&self, to: &Path, file: &str, version: u64, fetched: i64, n: usize) -> PathBuf {
        self.layers_of("office", to, file, version, fetched, n)
    }

    fn layers_of(
        &self,
        id: &str,
        to: &Path,
        file: &str,
        version: u64,
        fetched: i64,
        n: usize,
    ) -> PathBuf {
        let mut d = definition(id, "https://example.org/list");
        d["internal"] = json!(false);
        d["schedule"]["at_least"] = json!("1m");
        let text = self.dir.path().join(format!("{file}.jsonl"));
        let head = json!({"schema": 1, "definition": d, "version": version, "base": null,
            "observed": null, "fetched": fetched});
        let mut lines = format!("{head}\n");
        for i in 0..n {
            let o = json!({"id": format!("p{i}"), "geometry": {"type": "Point",
                "coordinates": [70.0 + i as f64 * 0.01, 45.0]}, "names": {"ru": "П"},
                "props": {"v": version}});
            lines += &format!("{}\n", json!({ "put": o }));
        }
        lines += &format!("{}\n", json!({"end": {"put": n, "del": 0}}));
        std::fs::write(&text, lines).unwrap();
        let record = LayerRecord {
            source: id.into(),
            version,
            base: None,
            observed: None,
            fetched,
            objects: n as u64,
            changes: None,
            license: "CC-BY-4.0".into(),
            attribution: "Test office".into(),
            url: "https://example.org/l".into(),
            names: [("ru".to_owned(), "Датчики".to_owned())].into(),
        };
        let meta = LayersMeta {
            id: "layers".into(),
            version: version.to_string(),
            base: None,
            names: [("ru".to_owned(), "Слои".to_owned())].into(),
            region: None,
            bbox: None,
        };
        std::fs::create_dir_all(to).unwrap();
        let out = to.join(file);
        let files = [(id.to_owned(), text)];
        create_layers(&files, &[record], &meta, &out, &self.key, &()).unwrap();
        out
    }
}

pub fn trust(c: &Config, o: &Office) {
    std::fs::create_dir_all(c.trust_dir()).unwrap();
    std::fs::write(c.trust_dir().join("office.pub"), o.line()).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn layers_come_as_a_package() {
    let office = Office::new();
    let s = server(|_, c| trust(c, &office)).await;
    let packages = s.config.data_dir.join("packages");
    let day = 86_400;
    let now = crate::store::now();
    office.layers(&packages, "l2.jmp", 2, now - day, 20);
    office.layers(&packages, "l1.jmp", 1, now - 5 * day, 10);
    let mut c = s.org("owner").await;

    let p = c
        .get(&format!("{DATA}/packages/l2.jmp/preview"))
        .await
        .json();
    assert_eq!(
        (&p["installable"], &p["error"]),
        (&json!(true), &Value::Null),
        "{p}"
    );
    let l = &p["layers"][0];
    assert_eq!(
        (&l["source"], &l["installed"], &l["added"]),
        (&json!("office"), &Value::Null, &json!(20)),
        "{p}"
    );
    assert_eq!(p["info"]["kind"], "layers");
    assert!(
        !s.config
            .data_dir
            .join("staging/preview")
            .join("l2")
            .exists()
    );

    let j = job(&mut c, json!({"kind": "install", "file": "l2.jmp"})).await;
    assert_eq!(j["state"], "done", "{j}");
    let v = state(&mut c, "office").await;
    assert_eq!(
        (&v["current"]["objects"], &v["enabled"]),
        (&json!(20), &json!(false)),
        "{v}"
    );

    // The older one: seen in the preview, refused, and possible on purpose.
    let p = c
        .get(&format!("{DATA}/packages/l1.jmp/preview"))
        .await
        .json();
    assert_eq!(
        (&p["older"], &p["layers"][0]["older"]),
        (&json!(true), &json!(true)),
        "{p}"
    );
    let j = job(&mut c, json!({"kind": "install", "file": "l1.jmp"})).await;
    assert_eq!(
        (&j["state"], &j["error"]),
        (&json!("failed"), &json!("older")),
        "{j}"
    );
    assert_eq!(
        state(&mut c, "office").await["current"]["objects"],
        20,
        "kept"
    );
    let j = job(
        &mut c,
        json!({"kind": "install", "file": "l1.jmp", "allow_older": true}),
    )
    .await;
    assert_eq!(j["state"], "done", "{j}");
    assert_eq!(state(&mut c, "office").await["current"]["objects"], 10);

    let h = c.get(&format!("{DATA}/history")).await.json();
    let brief: Vec<_> = h
        .as_array()
        .unwrap()
        .iter()
        .map(|h| {
            (
                h["ok"].as_bool().unwrap(),
                h["older"].as_bool().unwrap(),
                h["package"].as_str().unwrap(),
                h["actor"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        brief,
        [
            (true, true, "l1.jmp", "owner"),
            (false, false, "l1.jmp", "owner"),
            (true, false, "l2.jmp", "owner")
        ],
        "{h}"
    );
    let log = c.get("/api/v1/audit?limit=500").await;
    assert!(String::from_utf8_lossy(&log.body).contains("data.install.older"));
    // The version before is still here.
    let versions = c.get("/api/v1/sources/office/versions").await.json();
    let before = versions
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["objects"] == 20)
        .unwrap();
    let r = c
        .post(
            "/api/v1/sources/office/rollback",
            json!({"version": before["version"]}),
        )
        .await;
    assert_eq!(r.json()["current"]["objects"], 20, "{r:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bad_package_changes_nothing() {
    let (office, stranger) = (Office::new(), Office::new());
    let s = server(|_, c| trust(c, &office)).await;
    let packages = s.config.data_dir.join("packages");
    let now = crate::store::now();
    let good = office.layers(&packages, "good.jmp", 2, now - 60, 20);
    stranger.layers(&packages, "foreign.jmp", 3, now, 5);
    let mut b = std::fs::read(&good).unwrap();
    let middle = b.len() / 2;
    b[middle] ^= 1;
    std::fs::write(packages.join("broken.jmp"), b).unwrap();
    let mut c = s.org("owner").await;
    assert_eq!(
        job(&mut c, json!({"kind": "install", "file": "good.jmp"})).await["state"],
        "done"
    );

    let p = c
        .get(&format!("{DATA}/packages/foreign.jmp/preview"))
        .await
        .json();
    assert_eq!(
        (&p["installable"], &p["error"]),
        (&json!(false), &json!("untrusted")),
        "{p}"
    );
    let j = job(&mut c, json!({"kind": "install", "file": "foreign.jmp"})).await;
    assert_eq!(
        (&j["state"], &j["error"]),
        (&json!("failed"), &json!("untrusted"))
    );
    let j = job(&mut c, json!({"kind": "install", "file": "broken.jmp"})).await;
    assert_eq!(j["state"], "failed", "{j}");
    let r = c.get(&format!("{DATA}/packages/nothing.jmp/preview")).await;
    assert_eq!(r.status, 404);
    assert_eq!(state(&mut c, "office").await["current"]["objects"], 20);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_map_is_installed_switched_and_switched_back() {
    let office = Office::new();
    // Built elsewhere.
    let dir = build(&office.dir.path().join("made"), "kz", "2");
    let s = server(|d, c| {
        publish(&d.join("data"), "kz", "1");
        trust(c, &office);
    })
    .await;
    let packages = s.config.data_dir.join("packages");
    std::fs::create_dir_all(&packages).unwrap();
    let options = mappackage::PackOptions::default();
    mappackage::create(&dir, &packages.join("kz-2.jmp"), &office.key, &options, &()).unwrap();
    let mut c = s.org("owner").await;
    let p = c
        .get(&format!("{DATA}/packages/kz-2.jmp/preview"))
        .await
        .json();
    assert_eq!(p["installable"], true, "{p}");
    assert_eq!(
        (&p["map"]["installed"], &p["map"]["incoming"]),
        (&json!("1"), &json!("2"))
    );
    let j = job(
        &mut c,
        json!({"kind": "install", "file": "kz-2.jmp", "activate": true}),
    )
    .await;
    assert_eq!(j["state"], "done", "{j}");
    let serving =
        async |c: &mut Client| c.get("/api/v1/datasets").await.json()[0]["version"].clone();
    assert_eq!(serving(&mut c).await, "2");
    let r = c
        .post(&format!("{DATA}/datasets/kz/1/activate"), json!({}))
        .await;
    assert_eq!(r.status, 204);
    assert_eq!(serving(&mut c).await, "1");
    let h = c.get(&format!("{DATA}/history")).await.json();
    let brief: Vec<_> = h
        .as_array()
        .unwrap()
        .iter()
        .map(|h| {
            (
                h["version"].as_str().unwrap(),
                h["previous"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(brief, [("1", "2"), ("2", "1"), ("2", "1")], "{h}");
}

#[tokio::test(flavor = "multi_thread")]
async fn updates_come_from_a_repository_inside() {
    let office = Office::new();
    let site = Site::new().await;
    let from = office.dir.path().join("hub");
    let now = crate::store::now();
    let file = office.layers(&from.join("packages"), "l2.jmp", 2, now, 20);
    let catalog = async |issued: &str| {
        let i = mappackage::inspect(
            &file,
            &mappackage::TrustStore::open(&from.join("none")).unwrap(),
        );
        let hash = blake3::hash(&std::fs::read(&file).unwrap())
            .to_hex()
            .to_string();
        let e = datahub::repo::Entry::new("l2.jmp", hash, i.unwrap());
        let text = json!({"schema": 1, "issued": issued, "packages": [e]}).to_string();
        site.put("/hub/catalog.json", text.clone());
        site.put(
            "/hub/catalog.json.sig",
            office.key.sign_text(text.as_bytes()).unwrap().to_vec(),
        );
        site.put("/hub/packages/l2.jmp", std::fs::read(&file).unwrap());
    };
    catalog("2026-12-20T00:00:00Z").await;
    let s = server(|_, c| c.updates_url = Some(site.url("/hub"))).await;
    let mut c = s.org("owner").await;
    let path = format!("{DATA}/updates");
    // Nobody is trusted yet.
    let u = c.get(&path).await.json();
    assert_eq!(
        (&u["configured"], &u["packages"]),
        (&json!(true), &json!([]))
    );
    assert!(u["error"].is_string(), "{u}");
    let key = json!({"key": office.line(), "password": PASSWORD});
    assert_eq!(c.post(&format!("{DATA}/trust"), key).await.status, 201);
    let u = c.get(&path).await.json();
    assert_eq!(
        (&u["error"], &u["packages"][0]["state"]),
        (&Value::Null, &json!("new")),
        "{u}"
    );

    let get = json!({"kind": "download", "package": "l2.jmp"});
    let j = job(&mut c, get.clone()).await;
    assert_eq!(
        (&j["state"], &j["kind"]),
        (&json!("done"), &json!("download")),
        "{j}"
    );
    assert_eq!(
        c.get(&path).await.json()["packages"][0]["state"],
        "downloaded"
    );
    let r = c.post(&format!("{DATA}/jobs"), get).await;
    assert_eq!(code(&r), refusal(409, "file_exists"));
    let j = job(&mut c, json!({"kind": "install", "file": "l2.jmp"})).await;
    assert_eq!(j["state"], "done", "{j}");
    assert_eq!(
        c.get(&path).await.json()["packages"][0]["state"],
        "installed"
    );

    // An old list would hide newer packages.
    catalog("2026-12-19T00:00:00Z").await;
    let print = office.key.public().fingerprint();
    let path_trust = format!("{DATA}/trust/{print}");
    let r = c
        .json("DELETE", &path_trust, json!({"password": PASSWORD}))
        .await;
    assert_eq!(r.status, 204, "{r:?}");
    let key = json!({"key": office.line(), "password": PASSWORD});
    assert_eq!(c.post(&format!("{DATA}/trust"), key).await.status, 201);
    assert_eq!(c.get(&path).await.json()["error"], "catalog_older");

    let s = server(|_, _| ()).await;
    let mut c = s.org("owner").await;
    assert_eq!(c.get(&path).await.json(), json!({"configured": false}));
    let r = c
        .post(
            &format!("{DATA}/jobs"),
            json!({"kind": "download", "package": "a.jmp"}),
        )
        .await;
    assert_eq!(code(&r), refusal(409, "no_updates"));
}

#[tokio::test(flavor = "multi_thread")]
async fn only_an_owner_with_the_password_changes_trust() {
    let office = Office::new();
    let s = server(|_, _| ()).await;
    let mut owner = s.org("owner").await;
    let mut admin = s.user(&mut owner, "admin", "admin").await;
    let path = format!("{DATA}/trust");
    let body = json!({"key": office.line(), "password": PASSWORD});
    assert_eq!(
        code(&admin.post(&path, body.clone()).await),
        refusal(403, "forbidden")
    );
    for password in [json!(null), json!("wrong password!")] {
        let b = json!({"key": office.line(), "password": password});
        assert_eq!(
            code(&owner.post(&path, b).await),
            refusal(400, "wrong_password")
        );
    }
    let r = owner
        .post(&path, json!({"key": "rubbish", "password": PASSWORD}))
        .await;
    assert_eq!(code(&r), refusal(400, "bad_key"));
    let r = owner
        .post(&path, json!({"key": office.line(), "dry_run": true}))
        .await;
    let print = office.key.public().fingerprint();
    assert_eq!((r.status, &r.json()["fingerprint"]), (200, &json!(print)));
    let keys = async |c: &mut Client| {
        let v = c.get(&format!("{DATA}/status")).await.json();
        v["trusted_keys"].as_array().unwrap().len()
    };
    assert_eq!(keys(&mut owner).await, 0, "nothing was changed yet");
    let r = owner.post(&path, body.clone()).await;
    assert_eq!(r.status, 201, "{r:?}");
    assert_eq!(keys(&mut owner).await, 1);
    let named = json!({"key": office.line(), "name": "other", "password": PASSWORD});
    assert_eq!(
        code(&owner.post(&path, named).await),
        refusal(409, "key_exists")
    );

    let one = format!("{path}/{print}");
    let good = json!({"password": PASSWORD});
    assert_eq!(admin.json("DELETE", &one, good.clone()).await.status, 403);
    let bad = json!({"password": "wrong password!"});
    assert_eq!(
        code(&owner.json("DELETE", &one, bad).await),
        refusal(400, "wrong_password")
    );
    assert_eq!(owner.json("DELETE", &one, good.clone()).await.status, 204);
    assert_eq!(owner.json("DELETE", &one, good).await.status, 404);
    assert_eq!(keys(&mut owner).await, 0);
    let log = owner.get("/api/v1/audit?limit=500").await;
    let log = String::from_utf8_lossy(&log.body).into_owned();
    assert!(log.contains("data.trust.add") && log.contains("data.trust.delete"));
}

/// Sources and their data stay when the server is started again.
#[tokio::test(flavor = "multi_thread")]
async fn a_restart_keeps_layers() {
    let site = Site::new().await;
    site.put("/list", records(12, 1, json!({})));
    let s = server(|_, _| ()).await;
    let mut c = s.org("owner").await;
    add(&mut c, &definition("office", &site.url("/list"))).await;
    sync(&mut c, "office").await;
    s.handle.shutdown().await;
    let cfg = s.config.clone();
    let handle = start(cfg).await.unwrap();
    let mut c = Client {
        addr: handle.addr(),
        ..c
    }
    .origin(Some(&format!("http://{}", handle.addr())));
    assert_eq!(state(&mut c, "office").await["current"]["objects"], 12);
    handle.shutdown().await;
    blocking(|| ()).await;
}

/// Several pages open while the repository is slow to answer.
#[tokio::test(flavor = "multi_thread")]
async fn simultaneous_questions_about_updates_all_end() {
    let l = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let url = format!("http://{}/hub", l.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((s, _)) = l.accept().await {
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(500)).await;
                drop(s);
            });
        }
    });
    let office = Office::new();
    let s = server(|_, c| c.updates_url = Some(url)).await;
    let mut owner = s.org("owner").await;
    let mut all = tokio::task::JoinSet::new();
    for _ in 0..4 {
        let mut c = owner.clone();
        all.spawn(async move { c.get(&format!("{DATA}/updates")).await.status });
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    let key = json!({"key": office.line(), "password": PASSWORD});
    let work = async {
        assert_eq!(owner.post(&format!("{DATA}/trust"), key).await.status, 201);
        while let Some(status) = all.join_next().await {
            assert_eq!(status.unwrap(), 200);
        }
        let r = owner.get(&format!("{DATA}/updates")).await;
        assert!(r.json()["error"].is_string(), "{r:?}");
    };
    tokio::time::timeout(Duration::from_secs(60), work)
        .await
        .expect("a deadlock");
}

/// A layer from a package is closed, and an update keeps what was chosen.
#[tokio::test(flavor = "multi_thread")]
async fn a_package_neither_opens_nor_closes_a_layer() {
    let office = Office::new();
    let s = server(|_, c| trust(c, &office)).await;
    let packages = s.config.data_dir.join("packages");
    let now = crate::store::now();
    for (v, objects) in [(1, 10), (2, 11), (3, 12)] {
        let file = format!("l{v}.jmp");
        office.layers(&packages, &file, v, now - 500 + v as i64 * 100, objects);
    }
    let mut c = s.org("owner").await;
    let mut guest = s.client();
    let card = "/api/v1/sources/office/objects/p1";
    let set = "/api/v1/sources/office";
    let closed = json!({"role": "viewer", "users": null});
    let editors = json!({"role": "editor", "users": null});
    let steps = [
        (closed, 404, Some(editors.clone())),
        (editors, 404, Some(Value::Null)),
        (Value::Null, 200, None),
    ];
    for (i, (access, status, next)) in steps.into_iter().enumerate() {
        let file = format!("l{}.jmp", i + 1);
        let p = c.get(&format!("{DATA}/packages/{file}/preview")).await;
        let l = p.json()["layers"][0].clone();
        assert_eq!((&l["access"], &l["new"]), (&access, &json!(i == 0)), "{l}");
        let j = job(&mut c, json!({"kind": "install", "file": file})).await;
        assert_eq!(j["state"], "done", "{j}");
        assert_eq!(state(&mut c, "office").await["access"], access, "{file}");
        assert_eq!(guest.get(card).await.status, status, "{file}");
        if let Some(next) = next {
            let r = c.json("PATCH", set, json!({ "access": next })).await;
            assert_eq!(r.status, 200, "{r:?}");
        }
    }
}

/// A newer program has a built-in source with the id of one that is here.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_built_in_source_does_not_take_over_ours() {
    const ID: &str = "usgs-earthquakes";
    let office = Office::new();
    let site = Site::new().await;
    site.put("/list", records(12, 1, json!({})));
    let s = server(|_, c| trust(c, &office)).await;
    let mut c = s.org("owner").await;
    add(&mut c, &definition("office", &site.url("/list"))).await;
    sync(&mut c, "office").await;
    assert_eq!(state(&mut c, "office").await["hides_builtin"], false);
    s.handle.shutdown().await;

    // As if our source always had this id and the program did not.
    let dir = s.config.engine_dir();
    let db = rusqlite::Connection::open(dir.join("engine.db")).unwrap();
    db.pragma_update(None, "foreign_keys", false).unwrap();
    for sql in [
        "UPDATE sources SET definition = json_set(definition, '$.id', ?1), id = ?1
         WHERE id = 'office'",
        "UPDATE versions SET source = ?1 WHERE source = 'office'",
        "UPDATE runs SET source = ?1 WHERE source = 'office'",
    ] {
        assert!(db.execute(sql, [ID]).unwrap() > 0);
    }
    drop(db);
    let file = |id: &str| dir.join(format!("sources/{id}.db"));
    std::fs::rename(file("office"), file(ID)).unwrap();

    let handle = start(s.config.clone()).await.unwrap();
    let origin = format!("http://{}", handle.addr());
    let mut c = Client {
        addr: handle.addr(),
        ..c
    }
    .origin(Some(&origin));
    let mut guest = Client::new(handle.addr());
    let card = format!("/api/v1/sources/{ID}/objects/o1");
    let v = state(&mut c, ID).await;
    assert_eq!(
        (&v["builtin"], &v["hides_builtin"], &v["access"]),
        (
            &json!(false),
            &json!(true),
            &json!({"role": "viewer", "users": null})
        )
    );
    assert_eq!(v["definition"]["names"], json!({"ru": "Датчики"}));
    assert_eq!(v["current"]["objects"], 12);
    assert_eq!(c.get(&card).await.status, 200);
    assert_eq!(guest.get(&card).await.status, 404);

    // A package means the built-in source: its data must not come into ours.
    let packages = s.config.data_dir.join("packages");
    office.layers_of(ID, &packages, "new.jmp", 9, crate::store::now() + 60, 5);
    let p = c.get(&format!("{DATA}/packages/new.jmp/preview")).await;
    assert_eq!(p.json()["error"], "id_taken", "{p:?}");
    let j = job(&mut c, json!({"kind": "install", "file": "new.jmp"})).await;
    assert_eq!(
        (&j["state"], &j["error"]),
        (&json!("failed"), &json!("id_taken"))
    );
    assert_eq!(state(&mut c, ID).await["current"]["objects"], 12);

    // Without ours the built-in one is there, and has nothing of it.
    assert_eq!(c.delete(&format!("/api/v1/sources/{ID}")).await.status, 204);
    let v = state(&mut c, ID).await;
    assert_eq!(
        (&v["builtin"], &v["hides_builtin"], &v["current"]),
        (&json!(true), &json!(false), &Value::Null)
    );
    assert_eq!(c.get(&card).await.status, 404);
    let j = job(&mut c, json!({"kind": "install", "file": "new.jmp"})).await;
    assert_eq!(j["state"], "done", "{j}");
    handle.shutdown().await;
}
