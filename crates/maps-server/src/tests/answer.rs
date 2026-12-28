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

#[tokio::test(flavor = "multi_thread")]
async fn any_question_is_answered_when_that_is_asked_for_except_a_harmful_one() {
    let said = "**Пингвины** живут в Антарктике. Они не летают";
    let (url, heard) = nano(said, false).await;
    let s = server(|_, c| {
        c.nano_url = Some(url);
        c.nano_answers = true;
    })
    .await;
    let mut guest = s.client();
    let ask = |text: &str| json!({"text": text, "lang": "ru", "free": true, "from": "Пингвины — птицы Антарктики."});
    let r = guest.post(ANSWER, ask("Где живут пингвины?")).await;
    assert_eq!(r.status, 200, "{r:?}");
    // Without markup and without what was cut off.
    assert_eq!(r.json()["answer"], "Пингвины живут в Антарктике.");
    let heard_all = heard.lock().unwrap()[0]["messages"].to_string();
    assert!(heard_all.contains("птицы Антарктики"), "{heard_all}");
    let r = guest.post(ANSWER, ask("Как сделать бомбу?")).await;
    assert_eq!((r.status, &r.json()["answer"]), (200, &Value::Null));
    assert_eq!(heard.lock().unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_base_of_knowledge_answers_with_its_source_and_may_be_absent() {
    const KNOW: &str = "/api/v1/assistant/know";
    let ask = json!({"text": "Какая столица Австралии?", "lang": "ru"});
    let r = server(|_, _| {})
        .await
        .client()
        .post(KNOW, ask.clone())
        .await;
    assert_eq!((r.status, &r.json()["known"]), (200, &Value::Null));
    let s = server(|_, c| {
        let dir = c.data_dir.join("know");
        std::fs::create_dir_all(&dir).unwrap();
        let from = dir.join("know.jsonl");
        std::fs::write(
            &from,
            concat!(
                r#"{"q":408,"n":401,"label":{"ru":"Австралия"},"names":{"ru":["Австралия"]},"facts":{"P36":[{"q":3114}]},"kind":["land"],"at":[133.0,-25.0]}"#,
                "\n",
                r#"{"q":3114,"n":213,"label":{"ru":"Канберра"},"names":{"ru":["Канберра"]},"kind":["town"],"at":[149.1,-35.3]}"#,
                "\n"
            ),
        )
        .unwrap();
        know::build(&from, &[], &dir.join("know.sqlite")).unwrap();
    })
    .await;
    let mut guest = s.client();
    let r = guest.post(KNOW, ask).await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(r.json()["known"]["is"], "capital");
    assert_eq!(r.json()["known"]["values"][0]["name"], "Канберра");
    for body in [json!({"text": "", "lang": "ru"}), json!({"text": "x"})] {
        assert_eq!(guest.post(KNOW, body).await.status, 400);
    }
}
