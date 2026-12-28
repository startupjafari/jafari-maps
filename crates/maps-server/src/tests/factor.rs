//! The second factor.

use super::*;
use crate::store::now;
use crate::totp::{code_at, unbase32};

struct Factor {
    secret: Vec<u8>,
    recovery: Vec<String>,
}

/// Turns the factor on with the code of the step before, so that the one of
/// now is still good.
async fn enable(c: &mut Client) -> Factor {
    let r = c
        .post("/api/v1/auth/totp/begin", json!({"password": PASSWORD}))
        .await;
    assert_eq!(r.status, 200, "{r:?}");
    let secret = unbase32(r.json()["secret"].as_str().unwrap());
    assert!(
        r.json()["uri"]
            .as_str()
            .unwrap()
            .starts_with("otpauth://totp/")
    );
    let code = code_at(&secret, now() - 30);
    let r = c
        .post("/api/v1/auth/totp/confirm", json!({ "code": code }))
        .await;
    assert_eq!(r.status, 200, "{r:?}");
    let recovery: Vec<String> = serde_json::from_value(r.json()["recovery_codes"].clone()).unwrap();
    assert_eq!(recovery.len(), 10);
    Factor { secret, recovery }
}

async fn login(s: &TestServer, password: &str, totp: Option<&str>) -> (Client, Reply) {
    let mut c = s.client();
    let mut body = json!({"login": "owner", "password": password});
    if let Some(t) = totp {
        body["totp"] = json!(t);
    }
    let r = c.post("/api/v1/auth/login", body).await;
    (c, r)
}

fn refused(r: &Reply, code: &str) {
    assert_eq!((r.status, r.code().as_str()), (401, code));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_code_is_needed_and_works_once() {
    let s = TestServer::new().await;
    let mut c = s.org("owner").await;
    let mut other = s.sign_in("owner").await;
    assert_eq!(c.get("/api/v1/auth/me").await.json()["user"]["totp"], false);
    // Nothing is turned on by asking, by a wrong password or a wrong code.
    let begin = "/api/v1/auth/totp/begin";
    let r = c.post(begin, json!({"password": "wrong"})).await;
    assert_eq!((r.status, r.code().as_str()), (400, "wrong_password"));
    let r = c
        .post("/api/v1/auth/totp/confirm", json!({"code": "123456"}))
        .await;
    assert_eq!(r.status / 100, 4, "{r:?}");
    assert_eq!(
        c.post(begin, json!({"password": PASSWORD})).await.status,
        200
    );
    let r = c
        .post("/api/v1/auth/totp/confirm", json!({"code": "no code"}))
        .await;
    assert_eq!((r.status, r.code().as_str()), (400, "totp_invalid"));
    assert_eq!(login(&s, PASSWORD, None).await.1.status, 200);

    let f = enable(&mut c).await;
    assert_eq!(c.get("/api/v1/auth/me").await.json()["user"]["totp"], true);
    assert_eq!(
        other.get("/api/v1/auth/me").await.status,
        401,
        "other sessions end"
    );
    let r = c.post(begin, json!({"password": PASSWORD})).await;
    assert_eq!((r.status, r.code().as_str()), (409, "totp_enabled"));

    // A wrong password does not tell that there is a factor.
    refused(
        &login(&s, "wrong password", None).await.1,
        "invalid_credentials",
    );
    refused(
        &login(&s, "wrong password", Some("1")).await.1,
        "invalid_credentials",
    );
    refused(&login(&s, PASSWORD, None).await.1, "totp_required");
    refused(&login(&s, PASSWORD, Some("")).await.1, "totp_required");
    refused(
        &login(&s, PASSWORD, Some("garbage")).await.1,
        "totp_invalid",
    );
    // The code that confirmed the factor is used up.
    let old = code_at(&f.secret, now() - 30);
    refused(&login(&s, PASSWORD, Some(&old)).await.1, "totp_invalid");
    let code = code_at(&f.secret, now());
    let (mut mine, r) = login(&s, PASSWORD, Some(&code)).await;
    assert_eq!(r.status, 200, "{r:?}");
    refused(&login(&s, PASSWORD, Some(&code)).await.1, "totp_invalid");

    // Recovery codes, as people type them, once each.
    let typed = f.recovery[0].to_lowercase().replace('-', " ");
    assert_eq!(login(&s, PASSWORD, Some(&typed)).await.1.status, 200);
    refused(
        &login(&s, PASSWORD, Some(&f.recovery[0])).await.1,
        "totp_invalid",
    );

    let off = "/api/v1/auth/totp/disable";
    let r = mine
        .post(off, json!({"password": PASSWORD, "code": f.recovery[0]}))
        .await;
    assert_eq!((r.status, r.code().as_str()), (400, "totp_invalid"));
    let r = mine
        .post(off, json!({"password": "wrong", "code": f.recovery[1]}))
        .await;
    assert_eq!((r.status, r.code().as_str()), (400, "wrong_password"));
    let r = mine
        .post(off, json!({"password": PASSWORD, "code": f.recovery[1]}))
        .await;
    assert_eq!(r.status, 204, "{r:?}");
    assert_eq!(c.get("/api/v1/auth/me").await.status, 401);
    assert_eq!(login(&s, PASSWORD, None).await.1.status, 200);

    let log = mine.get("/api/v1/audit").await;
    let log = String::from_utf8(log.body.to_vec()).unwrap();
    for action in ["totp.enable", "totp.disable", "totp.recovery"] {
        assert!(log.contains(action), "{action}");
    }
    assert!(
        log.contains("\"factor\":\"totp\""),
        "failures of the factor"
    );
    assert!(
        !log.contains(&f.recovery[1]) && !log.contains(&code),
        "{log}"
    );
    // Nothing readable in the database either.
    let mut raw = std::fs::read(s.config.database()).unwrap();
    raw.extend(std::fs::read(s.config.database().with_extension("db-wal")).unwrap_or_default());
    let found = |what: &[u8]| raw.windows(what.len()).any(|w| w == what);
    assert!(!found(&f.secret));
    assert!(!found(f.recovery[2].as_bytes()));
    assert!(!found(f.recovery[2].replace('-', "").as_bytes()));
}

#[tokio::test(flavor = "multi_thread")]
async fn codes_cannot_be_guessed() {
    let s = TestServer::with(|_, c| c.limits.login_failures = 3).await;
    let mut c = s.org("owner").await;
    let f = enable(&mut c).await;
    let mut waited = false;
    for _ in 0..12 {
        let (_, r) = login(&s, PASSWORD, Some("000000")).await;
        if r.status == 429 {
            waited = true;
            break;
        }
        refused(&r, "totp_invalid");
    }
    assert!(waited);
    // The right code does not help whoever has to wait.
    let code = code_at(&f.secret, now());
    assert_eq!(login(&s, PASSWORD, Some(&code)).await.1.status, 429);
    // A session is no way around: it has its own count.
    let mut last = 0;
    for _ in 0..12 {
        let body = json!({"password": PASSWORD, "code": "000000"});
        last = c.post("/api/v1/auth/totp/disable", body).await.status;
        if last == 429 {
            break;
        }
    }
    assert_eq!(last, 429);
}

#[tokio::test(flavor = "multi_thread")]
async fn many_addresses_do_not_help_to_guess() {
    let s = TestServer::with(|_, c| {
        c.limits.login_failures = 3;
        c.trusted_proxies = vec!["127.0.0.1/32".parse().unwrap()];
    })
    .await;
    let mut c = s.org("owner").await;
    enable(&mut c).await;
    let mut refusals = 0;
    for i in 0..20 {
        let mut c = s
            .client()
            .header("x-forwarded-for", &format!("198.51.{i}.7"));
        let body = json!({"login": "owner", "password": PASSWORD, "totp": "000000"});
        let r = c.post("/api/v1/auth/login", body).await;
        refusals += usize::from(r.status == 429);
    }
    assert!(refusals >= 10, "{refusals}");
}

/// Whoever stole the password before the factor was turned on may have signed
/// in many times: those browsers are not known to have the code.
#[tokio::test(flavor = "multi_thread")]
async fn browsers_from_before_the_factor_do_not_help_to_guess() {
    let s = TestServer::with(|_, c| {
        c.limits.login_failures = 3;
        c.trusted_proxies = vec!["127.0.0.1/32".parse().unwrap()];
    })
    .await;
    let mut c = s.org("owner").await;
    let mut thieves = Vec::new();
    for i in 0..12 {
        let t = s.sign_in("owner").await;
        thieves.push(t.header("x-forwarded-for", &format!("198.51.{i}.7")));
    }
    let f = enable(&mut c).await;
    let body = |code: &str| json!({"login": "owner", "password": PASSWORD, "totp": code});
    let mut refusals = 0;
    for t in &mut thieves {
        let r = t.post("/api/v1/auth/login", body("000000")).await;
        refusals += usize::from(r.status == 429);
    }
    assert!(refusals >= 6, "{refusals}");
    // Turning the factor on takes a code, so that browser is known already.
    let r = c.post("/api/v1/auth/login", body(&f.recovery[0])).await;
    assert_eq!(r.status, 200, "{r:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_administrator_resets_the_factor_of_others() {
    let s = TestServer::new().await;
    let mut owner = s.org("owner").await;
    let mut admin = s.user(&mut owner, "admin", "admin").await;
    let mut vera = s.user(&mut owner, "vera", "viewer").await;
    enable(&mut vera).await;
    enable(&mut admin).await;
    enable(&mut owner).await;
    let list = owner.get("/api/v1/users").await.json();
    let id = |login: &str| {
        let l = list.as_array().unwrap();
        let u = l.iter().find(|u| u["login"] == login).unwrap();
        assert_eq!((&u["totp"], &u["origin"]), (&json!(true), &json!("local")));
        format!("/api/v1/users/{}", u["id"].as_str().unwrap())
    };
    let off = || json!({"totp": false});
    assert_eq!(
        admin
            .json("PATCH", &id("vera"), json!({"totp": true}))
            .await
            .status,
        400
    );
    assert_eq!(
        admin.json("PATCH", &id("admin"), off()).await.status,
        403,
        "not one's own"
    );
    assert_eq!(
        admin.json("PATCH", &id("owner"), off()).await.status,
        403,
        "not of an owner"
    );
    let r = admin.json("PATCH", &id("vera"), off()).await;
    assert_eq!((r.status, &r.json()["totp"]), (200, &json!(false)));
    assert_eq!(vera.get("/api/v1/auth/me").await.status, 401);
    s.sign_in("vera").await;
}
