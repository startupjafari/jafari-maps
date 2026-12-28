//! Requests by voice and answers aloud; the programs here are stand-ins.

use super::sources::{code, refusal, server};
use crate::voice::tests::tone;
use axum::Json;
use axum::extract::DefaultBodyLimit;
use axum::routing::{get, post};
use bytes::Bytes;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

const LISTEN: &str = "/api/v1/voice/listen?lang=ru";
const SPEAK: &str = "/api/v1/voice/speak";

/// Hears `said` whatever comes, and speaks a tone. `heard`: what has come.
async fn programs(said: &'static str) -> (String, Arc<Mutex<Vec<String>>>) {
    let heard: Arc<Mutex<Vec<String>>> = Arc::default();
    let (ear, mouth) = (heard.clone(), heard.clone());
    let hear = move |b: Bytes| async move {
        ear.lock().unwrap().push(String::from_utf8_lossy(&b).into());
        Json(json!({ "text": said }))
    };
    let speak = move |Json(v): Json<Value>| async move {
        mouth.lock().unwrap().push(v.to_string());
        if v["text"] == "?" {
            return Err(axum::http::StatusCode::INTERNAL_SERVER_ERROR);
        }
        Ok(tone(0.5))
    };
    let health = json!({"status": "ok", "languages": ["en", "ru", "xx"], "sure": ["ru", "xx"]});
    let app = axum::Router::new()
        .route("/health", get(|| async { Json(health) }))
        .route("/inference", post(hear))
        .route("/speak", post(speak))
        .layer(DefaultBodyLimit::max(4 << 20));
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await });
    (url, heard)
}

#[tokio::test(flavor = "multi_thread")]
async fn speech_becomes_words() {
    let (url, heard) = programs(" Лети\n в Париж. ").await;
    let s = server(|_, c| c.voice_listen_url = Some(url)).await;
    let mut guest = s.client();
    let r = guest.get("/api/v1/voice").await;
    assert_eq!(
        r.json(),
        json!({"listen": ["ru", "en"], "unsure": ["en"], "speak": []})
    );
    // The page may ask for the microphone, other sites in it may not.
    assert!(r.header("permissions-policy").contains("microphone=(self)"));

    let r = guest.send("POST", LISTEN, "audio/wav", tone(29.0)).await;
    assert_eq!(
        (r.status, &r.json()["text"]),
        (200, &json!("Лети в Париж."))
    );
    assert_eq!(r.header("cache-control"), "no-store");
    {
        let heard = heard.lock().unwrap();
        assert!(heard[0].contains("name=\"language\"\r\n\r\nru\r\n"));
        assert!(
            heard[0].contains("name=\"file\"; filename=\"a.wav\"") && heard[0].contains("WAVEfmt")
        );
    }
    // Silence is not even asked about.
    let mut quiet = tone(1.0);
    quiet[44..].fill(0);
    let r = guest.send("POST", LISTEN, "audio/wav", quiet).await;
    assert_eq!((r.status, &r.json()["text"]), (200, &json!("")));
    assert_eq!(heard.lock().unwrap().len(), 1);

    let long = guest.send("POST", LISTEN, "audio/wav", tone(40.0)).await;
    assert_eq!(code(&long), refusal(413, "too_large"));
    for (path, sound) in [
        (LISTEN, b"RIFF".to_vec()),
        (LISTEN, tone(0.1)),
        ("/api/v1/voice/listen?lang=xx", tone(1.0)),
        ("/api/v1/voice/listen", tone(1.0)),
    ] {
        let r = guest.send("POST", path, "audio/wav", sound).await;
        assert_eq!(code(&r), refusal(400, "bad_request"), "{path}");
    }
    let r = guest
        .post(SPEAK, json!({"text": "Рим", "lang": "ru"}))
        .await;
    assert_eq!(code(&r), refusal(503, "voice_unavailable"));
}

/// It tells of nothing but its health.
#[tokio::test(flavor = "multi_thread")]
async fn whisper_hears_three_languages_and_is_not_sure_of_kazakh() {
    let app = axum::Router::new().route("/health", get(|| async { Json(json!({"status": "ok"})) }));
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await });
    let s = server(|_, c| c.voice_listen_url = Some(url)).await;
    let r = s.client().get("/api/v1/voice").await;
    let all = json!({"listen": ["kk", "ru", "en"], "unsure": ["kk"], "speak": []});
    assert_eq!(r.json(), all);
}

#[tokio::test(flavor = "multi_thread")]
async fn words_become_speech() {
    let (url, heard) = programs("").await;
    let s = server(|_, c| c.voice_speak_url = Some(url)).await;
    let mut guest = s.client();
    let r = guest.get("/api/v1/voice").await;
    assert_eq!(
        r.json(),
        json!({"listen": [], "unsure": [], "speak": ["ru", "en"]})
    );
    let r = guest
        .post(SPEAK, json!({"text": " Рим,\n столица ", "lang": "ru"}))
        .await;
    assert_eq!((r.status, r.header("content-type")), (200, "audio/wav"));
    assert_eq!(r.body, tone(0.5));
    let said: Value = serde_json::from_str(&heard.lock().unwrap()[0]).unwrap();
    assert_eq!(said, json!({"text": "Рим, столица", "lang": "ru"}));
    for (text, lang) in [("", "ru"), ("Рим", "xx"), (&*"я".repeat(601), "ru")] {
        let r = guest.post(SPEAK, json!({"text": text, "lang": lang})).await;
        assert_eq!(code(&r), refusal(400, "bad_request"));
    }
    let r = guest.post(SPEAK, json!({"text": "?", "lang": "ru"})).await;
    assert_eq!(code(&r), refusal(503, "voice_unavailable"));
}

#[tokio::test(flavor = "multi_thread")]
async fn without_the_programs_there_is_no_voice() {
    // The second one is not in the networks of the organization.
    for url in [None, Some("http://192.0.2.1:8691".to_owned())] {
        let s = server(|_, c| {
            c.voice_listen_url = url.clone();
            c.voice_speak_url = url;
        })
        .await;
        let mut guest = s.client();
        let r = guest.get("/api/v1/voice").await;
        assert_eq!(r.json(), json!({"listen": [], "unsure": [], "speak": []}));
        let r = guest.send("POST", LISTEN, "audio/wav", tone(1.0)).await;
        assert_eq!(code(&r), refusal(503, "voice_unavailable"));
    }
}
