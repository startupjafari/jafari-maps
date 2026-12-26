//! General questions; Nano here is a stand-in.

use super::assistant::nano;
use super::sources::{code, refusal, server};
use serde_json::{Value, json};

const ANSWER: &str = "/api/v1/assistant/answer";

#[tokio::test(flavor = "multi_thread")]
async fn a_question_about_nature_is_answered_without_invented_numbers() {
    let said = "Water evaporates, and the salt stays. There are 35 grams of it.";
    let (url, heard) = nano(said, false).await;
    let s = server(|_, c| {
        c.nano_url = Some(url);
        c.nano_answers = true;
    })
    .await;
    let mut guest = s.client();
    let r = guest
        .post(
            ANSWER,
            json!({"text": "Why  is the\nsea salty?", "lang": "en"}),
        )
        .await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(r.json()["answer"], "Water evaporates, and the salt stays.");
    assert_eq!(
        heard.lock().unwrap()[0]["messages"][1]["content"],
        "Why is the sea salty?"
    );
    // What it cannot do well it is not asked.
    for (text, lang) in [
        ("Теңіз неге тұзды?", "kk"),
        ("Почему море солёное?", "ru"),
        ("Who is my neighbour?", "en"),
    ] {
        let r = guest
            .post(ANSWER, json!({"text": text, "lang": lang}))
            .await;
        assert_eq!((r.status, &r.json()["answer"]), (200, &Value::Null));
    }
    assert_eq!(heard.lock().unwrap().len(), 1);
    for body in [
        json!({"text": "", "lang": "ru"}),
        json!({"text": "я".repeat(301), "lang": "ru"}),
        json!({"text": "Море?", "lang": "de"}),
        json!({"text": "Море?"}),
    ] {
        assert_eq!(guest.post(ANSWER, body).await.status, 400);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn without_nano_there_is_no_answer() {
    let s = server(|_, c| c.nano_answers = true).await;
    let r = s
        .client()
        .post(
            ANSWER,
            json!({"text": "Why is the sea salty?", "lang": "en"}),
        )
        .await;
    assert_eq!(code(&r), refusal(503, "assistant_unavailable"));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_model_is_not_asked_unless_the_server_is_told_to() {
    let (url, heard) = nano("Water evaporates, and the salt stays.", false).await;
    let s = server(|_, c| c.nano_url = Some(url)).await;
    let r = s
        .client()
        .post(
            ANSWER,
            json!({"text": "Why is the sea salty?", "lang": "en"}),
        )
        .await;
    assert_eq!((r.status, &r.json()["answer"]), (200, &Value::Null));
    assert!(heard.lock().unwrap().is_empty());
}
