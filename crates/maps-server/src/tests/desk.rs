//! What an organization decides about Jafari Nano, and Nano for programs.

use super::events::{add, blocking, definition, install, server};
use super::fields::forecast_file;
use super::*;
use crate::store::now;

const RULES: &str = "/api/v1/assistant/rules";
const COMMANDS: &str = "/api/v1/assistant/commands";
const JOURNAL: &str = "/api/v1/assistant/journal";
const ASK: &str = "/api/v1/assistant/ask";

#[tokio::test(flavor = "multi_thread")]
async fn a_closed_skill_is_refused_by_the_server() {
    let s = server().await;
    let mut owner = s.org("owner").await;
    let mut viewer = s.user(&mut owner, "viewer", "viewer").await;
    let mut editor = s.user(&mut owner, "editor", "editor").await;
    let mut other = s.org("other").await;
    let mut anybody = s.client();
    let feed = "/api/v1/events";
    assert_eq!(anybody.get(feed).await.status, 200);
    let rules = json!({"journal": false, "skills": {"events": "editor"}});
    assert_eq!(viewer.json("PUT", RULES, rules.clone()).await.status, 403);
    assert_eq!(editor.get(RULES).await.status, 403);
    let r = owner.json("PUT", RULES, rules).await;
    assert_eq!(r.status, 200, "{r:?}");
    for c in [&mut viewer, &mut anybody] {
        for path in [feed, "/api/v1/events/summary"] {
            let r = c.get(path).await;
            assert_eq!(r.status, 403, "{r:?}");
            assert_eq!(r.json()["error"]["code"], "skill_closed");
        }
        assert_eq!(
            c.get("/api/v1/assistant/desk").await.json()["closed"],
            json!(["events"])
        );
        // The rest of the map is as it was.
        assert_eq!(c.get("/api/v1/catalog").await.status, 200);
    }
    // A person of another organization has rules of their own.
    for c in [&mut editor, &mut owner, &mut other] {
        assert_eq!(c.get(feed).await.status, 200);
    }
    let bad = json!({"journal": false, "skills": {"everything": "viewer"}});
    assert_eq!(owner.json("PUT", RULES, bad).await.status, 400);
}

#[tokio::test(flavor = "multi_thread")]
async fn commands_are_written_by_editors_and_seen_by_the_organization() {
    let s = server().await;
    let mut owner = s.org("owner").await;
    let mut viewer = s.user(&mut owner, "viewer", "viewer").await;
    let mut editor = s.user(&mut owner, "editor", "editor").await;
    let mut other = s.org("other").await;
    let round = json!({"name": "Утренний обход", "requests": ["погода в Астане", "пожары рядом"]});
    assert_eq!(viewer.post(COMMANDS, round.clone()).await.status, 403);
    assert_eq!(s.client().get(COMMANDS).await.status, 401);
    let r = editor.post(COMMANDS, round.clone()).await;
    assert_eq!(r.status, 201, "{r:?}");
    let id = r.json()["id"].as_str().unwrap().to_owned();
    // The case of letters does not make another command.
    let twin = json!({"name": "утренний ОБХОД", "requests": ["x"]});
    let r = owner.post(COMMANDS, twin).await;
    assert_eq!(
        (r.status, &r.json()["error"]["code"]),
        (409, &json!("name_taken"))
    );
    let r = viewer.get(COMMANDS).await.json();
    assert_eq!(r[0]["requests"], round["requests"]);
    assert_eq!(r[0]["author"], "editor");
    assert_eq!(other.get(COMMANDS).await.json(), json!([]));
    let path = format!("{COMMANDS}/{id}");
    assert_eq!(other.json("DELETE", &path, json!({})).await.status, 404);
    let new = json!({"name": "Утренний обход", "requests": ["землетрясения"]});
    let r = owner.json("PUT", &path, new).await;
    assert_eq!(
        (r.status, &r.json()["requests"]),
        (200, &json!(["землетрясения"]))
    );
    for bad in [
        json!({"name": "", "requests": ["x"]}),
        json!({"name": "a", "requests": []}),
        json!({"name": "a", "requests": vec!["x"; 13]}),
    ] {
        assert_eq!(owner.post(COMMANDS, bad).await.status, 400);
    }
    // Neither the name nor the requests lie open in the database.
    let raw = std::fs::read(s.handle.app.config.state_dir.join("maps.db")).unwrap();
    let wal = std::fs::read(s.handle.app.config.state_dir.join("maps.db-wal")).unwrap();
    for file in [raw, wal] {
        let has = |w: &str| file.windows(w.len()).any(|x| x == w.as_bytes());
        assert!(!has("обход") && !has("землетрясения"));
    }
    let r = editor.json("DELETE", &path, json!({})).await;
    assert_eq!(r.status, 204);
    assert_eq!(viewer.get(COMMANDS).await.json(), json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn texts_of_requests_are_kept_only_when_the_administrator_says_so() {
    let s = server().await;
    let mut owner = s.org("owner").await;
    let mut viewer = s.user(&mut owner, "viewer", "viewer").await;
    let mut anybody = s.client();
    let rated = json!({"kind": "answer", "good": false, "text": "погода у моего дома"});
    let unread = json!({"kind": "unread", "text": "свари кофе"});
    let r = viewer.post(JOURNAL, rated.clone()).await;
    assert_eq!((r.status, r.json()), (200, json!({"kept": false})));
    let r = anybody.post(JOURNAL, unread.clone()).await;
    assert_eq!((r.status, r.json()), (200, json!({"kept": false})));
    assert_eq!(viewer.get(JOURNAL).await.status, 403);
    let j = owner.get(JOURNAL).await.json();
    assert_eq!(j["notes"], json!([]));
    assert_eq!(
        j["counts"],
        json!([{"kind": "answer", "good": 0, "bad": 1, "unread": 0}])
    );
    let on = json!({"journal": true, "skills": {}});
    assert_eq!(owner.json("PUT", RULES, on).await.status, 200);
    assert_eq!(
        anybody.get("/api/v1/assistant/desk").await.json()["journal"],
        true
    );
    for (c, b) in [(&mut viewer, &rated), (&mut anybody, &unread)] {
        let r = c.post(JOURNAL, b.clone()).await;
        assert_eq!(r.json(), json!({"kept": true}));
    }
    let j = owner.get(JOURNAL).await.json();
    let texts: Vec<_> = j["notes"].as_array().unwrap().iter().collect();
    assert_eq!(texts[0]["text"], "свари кофе");
    assert_eq!(texts[1]["text"], "погода у моего дома");
    assert!(texts.iter().all(|t| t.as_object().unwrap().len() == 5));
    // After 30 days they are gone.
    let app = s.handle.app.clone();
    let left = blocking(move || {
        let c = rusqlite::Connection::open(app.config.state_dir.join("maps.db")).unwrap();
        c.execute(
            "UPDATE nano_journal SET time = time - 31 * 86400 WHERE kind = 'unread'",
            [],
        )
        .unwrap();
        app.sweep_journal().unwrap();
        c.query_row("SELECT count(*) FROM nano_journal", [], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap()
    })
    .await;
    assert_eq!(left, 2);
    // Turned off: the texts do not wait for their day.
    let off = json!({"journal": false, "skills": {}});
    owner.json("PUT", RULES, off).await;
    let j = owner.get(JOURNAL).await.json();
    assert_eq!(
        (j["notes"].clone(), j["counts"][0]["bad"].clone()),
        (json!([]), json!(2))
    );
    for bad in [
        json!({"kind": "other", "good": true}),
        json!({"kind": "answer"}),
        json!({"kind": "unread", "good": true}),
    ] {
        assert_eq!(viewer.post(JOURNAL, bad).await.status, 400);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_program_asks_in_words_with_a_key() {
    let s = server().await;
    let mut owner = s.org("owner").await;
    let mut key = s.key(&mut owner, json!({"scopes": ["search"]})).await;
    let mut tiles = s.key(&mut owner, json!({"scopes": ["tiles"]})).await;
    let ask = |t: &str| json!({ "text": t });
    assert_eq!(s.client().post(ASK, ask("x")).await.status, 401);
    let r = tiles.post(ASK, ask("погода в Астане")).await;
    assert_eq!(r.json()["error"]["code"], "scope_missing");
    let r = key.post(ASK, ask("что там?")).await;
    let v = r.json();
    assert_eq!((r.status, &v["understood"]), (200, &json!(false)));
    assert_eq!(v["link"], "/#");
    let r = key.post(ASK, ask("землетрясения рядом с 43.25, 76.95")).await;
    assert_eq!(r.status, 200, "{r:?}");
    for bad in [
        json!({"text": ""}),
        json!({"text": "x", "lang": "de"}),
        json!({"text": "я".repeat(301)}),
    ] {
        assert_eq!(key.post(ASK, bad).await.status, 400);
    }
    let _ = (add, definition, install, forecast_file, now);
}
