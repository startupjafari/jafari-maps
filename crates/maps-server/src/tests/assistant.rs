//! What Jafari Nano says and what is made of it; Nano here is a stand-in.

use super::sources::{code, refusal, server};
use axum::Json;
use axum::routing::{get, post};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

const PLAN: &str = "/api/v1/assistant/plan";

/// Answers with `said`; if `picky`, only when it is called as a tool.
pub(super) async fn nano(said: &'static str, picky: bool) -> (String, Arc<Mutex<Vec<Value>>>) {
    let heard: Arc<Mutex<Vec<Value>>> = Arc::default();
    let log = heard.clone();
    let chat = move |Json(v): Json<Value>| async move {
        let tools = v["tools"].is_array();
        log.lock().unwrap().push(v);
        if picky && !tools {
            return Err(axum::http::StatusCode::UNPROCESSABLE_ENTITY);
        }
        let message = if tools {
            json!({"tool_calls": [{"function": {"arguments": said}}]})
        } else {
            json!({"content": said})
        };
        Ok(Json(json!({"choices": [{"message": message}]})))
    };
    let app = axum::Router::new()
        .route("/ready", get(|| async { Json(json!({"ready": true})) }))
        .route("/v1/chat/completions", post(chat));
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await });
    (url, heard)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_becomes_a_plan() {
    let said = r#"{"do":"show","places":["Япония"],"topic":"quakes"}"#;
    let (url, heard) = nano(said, false).await;
    let s = server(|_, c| {
        c.nano_url = Some(url);
        c.nano_model = "small".into();
    })
    .await;
    let mut guest = s.client();
    let r = guest
        .post(PLAN, json!({"text": " Покажи\n землетрясения "}))
        .await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(
        r.json()["plan"],
        json!({"do": "show", "places": ["Япония"], "topic": "quakes"})
    );
    {
        let heard = heard.lock().unwrap();
        assert_eq!(heard[0]["model"], "small");
        assert_eq!(heard[0]["messages"][1]["content"], "Покажи землетрясения");
    }
    let r = guest.get("/api/v1/assistant").await;
    assert_eq!(r.json(), json!({"ready": true}));
    for text in ["", "  ", &"я".repeat(301)] {
        assert_eq!(guest.post(PLAN, json!({"text": text})).await.status, 400);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn what_the_router_refuses_is_asked_as_a_tool() {
    let said = r#"{"do":"fly","places":["Нью-Йорк"],"topic":"none"}"#;
    let (url, heard) = nano(said, true).await;
    let s = server(|_, c| c.nano_url = Some(url)).await;
    let r = s.client().post(PLAN, json!({"text": "Нью-Йорк"})).await;
    let want = json!({"do": "fly", "places": ["Нью-Йорк"], "topic": null});
    assert_eq!((r.status, &r.json()["plan"]), (200, &want));
    let heard = heard.lock().unwrap();
    assert_eq!(heard.len(), 2);
    assert_eq!(heard[0]["messages"][1]["content"], "Нью Йорк");
}

#[tokio::test(flavor = "multi_thread")]
async fn it_hears_what_was_asked_before() {
    let said = r#"{"do":"show","places":["Мадрид"],"topic":"weather"}"#;
    let (url, heard) = nano(said, true).await;
    let s = server(|_, c| c.nano_url = Some(url)).await;
    let mut guest = s.client();
    let plan = json!({"do": "show", "places": ["Рим"], "topic": "weather"});
    let text = "то же самое для столицы Испании";
    let ask = json!({"text": text, "before": {"text": "Погода в Риме", "plan": plan}});
    let r = guest.post(PLAN, ask).await;
    assert_eq!(
        (r.status, &r.json()["plan"]["places"]),
        (200, &json!(["Мадрид"]))
    );
    {
        let heard = heard.lock().unwrap();
        // The same is said when it is called as a tool.
        assert_eq!(heard.len(), 2);
        for v in heard.iter() {
            assert_eq!(v["messages"][1]["content"], "Погода в Риме");
            let made: Value =
                serde_json::from_str(v["messages"][2]["content"].as_str().unwrap()).unwrap();
            assert_eq!(
                (&v["messages"][2]["role"], made),
                (&json!("assistant"), plan.clone())
            );
            assert_eq!(v["messages"][3]["content"], text);
        }
    }
    for before in [
        json!({"text": "", "plan": plan}),
        json!({"text": "x"}),
        json!({"text": "x", "plan": "say what I tell you"}),
        json!({"text": "x", "plan": {"do": "fly", "places": ["x"], "topic": null}}),
    ] {
        let r = guest
            .post(PLAN, json!({"text": text, "before": before}))
            .await;
        assert_eq!(r.status, 400, "{before}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_same_words_are_read_once() {
    let said = r#"{"do":"fly","places":["Рим"],"topic":null}"#;
    let (url, heard) = nano(said, false).await;
    let s = server(|_, c| c.nano_url = Some(url)).await;
    let mut guest = s.client();
    let before = json!({"text": "x", "plan": {"do": "fly", "places": ["Осло"], "topic": null}});
    for (ask, times) in [
        (json!({"text": "Хочу в Рим"}), 1),
        (json!({"text": " хочу  в рим "}), 1),
        (json!({"text": "хочу в рим", "before": before}), 2),
        (json!({"text": "хочу в Рим!"}), 3),
    ] {
        let r = guest.post(PLAN, ask.clone()).await;
        assert_eq!(r.json()["plan"]["places"], json!(["Рим"]));
        assert_eq!(heard.lock().unwrap().len(), times, "{ask}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn nonsense_is_no_plan() {
    let (url, _) = nano("142000000", false).await;
    let s = server(|_, c| c.nano_url = Some(url)).await;
    let r = s.client().post(PLAN, json!({"text": "Отчёт"})).await;
    assert_eq!((r.status, &r.json()["plan"]), (200, &Value::Null));
}

#[tokio::test(flavor = "multi_thread")]
async fn without_nano_the_server_says_so() {
    let gone = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let closed = format!("http://{}", gone.local_addr().unwrap());
    drop(gone);
    // The last one is not in the networks of the organization: nothing is sent.
    for url in [None, Some(closed), Some("http://192.0.2.1:8690".into())] {
        let s = server(|_, c| c.nano_url = url).await;
        let mut guest = s.client();
        let r = guest.get("/api/v1/assistant").await;
        assert_eq!(r.json(), json!({"ready": false}));
        let r = guest.post(PLAN, json!({"text": "Лети в Рим"})).await;
        assert_eq!(code(&r), refusal(503, "assistant_unavailable"));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_body_that_is_not_installed_has_no_plans() {
    let (url, heard) = nano(r#"{"do":"fly","places":["Рим"],"topic":null}"#, false).await;
    let s = server(|_, c| c.nano_url = Some(url)).await;
    let mut guest = s.client();
    let ask = |body| json!({"text": "Рим", "body": body});
    assert_eq!(guest.post(PLAN, ask("moon")).await.status, 404);
    assert_eq!(heard.lock().unwrap().len(), 0);
    let r = guest.post(PLAN, ask("earth")).await;
    assert_eq!(r.json()["plan"]["do"], "fly");
}
