//! Managing map data over HTTP.

use super::mapdata::{build, publish};
use super::*;
use mappackage::SigningKey;
use std::time::Instant;

const DATA: &str = "/api/v1/data";

async fn send(c: &mut Client, method: &str, path: &str) -> Reply {
    c.send(method, &format!("{DATA}{path}"), "", vec![]).await
}

async fn put(c: &mut Client, id: &str, offset: usize, part: &[u8]) -> Reply {
    let path = format!("{DATA}/uploads/{id}?offset={offset}");
    c.send("PUT", &path, "application/octet-stream", part.to_vec())
        .await
}

async fn job(c: &mut Client, body: Value) -> String {
    let r = c.post(&format!("{DATA}/jobs"), body).await;
    assert_eq!(r.status, 202, "{r:?}");
    assert_eq!(r.json()["state"], "queued");
    r.json()["id"].as_str().unwrap().to_owned()
}

/// Waits until the job is as `f` wants it.
async fn job_until(c: &mut Client, id: &str, f: impl Fn(&Value) -> bool) -> Value {
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        let all = c.get(&format!("{DATA}/jobs")).await.json();
        let list = all.as_array().unwrap();
        let j = list.iter().find(|j| j["id"] == id).unwrap();
        if f(j) {
            return j.clone();
        }
        assert!(Instant::now() < end, "{j}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

async fn finish(c: &mut Client, id: &str) -> Value {
    let live = ["queued", "running"];
    job_until(c, id, |j| !live.contains(&j["state"].as_str().unwrap())).await
}

fn code(r: &Reply) -> (u16, String) {
    (r.status, r.code())
}

fn refusal(status: u16, code: &str) -> (u16, String) {
    (status, code.to_owned())
}

/// A key to sign with; its packages are accepted here.
fn trust_own_key(c: &crate::Config) {
    let key = SigningKey::generate(&c.package_key()).unwrap();
    std::fs::create_dir_all(c.trust_dir()).unwrap();
    std::fs::write(
        c.trust_dir().join("office.pub"),
        key.public().line("office"),
    )
    .unwrap();
}

/// Makes a version slow to work with.
fn enlarge(dir: &Path, bytes: usize) {
    let mut noise = vec![0; bytes];
    blake3::Hasher::new().finalize_xof().fill(&mut noise);
    std::fs::write(dir.join("ballast.bin"), &noise).unwrap();
    let path = dir.join("manifest.json");
    let mut m: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    m["files"]["ballast.bin"] =
        json!({"bytes": bytes, "blake3": blake3::hash(&noise).to_hex().as_str()});
    std::fs::write(path, m.to_string()).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_first_organization_and_only_when_allowed() {
    let s = TestServer::with(|d, _| publish(&d.join("data"), "kz", "1")).await;
    let mut owner = s.org("owner").await;
    let r = send(&mut owner, "GET", "/status").await;
    assert_eq!((r.status, &r.json()["manageable"]), (200, &json!(false)));
    for (method, path) in [
        ("GET", "/packages"),
        ("GET", "/jobs"),
        ("DELETE", "/datasets/kz/1"),
    ] {
        let r = send(&mut owner, method, path).await;
        assert_eq!(code(&r), refusal(403, "data_locked"), "{path}");
    }
    assert!(!s.config.data_dir.join("packages").exists());

    let s = TestServer::with(|_, c| c.manage_data = true).await;
    let mut first = s.org("first").await;
    let mut second = s.org("second").await;
    assert_eq!(send(&mut first, "GET", "/packages").await.status, 200);
    for path in ["/status", "/packages", "/uploads", "/jobs"] {
        let r = send(&mut second, "GET", path).await;
        assert_eq!(code(&r), refusal(403, "data_locked"), "{path}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_version_travels_as_a_package() {
    let s = TestServer::with(|d, c| {
        publish(&d.join("data"), "kz", "1");
        build(&d.join("data"), "kz", "2");
        c.manage_data = true;
    })
    .await;
    let mut c = s.org("owner").await;
    let v = send(&mut c, "GET", "/status").await.json();
    assert_eq!(
        (&v["mode"], &v["manageable"]),
        (&json!("on-premise"), &json!(true))
    );
    assert!(v["disk"]["total"].as_u64().unwrap() >= v["disk"]["free"].as_u64().unwrap());
    let list = v["datasets"].as_array().unwrap();
    let brief: Vec<_> = list
        .iter()
        .map(|d| {
            (
                d["version"].as_str().unwrap(),
                d["current"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(brief, [("2", false), ("1", true)]);
    assert_eq!(list[0]["sources"][0]["license"], "ODbL-1.0");
    assert_eq!(list[0]["created"], "2026-12-22T00:00:00Z");
    assert_eq!(list[0]["files"][1]["name"], "tiles.jgf");
    let sum: u64 = [0, 1]
        .map(|i| list[0]["files"][i]["bytes"].as_u64().unwrap())
        .iter()
        .sum();
    assert_eq!(list[0]["bytes"], sum);

    let export = json!({"kind": "export", "dataset": "kz", "version": "2"});
    let jobs = format!("{DATA}/jobs");
    let r = c.post(&jobs, export.clone()).await;
    assert_eq!(code(&r), refusal(409, "no_signing_key"));
    trust_own_key(&s.config);
    let v = send(&mut c, "GET", "/status").await.json();
    assert_eq!(v["trusted_keys"][0]["name"], "office");

    for (body, want) in [
        (
            json!({"kind": "verify", "dataset": "kz", "version": "9"}),
            404,
        ),
        (
            json!({"kind": "verify", "dataset": "..", "version": "1"}),
            404,
        ),
        (json!({"kind": "install", "file": "none.jmp"}), 404),
        (json!({"kind": "install", "file": "../x.jmp"}), 400),
        (json!({"kind": "format", "file": "x.jmp"}), 400),
        (
            json!({"kind": "export", "dataset": "kz", "version": "2", "base": "2"}),
            400,
        ),
        (
            json!({"kind": "export", "dataset": "kz", "version": "2", "files": ["../../x"]}),
            400,
        ),
    ] {
        assert_eq!(c.post(&jobs, body.clone()).await.status, want, "{body}");
    }
    let id = job(&mut c, export.clone()).await;
    let j = finish(&mut c, &id).await;
    assert_eq!(
        (&j["state"], &j["target"]),
        (&json!("done"), &json!("kz/2")),
        "{j}"
    );
    assert_eq!(j["done"], j["total"]);
    let r = c.post(&jobs, export).await;
    assert_eq!(code(&r), refusal(409, "file_exists"));
    let list = send(&mut c, "GET", "/packages").await.json();
    assert_eq!(list[0]["file"], "kz-2.jmp");
    assert_eq!(list[0]["info"]["trusted_by"], "office");
    assert_eq!(list[0]["error"], Value::Null);

    // It lies on another disk, as `jmaps world run --store` leaves it.
    let here = s.config.data_dir.join("datasets/kz/2");
    let far = s.config.data_dir.join("store/datasets/kz/2");
    std::fs::create_dir_all(far.parent().unwrap()).unwrap();
    std::fs::rename(&here, &far).unwrap();
    std::os::unix::fs::symlink(&far, &here).unwrap();

    // The version leaves and comes back from the package.
    let r = send(&mut c, "DELETE", "/datasets/kz/1").await;
    assert_eq!(code(&r), refusal(409, "dataset_active"));
    assert_eq!(send(&mut c, "DELETE", "/datasets/kz/2").await.status, 204);
    assert!(!far.exists() && here.symlink_metadata().is_err());
    assert_eq!(send(&mut c, "DELETE", "/datasets/kz/2").await.status, 404);
    let region = s.config.data_dir.join("datasets/kz");
    let names = std::fs::read_dir(&region).unwrap().count();
    assert_eq!(names, 2, "`1`, `current` and nothing else");
    let r = send(&mut c, "POST", "/datasets/kz/2/activate").await;
    assert_eq!(r.status, 404);
    let id = job(&mut c, json!({"kind": "install", "file": "kz-2.jmp"})).await;
    let j = finish(&mut c, &id).await;
    assert_eq!(j["state"], "done", "{j}");
    assert_eq!(
        c.get("/api/v1/datasets").await.json()[0]["version"],
        "1",
        "not by itself"
    );
    assert_eq!(
        send(&mut c, "POST", "/datasets/kz/2/activate").await.status,
        204
    );
    assert_eq!(c.get("/api/v1/datasets").await.json()[0]["version"], "2");
    assert_eq!(std::fs::read(region.join("current")).unwrap(), b"2\n");
    let tile = c.get("/api/v1/tiles/kz/2/0/0/0").await;
    assert_eq!(tile.status, 200);

    // Damage is found by the check, and a damaged version is not switched to.
    let old = region.join("1/tiles.jgf");
    let good = std::fs::read(&old).unwrap();
    let mut bad = good.clone();
    let middle = bad.len() / 2;
    bad[middle] ^= 1;
    std::fs::write(&old, bad).unwrap();
    let id = job(
        &mut c,
        json!({"kind": "verify", "dataset": "kz", "version": "1"}),
    )
    .await;
    let j = finish(&mut c, &id).await;
    assert_eq!(
        (&j["state"], &j["error"]),
        (&json!("failed"), &json!("bad_dataset"))
    );
    let r = send(&mut c, "POST", "/datasets/kz/1/activate").await;
    assert_eq!(code(&r), refusal(409, "dataset_rejected"));
    assert_eq!(std::fs::read(region.join("current")).unwrap(), b"2\n");
    assert_eq!(c.get("/api/v1/datasets").await.json()[0]["version"], "2");
    std::fs::write(&old, good).unwrap();
    assert_eq!(
        send(&mut c, "POST", "/datasets/kz/1/activate").await.status,
        204
    );
    assert_eq!(c.get("/api/v1/datasets").await.json()[0]["version"], "1");

    // An altered package and one of a stranger are not installed.
    let file = s.config.data_dir.join("packages/kz-2.jmp");
    assert_eq!(send(&mut c, "DELETE", "/datasets/kz/2").await.status, 204);
    std::fs::remove_file(s.config.trust_dir().join("office.pub")).unwrap();
    let list = send(&mut c, "GET", "/packages").await.json();
    assert_eq!(list[0]["info"]["trusted_by"], Value::Null, "{list}");
    let id = job(&mut c, json!({"kind": "install", "file": "kz-2.jmp"})).await;
    assert_eq!(finish(&mut c, &id).await["error"], "untrusted");
    let mut b = std::fs::read(&file).unwrap();
    b[200] ^= 1;
    std::fs::write(&file, b).unwrap();
    let list = send(&mut c, "GET", "/packages").await.json();
    assert_eq!(
        (&list[0]["info"], &list[0]["error"]),
        (&Value::Null, &json!("bad_signature"))
    );
    assert_eq!(
        send(&mut c, "DELETE", "/packages/kz-2.jmp").await.status,
        204
    );
    assert_eq!(
        send(&mut c, "DELETE", "/packages/kz-2.jmp").await.status,
        404
    );
    for bad in ["..%2F..%2Fstate%2Fmaster.key", ".uploads", "kz-2.jmp%00"] {
        assert_eq!(
            send(&mut c, "DELETE", &format!("/packages/{bad}"))
                .await
                .status,
            404
        );
    }

    let log = c.get("/api/v1/audit?limit=100").await.json();
    let seen: Vec<&str> = log
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["action"].as_str())
        .collect();
    for action in [
        "data.job.create",
        "data.job.done",
        "data.job.fail",
        "data.version.activate",
        "data.version.delete",
        "data.package.delete",
    ] {
        assert!(seen.contains(&action), "{action}: {seen:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_installation_survives_a_restart() {
    let s = TestServer::with(|d, c| {
        let data = d.join("data");
        publish(&data, "kz", "1");
        enlarge(&build(&data, "kz", "2"), 48 << 20);
        c.manage_data = true;
    })
    .await;
    trust_own_key(&s.config);
    let mut c = s.org("owner").await;
    let export = json!({"kind": "export", "dataset": "kz", "version": "2"});
    let id = job(&mut c, export).await;
    let r = send(&mut c, "DELETE", "/datasets/kz/2").await;
    assert_eq!(code(&r), refusal(409, "in_use"));
    assert_eq!(finish(&mut c, &id).await["state"], "done");
    assert_eq!(send(&mut c, "DELETE", "/datasets/kz/2").await.status, 204);

    let install = json!({"kind": "install", "file": "kz-2.jmp"});
    let id = job(&mut c, install.clone()).await;
    let waiting = json!({"kind": "verify", "dataset": "kz", "version": "1"});
    let second = job(&mut c, waiting).await;
    let some = |j: &Value| j["done"].as_u64().unwrap() > 4 << 20;
    let j = job_until(&mut c, &id, some).await;
    assert_eq!(j["state"], "running", "{j}");
    let r = c.post(&format!("{DATA}/jobs"), install.clone()).await;
    assert_eq!(code(&r), refusal(409, "in_use"), "once is enough");
    let r = send(&mut c, "DELETE", "/packages/kz-2.jmp").await;
    assert_eq!(code(&r), refusal(409, "in_use"));

    // The server stops in the middle.
    s.handle.shutdown().await;
    let staging = s.config.data_dir.join("staging");
    let left = |n: usize| {
        let l = std::fs::read_dir(&staging).unwrap();
        let dirs = l.filter(|e| e.as_ref().unwrap().path().is_dir()).count();
        assert_eq!(dirs, n);
    };
    left(1);
    let handle = start(s.config.clone()).await.unwrap();
    c.addr = handle.addr();
    c.origin = Some(format!("http://{}", handle.addr()));
    for id in [&id, &second] {
        assert_eq!(job_until(&mut c, id, |_| true).await["state"], "paused");
    }
    let steer = |id: &str, what: &str| format!("/jobs/{id}/{what}");
    let r = send(&mut c, "POST", &steer(&id, "resume")).await;
    assert_eq!((r.status, &r.json()["state"]), (200, &json!("queued")));
    let j = finish(&mut c, &id).await;
    assert_eq!(
        (&j["state"], &j["done"]),
        (&json!("done"), &j["total"]),
        "{j}"
    );
    let r = send(&mut c, "POST", &steer(&id, "cancel")).await;
    assert_eq!(code(&r), refusal(409, "job_state"));
    assert_eq!(
        send(&mut c, "POST", &steer(&id, "explode")).await.status,
        404
    );
    left(0);
    let manifest = s.config.data_dir.join("datasets/kz/2");
    geobuild::manifest::verify(&manifest).unwrap();

    // Paused by hand and given up: nothing stays.
    assert_eq!(send(&mut c, "DELETE", "/datasets/kz/2").await.status, 204);
    let id = job(&mut c, install).await;
    job_until(&mut c, &id, some).await;
    assert_eq!(send(&mut c, "POST", &steer(&id, "pause")).await.status, 200);
    assert_eq!(finish(&mut c, &id).await["state"], "paused");
    left(1);
    let r = send(&mut c, "POST", &steer(&id, "cancel")).await;
    assert_eq!(r.json()["state"], "cancelled");
    left(0);
    assert!(!manifest.exists());
    handle.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_package_arrives_in_parts() {
    let s = TestServer::with(|_, c| {
        c.manage_data = true;
        c.limits.chunk_bytes = 1000;
    })
    .await;
    let mut c = s.org("owner").await;
    let uploads = format!("{DATA}/uploads");
    for (file, bytes, status) in [
        ("../a.jmp", json!(5), 400),
        ("a/b.jmp", json!(5), 400),
        (".jmp", json!(5), 400),
        (".a.jmp", json!(5), 400),
        ("a.zip", json!(5), 400),
        ("a.jmp", json!(0), 400),
        ("a.jmp", json!(-1), 400),
        ("a.jmp", json!(1_u64 << 60), 507),
    ] {
        let r = c
            .post(&uploads, json!({"file": file, "bytes": bytes}))
            .await;
        assert_eq!(r.status, status, "{file} {bytes}: {r:?}");
    }
    let body: Vec<u8> = (0..2500_u32).map(|i| i as u8).collect();
    let r = c
        .post(&uploads, json!({"file": "a.jmp", "bytes": 2500}))
        .await;
    assert_eq!(r.status, 201, "{r:?}");
    let up = r.json();
    let id = up["id"].as_str().unwrap().to_owned();
    assert_eq!(
        up,
        json!({"id": id, "file": "a.jmp", "bytes": 2500, "offset": 0})
    );
    let r = c.post(&uploads, json!({"file": "a.jmp", "bytes": 5})).await;
    assert_eq!(code(&r), refusal(409, "file_exists"));

    let r = put(&mut c, &id, 0, &body[..1001]).await;
    assert_eq!(code(&r), refusal(413, "too_large"));
    let r = put(&mut c, &id, 0, &body[..1000]).await;
    assert_eq!((r.status, r.json()), (200, json!({"offset": 1000})));
    for offset in [0, 999, 2000] {
        let r = put(&mut c, &id, offset, &body[..500]).await;
        assert_eq!(code(&r), refusal(409, "wrong_offset"));
        assert_eq!(r.json()["offset"], 1000);
    }
    assert_eq!(put(&mut c, "nothing", 0, b"x").await.status, 404);

    s.handle.shutdown().await;
    let handle = start(s.config.clone()).await.unwrap();
    c.addr = handle.addr();
    c.origin = Some(format!("http://{}", handle.addr()));
    assert_eq!(c.get(&uploads).await.json()[0]["offset"], 1000);
    assert_eq!(
        send(&mut c, "GET", "/packages").await.json(),
        json!([]),
        "not before it is whole"
    );
    assert_eq!(put(&mut c, &id, 1000, &body[1000..2000]).await.status, 200);
    assert_eq!(
        put(&mut c, &id, 2000, &body[..501]).await.status,
        400,
        "too long"
    );
    let r = put(&mut c, &id, 2000, &body[2000..]).await;
    assert_eq!(r.json(), json!({"offset": 2500}));
    assert_eq!(c.get(&uploads).await.json(), json!([]));
    let file = s.config.data_dir.join("packages/a.jmp");
    assert_eq!(std::fs::read(&file).unwrap(), body);
    let list = send(&mut c, "GET", "/packages").await.json();
    assert_eq!(
        list,
        json!([{"file": "a.jmp", "bytes": 2500, "info": null, "error": "not_package"}])
    );

    let r = c.post(&uploads, json!({"file": "b.jmp", "bytes": 9})).await;
    let id = r.json()["id"].as_str().unwrap().to_owned();
    assert_eq!(
        send(&mut c, "DELETE", &format!("/uploads/{id}"))
            .await
            .status,
        204
    );
    assert_eq!(
        send(&mut c, "DELETE", &format!("/uploads/{id}"))
            .await
            .status,
        404
    );
    let left = std::fs::read_dir(s.config.data_dir.join("packages/.uploads")).unwrap();
    assert_eq!(left.count(), 0);
    handle.shutdown().await;
}

/// An update takes data from its base, so the base stays until it is there.
#[tokio::test(flavor = "multi_thread")]
async fn the_base_of_a_waiting_update_is_not_deleted() {
    let s = TestServer::with(|d, c| {
        let data = d.join("data");
        for v in ["1", "2", "3"] {
            enlarge(&build(&data, "kz", v), 1 << 20);
        }
        publish(&data, "kz", "9");
        c.manage_data = true;
    })
    .await;
    trust_own_key(&s.config);
    let mut c = s.org("owner").await;
    let export = json!({"kind": "export", "dataset": "kz", "version": "2", "base": "1"});
    let id = job(&mut c, export).await;
    assert_eq!(finish(&mut c, &id).await["state"], "done");

    // Nobody works any more, so the next job waits as long as we like.
    let jobs = s.handle.app.jobs.clone();
    tokio::task::spawn_blocking(move || jobs.stop())
        .await
        .unwrap();
    let id = job(
        &mut c,
        json!({"kind": "install", "file": "kz-2-from-1.jmp"}),
    )
    .await;
    let r = send(&mut c, "DELETE", "/datasets/kz/1").await;
    assert_eq!(r.status, 409, "{r:?}");
    assert_eq!(r.code(), "in_use");
    assert_eq!(send(&mut c, "DELETE", "/datasets/kz/3").await.status, 204);
    let r = send(&mut c, "POST", &format!("/jobs/{id}/cancel")).await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(send(&mut c, "DELETE", "/datasets/kz/1").await.status, 204);
}
