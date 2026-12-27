//! The journal of those on duty, and drills that never mix with the truth.

use super::channels::{channel, heard, http, on, server_with, telegram};
use super::events::{add, alerts, blocking, definition, install};
use super::*;
use crate::events::check::Seen;
use crate::store::now;

async fn journal(c: &mut Client, more: &str) -> Vec<Value> {
    let r = c.get(&format!("/api/v1/journal{more}")).await;
    assert_eq!(r.status, 200, "{r:?}");
    r.json()["entries"].as_array().unwrap().clone()
}

fn earthquake(name: &str) -> Value {
    json!({"name": name, "kind": "earthquake", "position": [76.9, 43.2], "radius_km": 30.0,
        "note": "Собрать дежурных"})
}

#[tokio::test(flavor = "multi_thread")]
async fn the_journal_tells_who_took_an_alert_and_what_was_done() {
    let s = server_with(None).await;
    let mut owner = s.org("owner").await;
    let mut editor = s.user(&mut owner, "duty", "editor").await;
    let mut viewer = s.user(&mut owner, "guest", "viewer").await;
    let app = s.handle.app.clone();
    add(&s, definition("a", "fire", 1), true).await;
    add(&s, definition("closed", "internal", 2), false).await;
    let watch = json!({"name": "Всё", "severity": "warning"});
    assert_eq!(owner.post("/api/v1/watches", watch).await.status, 201);
    install(&s, "a", now(), &[("one", 5, 76.0, 60.0)]).await;
    install(&s, "closed", now(), &[("own", 5, 76.0, 400.0)]).await;
    blocking(move || app.check_events(&mut Seen::default()).unwrap()).await;

    let open = alerts(&mut owner, "open").await;
    for a in open.as_array().unwrap() {
        let path = format!("/api/v1/alerts/{}/ack", a["id"].as_str().unwrap());
        // Twice: only the first one is a deed.
        for _ in 0..2 {
            assert_eq!(owner.post(&path, json!({})).await.status, 200);
        }
    }
    let all = journal(&mut owner, "").await;
    assert_eq!(all.len(), open.as_array().unwrap().len());
    assert!(
        all.iter()
            .all(|e| e["action"] == "acknowledged" && e["by"] == "owner")
    );
    let fire = open.as_array().unwrap().iter().find(|a| a["source"] == "a");
    let id = fire.unwrap()["id"].as_str().unwrap();

    let note = json!({"text": "Выехал наряд", "alert_id": id});
    assert_eq!(
        editor.post("/api/v1/journal", note.clone()).await.status,
        201
    );
    assert_eq!(viewer.post("/api/v1/journal", note).await.status, 403);
    let lost = json!({"text": "?", "alert_id": "none"});
    assert_eq!(editor.post("/api/v1/journal", lost).await.status, 404);
    assert_eq!(
        editor
            .post("/api/v1/journal", json!({"text": "  "}))
            .await
            .status,
        400
    );
    let about = journal(&mut viewer, &format!("?about={id}")).await;
    let said: Vec<_> = about
        .iter()
        .map(|e| (&e["action"], &e["by"], &e["text"]))
        .collect();
    assert_eq!(
        said,
        [
            (&json!("note"), &json!("duty"), &json!("Выехал наряд")),
            (&json!("acknowledged"), &json!("owner"), &json!("")),
        ]
    );
    assert_eq!(about[0]["event"]["names"]["ru"], "Test one");
    // What was written of an event of a closed source is closed as well.
    let seen = journal(&mut viewer, "").await;
    assert!(
        seen.iter().all(|e| e["event"]["kind"] != "internal"),
        "{seen:?}"
    );
    let page = journal(&mut owner, "?limit=1").await;
    let next = format!("?limit=1&before={}", page[0]["seq"]);
    assert_ne!(journal(&mut owner, &next).await[0]["id"], page[0]["id"]);
    // Another organization has a journal of its own; nobody else has any.
    assert_eq!(s.client().get("/api/v1/journal").await.status, 401);
    let raw = std::fs::read(s.config.state_dir.join("maps.db")).unwrap();
    let wal = std::fs::read(s.config.state_dir.join("maps.db-wal")).unwrap_or_default();
    let word = "Выехал наряд".as_bytes();
    assert!(
        ![raw, wal]
            .iter()
            .any(|f| f.windows(word.len()).any(|w| w == word))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_drill_is_marked_everywhere_and_is_never_an_event() {
    let s = server_with(None).await;
    let mut owner = s.org("owner").await;
    let mut viewer = s.user(&mut owner, "guest", "viewer").await;
    let app = s.handle.app.clone();
    add(&s, definition("a", "fire", 1), true).await;
    let watch = json!({"name": "Всё", "severity": "info"});
    assert_eq!(owner.post("/api/v1/watches", watch).await.status, 201);
    let (one, wants, _) = http(&[]);
    let (two, not, _) = http(&[]);
    let a = channel(&mut owner, "Учебный", telegram(one, &[7])).await;
    let b = channel(&mut owner, "Штаб", telegram(two, &[7])).await;
    let r = owner.json("PATCH", &a, json!({"drills": true})).await;
    assert_eq!(r.status, 200);
    on(&mut owner, &a).await;
    on(&mut owner, &b).await;

    let r = viewer.post("/api/v1/drills", earthquake("Толчок")).await;
    assert_eq!(r.status, 403);
    let r = owner.post("/api/v1/drills", earthquake("Толчок")).await;
    assert_eq!(r.status, 201, "{r:?}");
    let d = r.json();
    assert_eq!((&d["drill"], &d["ended"]), (&json!(true), &Value::Null));
    let text = |all: &[(String, String)], i: usize| {
        let v: Value = serde_json::from_str(&all[i].1).unwrap();
        v["text"].as_str().unwrap().to_owned()
    };
    let told = text(&heard(&app, &wants, 1).await, 0);
    assert!(told.starts_with("УЧЕНИЕ: Толчок\n"), "{told}");
    assert!(told.contains("Настоящей опасности нет") && told.ends_with("— УЧЕНИЕ —"));

    // The rules look, and find nothing: a drill is in no feed.
    let look = app.clone();
    blocking(move || look.check_events(&mut Seen::default()).unwrap()).await;
    assert_eq!(alerts(&mut owner, "all").await, json!([]));
    assert_eq!(
        owner.get("/api/v1/events").await.json()["events"],
        json!([])
    );

    let list = viewer.get("/api/v1/drills").await.json();
    assert_eq!(list.as_array().unwrap().len(), 1);
    let id = d["id"].as_str().unwrap();
    let note = json!({"text": "Все собрались за 12 минут", "drill_id": id});
    assert_eq!(owner.post("/api/v1/journal", note).await.status, 201);
    let end = format!("/api/v1/drills/{id}/end");
    for _ in 0..2 {
        let r = owner.post(&end, json!({})).await;
        assert!(r.status == 200 && r.json()["ended"].is_string());
    }
    let told = text(&heard(&app, &wants, 2).await, 1);
    assert!(told.starts_with("УЧЕНИЕ: окончено: Толчок\n"), "{told}");
    assert_eq!(
        not.lock().unwrap().len(),
        0,
        "a channel without drills is silent"
    );
    let all = journal(&mut owner, &format!("?about={id}")).await;
    let deeds: Vec<_> = all.iter().map(|e| e["action"].as_str().unwrap()).collect();
    assert_eq!(deeds, ["drill_ended", "note", "drill_started"]);
    assert!(
        all.iter()
            .all(|e| e["drill"] == true && e["drill_name"] == "Толчок")
    );

    for i in 0..5 {
        let r = owner
            .post("/api/v1/drills", earthquake(&i.to_string()))
            .await;
        assert_eq!(r.status, 201);
    }
    let r = owner.post("/api/v1/drills", earthquake("6")).await;
    assert_eq!(r.json()["error"]["code"], "quota_exceeded", "{r:?}");
    let wrong = json!({"name": "x", "kind": "fire", "position": [200, 0]});
    assert_eq!(owner.post("/api/v1/drills", wrong).await.status, 400);
}
