//! Questions to a small base made of the lines that `tools/know` writes.
use know::{Answer, Know};

const LINES: &str = r#"{"q":408,"n":401,"label":{"ru":"Австралия","en":"Australia"},"names":{"ru":["Австралия"],"en":["Australia"]},"facts":{"P36":[{"q":3114}],"P2046":[{"v":7688287000000.0}],"P463":[{"q":1065}]},"kind":["land"],"at":[133.0,-25.0]}
{"q":3114,"n":213,"label":{"ru":"Канберра","en":"Canberra"},"names":{"ru":["Канберра"],"en":["Canberra"]},"facts":{"P17":[{"q":408}],"P1082":[{"v":381488.0}]},"kind":["town"],"at":[149.1,-35.3]}
{"q":232,"n":350,"label":{"ru":"Казахстан","kk":"Қазақстан","en":"Kazakhstan"},"names":{"ru":["Казахстан"],"kk":["Қазақстан"],"en":["Kazakhstan"]},"facts":{"P36":[{"q":1520}],"P2046":[{"v":2724910000000.0}],"P47":[{"q":148}],"P463":[{"q":1065}]},"kind":["land"],"at":[68.0,48.0]}
{"q":148,"n":390,"label":{"ru":"Китай","en":"China"},"names":{"ru":["Китай"],"en":["China"]},"facts":{"P1082":[{"v":1411750000.0}],"P2046":[{"v":9596961000000.0}],"P463":[{"q":1065}]},"kind":["land"],"at":[104.0,35.0]}
{"q":2900,"n":160,"label":{"ru":"Кито","en":"Quito"},"names":{"ru":["Кито"],"en":["Quito"]},"facts":{"P1082":[{"v":1763275.0}]},"kind":["town"],"at":[-78.5,-0.2]}
{"q":1520,"n":220,"label":{"ru":"Астана","kk":"Астана","en":"Astana"},"names":{"ru":["Астана"],"kk":["Астана"],"en":["Astana"]},"facts":{"P17":[{"q":232}],"P1082":[{"v":1078362.0}]},"kind":["town"],"at":[71.4,51.1]}
{"q":35493,"n":154,"label":{"ru":"Алма-Ата","kk":"Алматы","en":"Almaty"},"names":{"ru":["Алма-Ата","Алматы"],"kk":["Алматы"],"en":["Almaty"]},"facts":{"P17":[{"q":232}],"P1082":[{"v":2228675.0}]},"kind":["town"],"at":[76.9,43.2]}
{"q":3392,"n":249,"label":{"ru":"Нил","en":"Nile"},"names":{"ru":["Нил"],"en":["Nile"]},"facts":{"P30":[{"q":15}],"P2043":[{"v":6650000.0}]},"kind":["river"],"at":[32.5,15.6]}
{"q":3783,"n":240,"label":{"ru":"Амазонка","en":"Amazon"},"names":{"ru":["Амазонка"],"en":["Amazon"]},"facts":{"P30":[{"q":18}],"P2043":[{"v":6400000.0}]},"kind":["river"],"at":[-50.0,0.0]}
{"q":159,"n":380,"label":{"ru":"Россия"},"names":{"ru":["Россия"]},"facts":{"P30":[{"q":46},{"q":48}]},"kind":["land"],"at":[95.0,65.0]}
{"q":626,"n":190,"label":{"ru":"Волга"},"names":{"ru":["Волга"]},"facts":{"P17":[{"q":159}],"P2043":[{"v":3530000.0}]},"kind":["river"],"at":[47.8,45.8]}
{"q":46841,"n":170,"label":{"ru":"Лена"},"names":{"ru":["Лена"]},"facts":{"P17":[{"q":159}],"P2043":[{"v":4294000.0}]},"kind":["river"],"at":[126.7,72.4]}
{"q":46,"n":300,"label":{"ru":"Европа"},"names":{"ru":["Европа"]},"at":[25.0,50.0]}
{"q":1,"n":90,"label":{"ru":"Кок-Тобе"},"desc":{"ru":"парк на горе в Алматы"},"at":[76.97,43.23]}
{"q":2,"n":80,"label":{"ru":"Вознесенский собор"},"desc":{"ru":"православный храм"},"kind":["building"],"at":[76.95,43.26]}
{"q":3,"n":99,"label":{"ru":"Международный аэропорт"},"desc":{"ru":"аэропорт в парке"},"kind":["building"],"at":[77.0,43.3]}
{"q":4,"n":70,"label":{"ru":"Музей искусств"},"desc":{"ru":"музей"},"at":[76.92,43.23]}
{"q":5,"n":95,"label":{"ru":"Лувр"},"desc":{"ru":"музей в Париже"},"at":[2.33,48.86]}
{"q":513,"n":300,"label":{"ru":"Эверест"},"names":{"ru":["Эверест"]},"facts":{"P30":[{"q":48}],"P2044":[{"v":8848.86}]},"kind":["mountain"],"at":[86.9,28.0]}
{"q":520,"n":120,"label":{"ru":"Олимп"},"names":{"ru":["Олимп"]},"facts":{"P2044":[{"v":21229.0}]},"kind":["mountain"]}
"#;

fn base(name: &str) -> Know {
    let dir = std::env::temp_dir().join(format!("know-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (from, to) = (dir.join("know.jsonl"), dir.join("know.sqlite"));
    std::fs::write(&from, LINES).unwrap();
    know::build(&from, &[], &to).unwrap();
    Know::open(&to).unwrap()
}
fn ask(k: &Know, text: &str, lang: &str) -> Answer {
    k.ask(text, lang, None)
        .unwrap()
        .unwrap_or_else(|| panic!("{text}"))
}
fn names(a: &Answer) -> Vec<&str> {
    a.values.iter().filter_map(|v| v.name.as_deref()).collect()
}

#[test]
fn a_fact_is_found_in_three_languages() {
    let k = base("facts");
    for (text, lang, is, name) in [
        ("Какая столица Австралии?", "ru", "capital", "Канберра"),
        (
            "What is the capital of Australia?",
            "en",
            "capital",
            "Canberra",
        ),
        ("Қазақстанның астанасы қай қала?", "kk", "capital", "Астана"),
        ("С кем граничит Казахстан?", "ru", "borders", "Китай"),
    ] {
        let a = ask(&k, text, lang);
        assert_eq!((a.is.as_str(), names(&a)), (is, vec![name]), "{text}");
        assert!(a.sure >= 0.95);
    }
}

#[test]
fn a_case_of_a_name_is_not_another_name() {
    let a = ask(&base("cases"), "Какое население Китая?", "ru");
    assert_eq!((a.is.as_str(), a.subject.id), ("population", 148));
}

#[test]
fn the_greatest_and_those_over_a_million() {
    let k = base("greatest");
    let a = ask(&k, "Какая самая длинная река в мире?", "ru");
    assert_eq!(
        (a.is.as_str(), names(&a)),
        ("greatest", vec!["Нил", "Амазонка", "Лена", "Волга"])
    );
    let a = ask(&k, "Какая самая высокая гора?", "ru");
    assert_eq!(names(&a), ["Эверест"], "not the one on Mars");
    let a = ask(&k, "Какая река самая длинная в Европе?", "ru");
    assert_eq!(names(&a), ["Волга"], "Lena is in Asia");
    let a = ask(&k, "Сколько городов-миллионников в Казахстане?", "ru");
    assert_eq!(
        (a.is.as_str(), names(&a)),
        ("million", vec!["Алматы", "Астана"])
    );
}

#[test]
fn what_is_not_in_the_base_is_not_claimed() {
    let k = base("nothing");
    for text in ["Как выбрать велосипед?", "", "???"] {
        assert!(
            k.ask(text, "ru", None)
                .unwrap()
                .is_none_or(|a| a.sure < 0.95),
            "{text}"
        );
    }
}

#[test]
fn it_goes_on_about_the_same() {
    let k = base("before");
    let a = k
        .ask("А какая там площадь?", "ru", Some(232))
        .unwrap()
        .unwrap();
    assert_eq!((a.is.as_str(), a.subject.id), ("area", 232));
}

#[test]
fn what_to_see_is_what_is_best_known_nearby() {
    let a = ask(&base("sights"), "Что посмотреть в Алматы?", "ru");
    assert_eq!(
        (a.is.as_str(), names(&a)),
        (
            "sights",
            vec!["Кок-Тобе", "Вознесенский собор", "Музей искусств"]
        )
    );
}
