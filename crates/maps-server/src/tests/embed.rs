//! The map on other sites: nobody by default, then only those named.

use super::*;

const SITES: &str = "/api/v1/embed";

async fn server() -> TestServer {
    TestServer::with(|dir, c| {
        let web = dir.join("web");
        std::fs::create_dir_all(&web).unwrap();
        std::fs::write(web.join("index.html"), "<!doctype html>app").unwrap();
        c.web_dir = Some(web);
    })
    .await
}

fn ancestors(r: &Reply) -> String {
    let csp = r.header("content-security-policy");
    csp.split_once("frame-ancestors ").unwrap().1.to_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn only_named_sites_may_frame_and_only_the_one_page() {
    let s = server().await;
    let mut c = s.client();
    let r = c.get("/embed").await;
    assert_eq!(r.status, 200);
    assert_eq!(ancestors(&r), "'none'", "forbidden until it is allowed");
    assert_eq!(r.header("x-frame-options"), "DENY");

    let mut owner = s.org("owner").await;
    assert_eq!(owner.get(SITES).await.json(), json!({"sites": []}));
    let two =
        json!({"sites": ["https://Example.kz/", "http://localhost:8080", "https://example.kz"]});
    let r = owner.json("PUT", SITES, two).await;
    assert_eq!(r.status, 200, "{r:?}");
    let want = json!({"sites": ["http://localhost:8080", "https://example.kz"]});
    assert_eq!(r.json(), want);
    assert_eq!(owner.get(SITES).await.json(), want);

    let r = c.get("/embed").await;
    assert_eq!(ancestors(&r), "http://localhost:8080 https://example.kz");
    assert!(r.header("x-frame-options").is_empty());
    assert!(
        r.header("content-security-policy")
            .starts_with("default-src 'self'; script-src 'self' 'wasm-unsafe-eval';"),
        "the rest of the policy stays"
    );
    for other in ["/", "/index.html", "/embed/x", "/api/v1/status"] {
        let r = c.get(other).await;
        assert_eq!(ancestors(&r), "'none'", "{other}");
        assert_eq!(r.header("x-frame-options"), "DENY", "{other}");
    }

    let r = owner.json("PUT", SITES, json!({"sites": []})).await;
    assert_eq!(r.status, 200);
    assert_eq!(ancestors(&c.get("/embed").await), "'none'", "taken back");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_list_is_of_administrators_and_cannot_smuggle_a_policy() {
    let s = server().await;
    let mut owner = s.org("owner").await;
    let mut editor = s.user(&mut owner, "editor", "editor").await;
    for bad in [
        "https://a.kz; script-src *",
        "https://a.kz https://b.kz",
        "*",
        "https://*",
        "https://*.a.kz",
        "javascript:alert(1)",
        "https://a.kz/path",
        "'self'",
        "",
    ] {
        let r = owner.json("PUT", SITES, json!({"sites": [bad]})).await;
        assert_eq!(r.status, 400, "{bad}");
    }
    let many: Vec<_> = (0..51).map(|i| format!("https://s{i}.kz")).collect();
    let r = owner.json("PUT", SITES, json!({ "sites": many })).await;
    assert_eq!(r.status, 400);
    assert_eq!(editor.get(SITES).await.status, 403);
    let one = json!({"sites": ["https://a.kz"]});
    assert_eq!(editor.json("PUT", SITES, one).await.status, 403);
    assert_eq!(s.client().get(SITES).await.status, 401);
    assert_eq!(ancestors(&s.client().get("/embed").await), "'none'");
}
