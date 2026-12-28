//! Signing in, roles, isolation, CSRF, keys, limits.

use super::*;
use crate::auth::Access;
use crate::routes::routes;
use crate::store::{Role, Scope};
use std::time::Instant;

#[tokio::test(flavor = "multi_thread")]
async fn first_start_needs_the_console_token_once() {
    let s = TestServer::new().await;
    let mut c = s.client();
    let status = c.get("/api/v1/auth/status").await.json();
    assert_eq!(status["setup_required"], true);
    let token = s.handle.setup_token().unwrap().to_owned();
    let body = |token: &str| {
        json!({"token": token, "organization": "ТОО", "login": "Owner", "name": "Имя",
               "password": PASSWORD})
    };
    let r = c.post("/api/v1/auth/setup", body("wrong")).await;
    assert_eq!((r.status, r.code().as_str()), (401, "invalid_setup_token"));
    let mut weak = body(&token);
    weak["password"] = json!("short");
    let r = c.post("/api/v1/auth/setup", weak).await;
    assert_eq!((r.status, r.code().as_str()), (400, "invalid_password"));

    let r = c.post("/api/v1/auth/setup", body(&token)).await;
    assert_eq!(r.status, 201, "{r:?}");
    assert_eq!(r.json()["user"]["role"], "owner");
    let cookie = r.headers.get("set-cookie").unwrap().to_str().unwrap();
    assert!(cookie.contains("HttpOnly; SameSite=Strict"), "{cookie}");
    let me = c.get("/api/v1/auth/me").await.json();
    assert_eq!(me["user"]["login"], "owner");
    assert_eq!(me["organization"]["name"], "ТОО");

    let r = s.client().post("/api/v1/auth/setup", body(&token)).await;
    assert_eq!((r.status, r.code().as_str()), (409, "already_configured"));

    assert_eq!(
        c.clone()
            .post("/api/v1/auth/logout", json!({}))
            .await
            .status,
        204
    );
    // The cookie is still here, the session is not.
    assert_eq!(c.get("/api/v1/auth/me").await.status, 401);
}

/// Every route against every kind of caller, from the table itself: a new
/// route is covered without touching this test.
#[tokio::test(flavor = "multi_thread")]
async fn every_route_enforces_its_access() {
    let s = TestServer::with(|_, c| {
        c.public_access = false;
        c.manage_data = true;
    })
    .await;
    let mut owner = s.org("owner").await;
    let mut callers = vec![(None, None, s.client())];
    for role in ["viewer", "editor", "admin"] {
        let role_value = Role::ALL.into_iter().find(|r| r.name() == role);
        callers.push((role_value, None, s.user(&mut owner, role, role).await));
    }
    callers.push((Some(Role::Owner), None, owner.clone()));
    for scope in [
        "tiles",
        "search",
        "routing",
        "layers:read",
        "layers:write",
        "tracks:read",
        "tracks:write",
    ] {
        // Every route is asked at once; the limits have tests of their own.
        let key = json!({ "scopes": [scope], "rate_per_min": 6000 });
        let k = s.key(&mut owner, key).await;
        let scope: Scope = serde_json::from_value(json!(scope)).unwrap();
        callers.push((None, Some(scope), k));
    }
    let mut checked = 0;
    for r in routes() {
        let path = r
            .path
            .replace("{dataset}", "none")
            .replace("{version}", "1")
            .replace("{z}/{x}/{y}", "0/0/0")
            .replace("{id}", "nothing")
            .replace("{file}", "nothing.jmp")
            .replace("{order}", "pause")
            .replace("{fingerprint}", "nothing")
            .replace("{object}", "nothing")
            .replace("{device}", "nothing");
        for (role, scope, client) in &callers {
            let allowed = match r.access {
                Access::Open => true,
                Access::Map { scope: want, .. } => {
                    role.is_some() || scope.is_some_and(|s| want.is_none_or(|w| w == s))
                }
                Access::User(want) => role.is_some_and(|r| r >= want),
                Access::Data { role: want, .. } => role.is_some_and(|r| r >= want),
                Access::Org {
                    role: want,
                    scope: w,
                } => role.is_some_and(|r| r >= want) || *scope == Some(w),
            };
            let mut c = client.clone();
            if r.path.ends_with("/logout")
                && let Some(role) = role
            {
                c = s.sign_in(role.name()).await;
            }
            let reply = if r.method == "GET" {
                c.get(&path).await
            } else {
                c.json(r.method.as_str(), &path, json!({})).await
            };
            let denied = matches!(reply.status, 401 | 403);
            assert_eq!(
                denied, !allowed,
                "{} {} as {role:?}/{scope:?}: {reply:?}",
                r.method, r.path
            );
            assert_ne!(reply.status, 500, "{} {}", r.method, r.path);
            checked += 1;
        }
    }
    assert_eq!(checked, routes().len() * callers.len());
}

#[tokio::test(flavor = "multi_thread")]
async fn organizations_do_not_see_each_other() {
    let s = TestServer::new().await;
    let mut a = s.org("anna").await;
    let mut b = s.org("boris").await;
    let place = json!({"name": "Дом", "position": [76.9, 43.2], "color": "red"});
    let place = a.post("/api/v1/places", place).await;
    assert_eq!(place.status, 201);
    let id = |r: &Reply| r.json()["id"].as_str().unwrap().to_owned();
    let layer = a.post("/api/v1/layers", point_layer("Depots")).await;
    assert_eq!(layer.status, 201, "{layer:?}");
    let user = json!({"login": "vera", "name": "V", "role": "viewer", "password": PASSWORD});
    let user = a.post("/api/v1/users", user).await;
    let key = json!({"name": "k", "scopes": ["layers:read", "layers:write"]});
    let key = a.post("/api/v1/keys", key).await;
    let mut a_key = s.client().bearer(key.json()["key"].as_str().unwrap());
    let mut b_key = s
        .key(&mut b, json!({"scopes": ["layers:read", "layers:write"]}))
        .await;

    let place = format!("/api/v1/places/{}", id(&place));
    let layer = format!("/api/v1/layers/{}", id(&layer));
    let user = format!("/api/v1/users/{}", id(&user));
    let key = format!("/api/v1/keys/{}", id(&key));
    for c in [&mut b, &mut b_key] {
        for (method, path, body) in [
            ("GET", &layer, Value::Null),
            ("PUT", &layer, point_layer("Mine now")),
            ("DELETE", &layer, Value::Null),
        ] {
            let r = match body {
                Value::Null => c.send(method, path, "", vec![]).await,
                body => c.json(method, path, body).await,
            };
            assert_eq!(
                (r.status, r.code().as_str()),
                (404, "not_found"),
                "{method} {path}"
            );
        }
        assert_eq!(c.get("/api/v1/layers").await.json(), json!([]));
    }
    for (method, path, body) in [
        ("PATCH", &place, json!({"name": "x"})),
        ("DELETE", &place, json!({})),
        ("PATCH", &user, json!({"password": "a new password!!"})),
        ("PATCH", &user, json!({"name": "x"})),
        ("DELETE", &user, json!({})),
        ("DELETE", &key, json!({})),
    ] {
        let r = b.json(method, path, body).await;
        assert_eq!(
            (r.status, r.code().as_str()),
            (404, "not_found"),
            "{method} {path}"
        );
    }
    assert_eq!(b.get("/api/v1/places").await.json(), json!([]));
    assert_eq!(
        b.get("/api/v1/users")
            .await
            .json()
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        b.get("/api/v1/keys").await.json().as_array().unwrap().len(),
        1
    );
    let log = b.get("/api/v1/audit?limit=500").await;
    let text = String::from_utf8_lossy(&log.body).into_owned();
    for foreign in [&place, &layer, &user, &key] {
        assert!(!text.contains(foreign.rsplit('/').next().unwrap()));
    }
    assert!(!text.contains("anna"));

    // Nothing of A changed, and A still can do it all.
    assert_eq!(a.get("/api/v1/places").await.json()[0]["name"], "Дом");
    assert_eq!(a_key.get(&layer).await.json()["name"], "Depots");
    assert_eq!(
        a.get("/api/v1/users")
            .await
            .json()
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // Places are personal within an organization too.
    let mut vera = s.sign_in("vera").await;
    assert_eq!(vera.get("/api/v1/places").await.json(), json!([]));
    assert_eq!(vera.delete(&place).await.status, 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn other_sites_cannot_use_a_session() {
    let s = TestServer::new().await;
    let c = s.org("owner").await;
    let place = json!({"name": "x", "position": [1, 2]});
    for origin in [None, Some("https://evil.example"), Some("null")] {
        let r = c
            .clone()
            .origin(origin)
            .post("/api/v1/places", place.clone())
            .await;
        assert_eq!((r.status, r.code().as_str()), (403, "csrf"), "{origin:?}");
    }
    let r = c
        .clone()
        .origin(None)
        .header("sec-fetch-site", "same-site")
        .post("/api/v1/places", place.clone())
        .await;
    assert_eq!(r.code(), "csrf");
    // Login CSRF: signing a visitor in to an account of the attacker.
    let r = s
        .client()
        .origin(Some("https://evil.example"))
        .post(
            "/api/v1/auth/login",
            json!({"login": "owner", "password": PASSWORD}),
        )
        .await;
    assert_eq!(r.code(), "csrf");
    assert_eq!(c.clone().post("/api/v1/places", place).await.status, 201);
    // Other origins get no CORS headers for cookie requests.
    let r = c
        .clone()
        .header("origin", "https://evil.example")
        .get("/api/v1/places")
        .await;
    assert!(r.headers.get("access-control-allow-origin").is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn sign_in_reveals_nothing_and_cannot_lock_others_out() {
    let s = TestServer::with(|_, c| {
        c.trusted_proxies = vec!["127.0.0.0/8".parse().unwrap()];
        c.limits.login_failures = 100;
    })
    .await;
    s.org("owner").await;
    async fn attempt(s: &TestServer, login: &str) -> (Reply, Duration) {
        let mut c = s.client();
        let t = Instant::now();
        let r = c
            .post(
                "/api/v1/auth/login",
                json!({"login": login, "password": "wrong password"}),
            )
            .await;
        (r, t.elapsed())
    }
    let (mut known, mut unknown) = (Duration::MAX, Duration::MAX);
    for _ in 0..8 {
        let (a, t) = attempt(&s, "owner").await;
        known = known.min(t);
        let (b, t) = attempt(&s, "nobody").await;
        unknown = unknown.min(t);
        assert_eq!((a.status, &a.body), (401, &b.body));
    }
    let ratio = known.as_secs_f64() / unknown.as_secs_f64();
    assert!((0.5..2.0).contains(&ratio), "{known:?} and {unknown:?}");
    s.handle.shutdown().await;

    let s = TestServer::with(|_, c| {
        c.trusted_proxies = vec!["127.0.0.0/8".parse().unwrap()];
        c.limits.login_failures = 3;
    })
    .await;
    let home = "198.51.100.7";
    s.org("owner").await;
    let login = |p: &str| json!({"login": "owner", "password": p});
    let mut victim = s.client().header("x-forwarded-for", home);
    assert_eq!(
        victim
            .post("/api/v1/auth/login", login(PASSWORD))
            .await
            .status,
        200
    );
    // The guesser shares the address of the victim: the worst case.
    let mut guesser = s.client().header("x-forwarded-for", home);
    let mut limited = 0;
    for _ in 0..6 {
        let r = guesser
            .post("/api/v1/auth/login", login("wrong password"))
            .await;
        if r.status == 429 {
            assert!(r.header("retry-after").parse::<u64>().unwrap() >= 1);
            limited += 1;
        }
    }
    assert!(limited >= 3, "{limited}");
    // Even the right password does not help the guesser's browser now…
    assert_eq!(
        guesser
            .post("/api/v1/auth/login", login(PASSWORD))
            .await
            .status,
        429
    );
    // …while the victim gets in from the known browser and from elsewhere.
    victim.cookies.retain(|c| c.0 == "jmaps_device");
    assert_eq!(
        victim
            .post("/api/v1/auth/login", login(PASSWORD))
            .await
            .status,
        200
    );
    let mut elsewhere = s.client().header("x-forwarded-for", "198.51.100.8");
    assert_eq!(
        elsewhere
            .post("/api/v1/auth/login", login(PASSWORD))
            .await
            .status,
        200
    );
    // A made-up device cookie is worth nothing.
    guesser.cookies = vec![("jmaps_device".into(), "ab".repeat(48))];
    assert_eq!(
        guesser
            .post("/api/v1/auth/login", login(PASSWORD))
            .await
            .status,
        429
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn role_rules_and_session_ends() {
    let s = TestServer::new().await;
    let mut owner = s.org("owner").await;
    let mut admin = s.user(&mut owner, "admin", "admin").await;
    let mut viewer = s.user(&mut owner, "viewer", "viewer").await;
    let ids: Vec<(String, String)> = owner
        .get("/api/v1/users")
        .await
        .json()
        .as_array()
        .unwrap()
        .iter()
        .map(|u| {
            (
                u["login"].as_str().unwrap().into(),
                u["id"].as_str().unwrap().into(),
            )
        })
        .collect();
    let path = |login: &str| {
        let id = &ids.iter().find(|i| i.0 == login).unwrap().1;
        format!("/api/v1/users/{id}")
    };
    let new = |role: &str| json!({"login": "x1", "name": "x", "role": role, "password": PASSWORD});
    for role in ["owner", "admin"] {
        assert_eq!(admin.post("/api/v1/users", new(role)).await.status, 403);
        let r = admin
            .json("PATCH", &path("viewer"), json!({ "role": role }))
            .await;
        assert_eq!(r.status, 403, "an admin must not promote to {role}");
    }
    // The own password has its own way, whatever the role.
    for (p, status) in [(path("owner"), 403), (path("admin"), 409)] {
        let r = admin
            .json("PATCH", &p, json!({"password": "another password"}))
            .await;
        assert_eq!(r.status, status);
        assert_eq!(admin.delete(&p).await.status, 403);
    }
    for (method, body) in [
        ("PATCH", json!({"role": "viewer"})),
        ("PATCH", json!({"disabled": true})),
        ("DELETE", json!({})),
    ] {
        let r = owner.json(method, &path("owner"), body).await;
        assert_eq!((r.status, r.code().as_str()), (409, "last_owner"));
    }
    assert_eq!(
        owner
            .post("/api/v1/users", {
                let mut n = new("viewer");
                n["login"] = json!("ADMIN");
                n
            })
            .await
            .code(),
        "login_taken"
    );

    // Disabling ends the session at once although it was just cached.
    assert_eq!(viewer.get("/api/v1/auth/me").await.status, 200);
    let r = admin
        .json("PATCH", &path("viewer"), json!({"disabled": true}))
        .await;
    assert_eq!(r.json()["disabled"], true);
    assert_eq!(viewer.get("/api/v1/auth/me").await.status, 401);
    let r = viewer
        .post(
            "/api/v1/auth/login",
            json!({"login": "viewer", "password": PASSWORD}),
        )
        .await;
    assert_eq!(r.code(), "invalid_credentials");

    // Changing the own password keeps this session and ends the others.
    let mut other = s.sign_in("admin").await;
    let r = admin
        .post(
            "/api/v1/auth/password",
            json!({"current": "nope nope nope", "new": "a new password!!"}),
        )
        .await;
    assert_eq!(r.code(), "wrong_password");
    let r = admin
        .post(
            "/api/v1/auth/password",
            json!({"current": PASSWORD, "new": "a new password!!"}),
        )
        .await;
    assert_eq!(r.status, 204, "{r:?}");
    assert_eq!(admin.get("/api/v1/auth/me").await.status, 200);
    assert_eq!(other.get("/api/v1/auth/me").await.status, 401);

    let log = owner.get("/api/v1/audit?limit=500").await.json();
    let actions: Vec<&str> = log
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["action"].as_str().unwrap())
        .collect();
    for a in [
        "org.create",
        "login",
        "login.failure",
        "user.create",
        "user.update",
        "password.change",
    ] {
        assert!(actions.contains(&a), "{a} is missing in {actions:?}");
    }
    // Pages do not overlap.
    let first = owner.get("/api/v1/audit?limit=2").await.json();
    let next = owner
        .get(&format!("/api/v1/audit?limit=2&before={}", first[1]["id"]))
        .await
        .json();
    assert!(next[0]["id"].as_i64() < first[1]["id"].as_i64());
}

#[tokio::test(flavor = "multi_thread")]
async fn api_keys_are_limited_in_every_way() {
    let s = TestServer::with(|_, c| c.public_access = false).await;
    let mut owner = s.org("owner").await;
    let list = "/api/v1/datasets";

    let mut server = s.key(&mut owner, json!({})).await;
    assert_eq!(server.get(list).await.status, 200);
    let r = server.get("/api/v1/search?q=x").await;
    assert_eq!((r.status, r.code().as_str()), (403, "scope_missing"));
    let r = server
        .clone()
        .header("origin", "https://a.kz")
        .get(list)
        .await;
    assert_eq!((r.status, r.code().as_str()), (403, "origin_not_allowed"));

    let mut site = s
        .key(&mut owner, json!({"allowed_origins": ["https://A.kz/"]}))
        .await;
    assert_eq!(site.get(list).await.code(), "origin_not_allowed");
    let r = site
        .clone()
        .header("origin", "https://a.kz")
        .get(list)
        .await;
    assert_eq!(r.status, 200);
    assert_eq!(r.header("access-control-allow-origin"), "https://a.kz");
    assert!(r.headers.get_all("vary").iter().any(|v| v == "Origin"));
    assert!(r.headers.get("access-control-allow-credentials").is_none());
    let r = site
        .clone()
        .header("origin", "https://b.kz")
        .get(list)
        .await;
    assert_eq!(r.status, 403);
    assert!(r.headers.get("access-control-allow-origin").is_none());

    // The preflight carries no key.
    let preflight = |origin: &str| {
        let mut c = s
            .client()
            .header("origin", origin)
            .header("access-control-request-method", "GET")
            .header("access-control-request-headers", "authorization")
            .origin(None);
        async move { c.send("OPTIONS", list, "", vec![]).await }
    };
    let r = preflight("https://a.kz").await;
    assert_eq!(r.status, 204);
    assert_eq!(r.header("access-control-allow-origin"), "https://a.kz");
    assert!(
        r.header("access-control-allow-headers")
            .contains("authorization")
    );
    let r = preflight("https://b.kz").await;
    assert!(r.headers.get("access-control-allow-origin").is_none());

    // 12 per minute allow a burst of 2.
    let mut slow = s.key(&mut owner, json!({"rate_per_min": 12})).await;
    assert_eq!(slow.get(list).await.status, 200);
    assert_eq!(slow.get(list).await.status, 200);
    let r = slow.get(list).await;
    assert_eq!((r.status, r.code().as_str()), (429, "rate_limited"));
    assert!(r.header("retry-after").parse::<u64>().unwrap() <= 5);
    assert_eq!(
        server.get(list).await.status,
        200,
        "other keys are not affected"
    );

    let soon = jiff::Timestamp::now() + Duration::from_secs(2);
    let mut brief = s
        .key(&mut owner, json!({"expires_at": soon.to_string()}))
        .await;
    assert_eq!(brief.get(list).await.status, 200);
    tokio::time::sleep(Duration::from_millis(2100)).await;
    assert_eq!(brief.get(list).await.status, 401);

    let keys = owner.get("/api/v1/keys").await;
    assert!(!String::from_utf8_lossy(&keys.body).contains("\"key\""));
    let id = keys.json()[0]["id"].as_str().unwrap().to_owned();
    assert_eq!(
        owner.delete(&format!("/api/v1/keys/{id}")).await.status,
        204
    );
    assert_eq!(server.get(list).await.status, 401, "deleting works at once");
    for bad in [
        json!({"scopes": []}),
        json!({"scopes": ["admin"]}),
        json!({"rate_per_min": 0}),
        json!({"allowed_origins": ["a.kz"]}),
        json!({"allowed_origins": ["https://a.kz/path"]}),
        json!({"expires_at": "2020-01-01T00:00:00Z"}),
        json!({"unknown": 1}),
    ] {
        let mut body = json!({"name": "x", "scopes": ["tiles"]});
        for (k, v) in bad.as_object().unwrap() {
            body[k] = v.clone();
        }
        assert_eq!(owner.post("/api/v1/keys", body).await.status, 400, "{bad}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn addresses_are_limited_separately() {
    let s = TestServer::with(|_, c| {
        c.trusted_proxies = vec!["127.0.0.0/8".parse().unwrap()];
        c.limits.ip_per_min = 30; // a burst of 5
        c.limits.ip_heavy_per_min = 12; // a burst of 2
    })
    .await;
    let mut a = s.client().header("x-forwarded-for", "2001:db8::1");
    let mut codes = Vec::new();
    for _ in 0..3 {
        codes.push(a.get("/api/v1/search?q=x").await.status);
    }
    assert_eq!(codes, [404, 404, 429]);
    assert_eq!(a.get("/api/v1/datasets").await.status, 200);
    assert_eq!(a.get("/api/v1/datasets").await.status, 200);
    // The same /64 is the same client, another network is not.
    let mut neighbour = s.client().header("x-forwarded-for", "2001:db8::ffff");
    assert_eq!(neighbour.get("/api/v1/datasets").await.status, 429);
    let mut other = s.client().header("x-forwarded-for", "2001:db8:1::1");
    assert_eq!(other.get("/api/v1/datasets").await.status, 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_cookie_of_an_ended_session_does_not_stop_the_map() {
    let s = TestServer::new().await;
    let mut old = s.client().header("cookie", "jmaps_session=ended");
    for _ in 0..200 {
        assert_eq!(old.get("/api/v1/datasets").await.status, 200);
    }
    // Different tokens are still counted: each costs a read of the database.
    let mut codes = Vec::new();
    for i in 0..30 {
        let cookie = format!("jmaps_session=guess{i}");
        let mut c = s.client().header("cookie", &cookie);
        codes.push(c.get("/api/v1/datasets").await.status);
    }
    assert_eq!((codes[0], codes[29]), (200, 429));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_map_full_of_tiles_does_not_stop_the_search() {
    let s = TestServer::with(|_, c| {
        (c.limits.ip_tiles_per_min, c.limits.user_tiles_per_min) = (12, 12); // a burst of 2
    })
    .await;
    let tile = "/api/v1/tiles/none/1/0/0/0";
    for mut c in [s.client(), s.org("owner").await] {
        let mut codes = Vec::new();
        for _ in 0..3 {
            codes.push(c.get(tile).await.status);
        }
        assert_eq!(codes, [404, 404, 429]);
        // The search has a limit of its own, and so has everything else.
        assert_eq!(c.get("/api/v1/search?q=x").await.status, 404);
        assert_eq!(c.get("/api/v1/datasets").await.status, 200);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn own_password_and_factor_are_not_changed_as_an_administrator() {
    let s = TestServer::new().await;
    let mut owner = s.org("owner").await;
    let mut admin = s.user(&mut owner, "admin", "admin").await;
    let mut deputy = s.user(&mut owner, "deputy", "owner").await;
    for (c, login) in [(&mut owner, "owner"), (&mut admin, "admin")] {
        let me = c.get("/api/v1/auth/me").await.json();
        let path = format!("/api/v1/users/{}", me["user"]["id"].as_str().unwrap());
        // Beside other fields too, and then nothing of it happens.
        for body in [
            json!({"password": "another password"}),
            json!({"password": "another password", "name": "New name"}),
        ] {
            let r = c.json("PATCH", &path, body).await;
            assert_eq!((r.status, r.code().as_str()), (409, "use_password_change"));
        }
        let r = c.json("PATCH", &path, json!({"totp": false})).await;
        assert_eq!((r.status, r.code().as_str()), (403, "forbidden"));
        assert_eq!(c.get("/api/v1/auth/me").await.json(), me);
        s.sign_in(login).await;
        let body = json!({"current": "wrong", "new": "another password"});
        let r = c.post("/api/v1/auth/password", body).await;
        assert_eq!(r.code(), "wrong_password");
        let body = json!({"current": PASSWORD, "new": "another password"});
        assert_eq!(c.post("/api/v1/auth/password", body).await.status, 204);
    }
    // Others are still helped by those who manage them.
    let me = admin.get("/api/v1/auth/me").await.json();
    let path = format!("/api/v1/users/{}", me["user"]["id"].as_str().unwrap());
    let body = json!({"password": PASSWORD, "totp": false});
    assert_eq!(deputy.json("PATCH", &path, body).await.status, 200);
    s.sign_in("admin").await;
}

/// The password was changed while a sign-in with the old one was being
/// checked: the change closes sessions, and this one must not come after it.
#[tokio::test(flavor = "multi_thread")]
async fn a_replaced_password_opens_no_session() {
    let s = TestServer::new().await;
    s.org("owner").await;
    let store = &s.handle.app.store;
    let (account, old) = store.account_by_login("owner").unwrap().unwrap();
    let (org, user) = (account.org.id, account.user.id);
    let event = || crate::store::AuditEvent::system("test");
    let open = |password: &str, token: u8| {
        let proof = crate::store::Proof {
            password: Some(password.to_owned()),
            factor: false,
        };
        store.session_create(&[token; 32], &user, &proof, crate::store::now(), event())
    };
    open(&old, 1).unwrap();
    let new = crate::crypto::hash_password("another good password").unwrap();
    store
        .password_change(&org, &user, &new, &[1; 32], event())
        .unwrap();
    assert!(open(&old, 2).is_err());
    open(&new, 3).unwrap();
}
