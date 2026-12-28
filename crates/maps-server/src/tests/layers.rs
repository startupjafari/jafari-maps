//! Who sees which layer.

use super::*;

fn ids(list: &Reply) -> Vec<String> {
    let l = list.json();
    let ids = l.as_array().unwrap().iter();
    ids.map(|l| l["name"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_layer_is_hidden_from_those_without_access() {
    let s = TestServer::new().await;
    let mut owner = s.org("owner").await;
    let mut admin = s.user(&mut owner, "admin", "admin").await;
    let mut editor = s.user(&mut owner, "editor", "editor").await;
    let mut other = s.user(&mut owner, "other", "editor").await;
    let mut viewer = s.user(&mut owner, "viewer", "viewer").await;
    let scopes = json!({"scopes": ["layers:read", "layers:write"]});
    let mut writer = s.key(&mut owner, scopes).await;
    let mut reader = s.key(&mut owner, json!({"scopes": ["layers:read"]})).await;
    let me = |c: &Reply| c.json()["user"]["id"].as_str().unwrap().to_owned();
    let editor_id = me(&editor.get("/api/v1/auth/me").await);
    let viewer_id = me(&viewer.get("/api/v1/auth/me").await);

    let make = |name: &str, access: Value| {
        let mut l = point_layer(name);
        if !access.is_null() {
            l["access"] = access;
        }
        l
    };
    let everyone = json!({"role": "viewer", "users": null});
    let r = editor
        .post("/api/v1/layers", make("All", Value::Null))
        .await;
    assert_eq!((r.status, &r.json()["access"]), (201, &everyone), "{r:?}");
    let editors = json!({"role": "editor", "users": null});
    let r = editor
        .post("/api/v1/layers", make("Work", editors.clone()))
        .await;
    assert_eq!((r.status, &r.json()["access"]), (201, &editors), "{r:?}");
    let work = format!("/api/v1/layers/{}", r.json()["id"].as_str().unwrap());
    let own = json!({"role": "viewer", "users": [editor_id, viewer_id]});
    let r = editor.post("/api/v1/layers", make("Named", own)).await;
    assert_eq!(r.status, 201, "{r:?}");
    let named = format!("/api/v1/layers/{}", r.json()["id"].as_str().unwrap());

    for (c, want) in [
        (&mut owner, vec!["All", "Named", "Work"]),
        (&mut admin, vec!["All", "Work"]),
        (&mut editor, vec!["All", "Named", "Work"]),
        (&mut other, vec!["All", "Work"]),
        (&mut viewer, vec!["All", "Named"]),
        (&mut writer, vec!["All", "Work"]),
        (&mut reader, vec!["All"]),
    ] {
        let mut got = ids(&c.get("/api/v1/layers").await);
        got.sort();
        assert_eq!(got, want);
    }
    // Not to be told from a layer that never was.
    let none = "/api/v1/layers/nothing";
    let access = || json!({"access": {"role": "viewer", "users": null}});
    for (c, path) in [
        (&mut other, &named),
        (&mut admin, &named),
        (&mut writer, &named),
    ] {
        for (method, body) in [
            ("GET", Value::Null),
            ("PUT", point_layer("x")),
            ("PATCH", access()),
            ("DELETE", Value::Null),
        ] {
            let send = async |c: &mut Client, path: &str| match &body {
                Value::Null => c.send(method, path, "", vec![]).await,
                b => c.json(method, path, b.clone()).await,
            };
            let (hidden, missing) = (send(c, path).await, send(c, none).await);
            assert_eq!(hidden.status, 404, "{method}");
            assert_eq!(hidden.body, missing.body, "{method}");
        }
    }
    assert_eq!(viewer.get(&work).await.status, 404);
    let body = viewer.get(&named).await;
    assert_eq!(body.status, 200);
    assert!(body.json().get("access").is_none(), "GeoJSON stays GeoJSON");

    // A new body keeps the access; the access changes without the body.
    let r = editor.json("PUT", &work, point_layer("Work 2")).await;
    assert_eq!((r.status, &r.json()["access"]), (200, &editors), "{r:?}");
    let before = editor.get(&work).await.body;
    let r = editor.json("PATCH", &work, access()).await;
    assert_eq!((r.status, &r.json()["access"]), (200, &everyone), "{r:?}");
    assert_eq!(viewer.get(&work).await.body, before);
    let r = editor
        .json("PUT", &work, make("Work 3", editors.clone()))
        .await;
    assert_eq!(r.json()["access"], editors);
    assert_eq!(viewer.get(&work).await.status, 404);

    // Nobody hides a layer from themselves or above their role, and only
    // people of the organization can be named.
    let mut boris = s.org("boris").await;
    let stranger = me(&boris.get("/api/v1/auth/me").await);
    for (c, access) in [
        (&editor, json!({"role": "admin", "users": null})),
        (&editor, json!({"role": "viewer", "users": [viewer_id]})),
        (&editor, json!({"role": "viewer", "users": []})),
        (&writer, json!({"role": "viewer", "users": [editor_id]})),
        (&owner, json!({"role": "viewer", "users": [stranger]})),
        (&owner, json!({"role": "owner", "users": null})),
        (&owner, json!({"role": "nobody", "users": null})),
        (&owner, json!({"users": null})),
    ] {
        let mut c = c.clone();
        let r = c.json("PATCH", &work, json!({ "access": access })).await;
        assert_eq!(
            (r.status, r.code().as_str()),
            (400, "bad_request"),
            "{access}"
        );
        let r = c.post("/api/v1/layers", make("Bad", access.clone())).await;
        assert_eq!(r.status, 400, "{access}");
    }
    assert_eq!(viewer.json("PATCH", &named, access()).await.status, 403);

    let log = owner.get("/api/v1/audit").await.json();
    let l = log.as_array().unwrap();
    assert!(l.iter().any(|e| e["action"] == "layer.access"));
    // Somebody who was removed leaves the lists without breaking them.
    let path = format!("/api/v1/users/{viewer_id}");
    assert_eq!(owner.delete(&path).await.status, 204);
    assert_eq!(editor.get(&named).await.status, 200);
}
