//! On tables of the Bureau, see `tests/data/README.md`.

// Numbers are written as Excel leaves them in the files.
#![allow(clippy::excessive_precision)]

use super::xlsx::tests::table;
use super::*;
use crate::definition::Statistics;
use crate::net::Reply;
use crate::testing::{Bench, reply};
use crate::{Error, Mode, Query, RunState};
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};

const DOCTORS: &[u8] = include_bytes!("../../tests/data/stat_doctors.xlsx");

fn builtin() -> Definition {
    let toml = include_str!("../../sources/national-statistics.toml");
    Definition::builtin("national-statistics", toml).unwrap()
}

fn text(id: &str) -> &'static str {
    let all = include_str!("../../tests/data/stat_tables.txt");
    let head = format!("# {id}\n");
    let own = &all[all.find(&head).unwrap() + head.len()..];
    own.split("\n# ").next().unwrap()
}

type Got = BTreeMap<(String, u16), f64>;

fn take(r: Read, id: &str) -> Got {
    let one = |o: Object| {
        let (code, year) = o.id.split_once('-').unwrap();
        assert_eq!(o.props["kato"], code);
        (
            (code.into(), year.parse().unwrap()),
            o.props[id].as_f64().unwrap(),
        )
    };
    r.records.into_iter().map(|r| one(r.object)).collect()
}

/// The sheet has the name `Показатель` in all of them.
fn read_text(id: &str, text: &str) -> Result<(Got, BTreeMap<String, u64>), FormatError> {
    let mut d = builtin();
    let tables = &mut d.statistics.as_mut().unwrap().tables;
    let n = tables.iter().position(|t| t.id == id).unwrap();
    tables[n].sheet = "Показатель".into();
    let r = read(&d, n, &table(text))?;
    let dropped = r.dropped.clone();
    Ok((take(r, id), dropped))
}

fn at(g: &Got, code: &str, year: u16) -> Option<f64> {
    g.get(&(code.to_owned(), year)).copied()
}

#[test]
fn a_whole_file() {
    let d = builtin();
    let tables = &d.statistics.as_ref().unwrap().tables;
    let n = tables.iter().position(|t| t.id == "doctors").unwrap();
    let g = take(read(&d, n, DOCTORS).unwrap(), "doctors");
    assert_eq!(at(&g, "0", 2025), Some(83994.0));
    assert_eq!(at(&g, "100000000", 2025), Some(2766.0));
    assert_eq!(at(&g, "110000000", 2003), Some(2182.0));
    // Before it was divided the region was another one.
    assert_eq!(at(&g, "630000000", 2021), None);
    assert!(at(&g, "630000000", 2022).is_some());
    assert_eq!(at(&g, "100000000", 2021), None);
    assert_eq!(g.keys().filter(|k| k.1 == 2025).count(), 21);
}

#[test]
fn only_all_people_and_whole_years() {
    let (g, _) = read_text("birth_rate", text("birth_rate")).unwrap();
    assert_eq!(at(&g, "0", 2025), Some(16.43));
    // 16.309999999999999 in the file.
    assert_eq!(at(&g, "100000000", 2023), Some(16.31));
    // Of a district that lost a part in 2022, and of the new one.
    assert_eq!(at(&g, "104600000", 2021), None);
    assert_eq!(at(&g, "104600000", 2022), Some(16.37));
    assert_eq!(at(&g, "104500000", 2021), None);
    assert_eq!(at(&g, "104500000", 2022), Some(18.86));

    let (g, _) = read_text("grp", text("grp")).unwrap();
    let years: Vec<u16> = g.keys().filter(|k| k.0 == "0").map(|k| k.1).collect();
    assert_eq!(years, [2008, 2020, 2021, 2025]);
    assert_eq!(at(&g, "0", 2020), Some(70649033.2));
    assert_eq!(at(&g, "100000000", 2021), Some(1836042.7));
    assert_eq!(at(&g, "350000000", 2020), None);
    assert!(at(&g, "350000000", 2021).is_some());
}

#[test]
fn a_table_without_codes() {
    let (g, _) = read_text("unemployment", text("unemployment")).unwrap();
    assert_eq!(at(&g, "0", 2025), Some(4.6));
    // Three districts with one name.
    assert_eq!(at(&g, "103200000", 2022), Some(4.5));
    assert_eq!(at(&g, "353200000", 2022), Some(3.5));
    assert_eq!(at(&g, "791110000", 2022), None);
    // A row of the old city comes before the one of the new.
    assert_eq!(at(&g, "790000000", 2025), Some(4.7));
    assert_eq!(at(&g, "610000000", 2018), Some(5.2));
    assert_eq!(at(&g, "610000000", 2001), None);
    // Other spellings.
    assert!(at(&g, "435200000", 2025).is_some());
    assert!(at(&g, "396400000", 2025).is_some());
}

#[test]
fn territories_across() {
    let (g, _) = read_text("median_wage", text("median_wage")).unwrap();
    assert_eq!(at(&g, "100000000", 2022), None);
    assert_eq!(at(&g, "100000000", 2026), Some(311955.0));
    assert_eq!(at(&g, "790000000", 2026), Some(296428.0));
    // The whole country is not in the table, and nothing is made up.
    assert_eq!(g.keys().filter(|k| k.0 == "0").count(), 0);
}

#[test]
fn a_code_used_again_does_not_mix_two_districts() {
    let (g, dropped) = read_text("milk", text("milk")).unwrap();
    // 194400000 is Eskeldi in one row and Kegen in the next.
    assert_eq!(at(&g, "194400000", 2022), Some(13300.0));
    assert_eq!(at(&g, "635800000", 2022), Some(17300.0));
    // The Bureau changed the way it counts: the years before are not taken.
    assert_eq!(at(&g, "0", 2021), None);
    assert_eq!(dropped["unknown_territory"], 3);
}

#[test]
fn a_slip_in_the_table_is_no_data() {
    let (g, dropped) = read_text("schools", text("schools")).unwrap();
    assert_eq!(at(&g, "0", 2025), Some(8048.0));
    // The row of Kostanay has the code of Karaganda.
    assert_eq!(at(&g, "390000000", 2025), None);
    assert_ne!(at(&g, "350000000", 2025), Some(453.0));
    assert!(at(&g, "390000000", 2024).is_some());
    // The row of Shymkent has the code of Almaty.
    assert_eq!(at(&g, "790000000", 2024), None);
    assert_eq!(dropped["contradiction"], 4);
    // A district with an older code.
    assert_eq!(at(&g, "751310000", 2025), Some(63.0));
}

#[test]
fn what_cannot_be_true_is_not_taken() {
    let milk = text("milk");
    let fails = |t: &str| match read_text("milk", t) {
        Err(FormatError::Mapping(e)) => e,
        other => panic!("{:?}", other.map(|_| ())),
    };
    assert!(read_text("milk", milk).is_ok());
    // Codes moved by a row against the names.
    let mut codes: Vec<&str> = milk.lines().map(|l| l.split('|').next().unwrap()).collect();
    codes[5..].rotate_right(1);
    let moved: Vec<String> = milk
        .lines()
        .zip(codes)
        .map(|(l, c)| format!("{c}|{}", l.split_once('|').map_or("", |l| l.1)))
        .collect();
    assert!(fails(&moved.join("\n")).contains("codes and names"));
    // Another unit in the row of the country.
    assert!(fails(&milk.replace("3802.7", "3802700")).contains("do not agree"));
    let half: Vec<&str> = milk.lines().take(20).collect();
    assert!(fails(&half.join("\n")).contains("regions"));
    assert!(fails("").contains("no row with years"));
    assert!(fails("a|b\nc|d").contains("no row with years"));
    assert!(fails("|2015|2016").contains("no values"));
    let words = milk.replace("1.9", "много").replace('.', "?");
    assert!(fails(&words).contains("not numbers"));

    let births = text("birth_rate").replace("Всего", "Итого");
    assert!(read_text("birth_rate", &births).is_err());
    let wages = text("median_wage");
    assert!(read_text("median_wage", &wages.replace("Всего", "Итого")).is_err());
    assert!(read_text("median_wage", &wages.replace("Жамбылская", "Абай")).is_err());
    let schools = text("schools");
    assert!(read_text("schools", &schools.replace("Число школ|", "Школы|")).is_err());
}

#[test]
fn cells() {
    for (cell, want) in [
        ("4.5999999999999996", Value::Number(4.5999999999999996)),
        ("46,7", Value::Number(46.7)),
        ("20 499 822", Value::Number(20499822.0)),
        ("1\u{a0}000", Value::Number(1000.0)),
        ("0", Value::Number(0.0)),
        ("-", Value::Nothing),
        ("...", Value::Nothing),
        ("х", Value::Nothing),
        (" ", Value::Nothing),
        ("-5", Value::Bad),
        ("1e99", Value::Bad),
        ("NaN", Value::Bad),
        ("inf", Value::Bad),
        ("нет", Value::Bad),
    ] {
        assert_eq!(value(cell), want, "{cell}");
    }
    assert_eq!(tidy(4.5999999999999996), 4.6);
    assert_eq!(tidy(16_052_919.199999999), 16_052_919.2);
    for (cell, want) in [
        ("2021", Some(2021)),
        ("2021 год 3)", Some(2021)),
        ("20182)", Some(2018)),
        ("2009*", Some(2009)),
        ("2023 год ", Some(2023)),
        ("I квартал 2009 года", None),
        ("20090", None),
        ("2009.5", None),
        ("+202", None),
        ("год", None),
    ] {
        assert_eq!(year(cell), want, "{cell}");
    }
    assert_eq!(school_year("2025/2026"), Some(2025));
    assert_eq!(school_year("2025/2027"), None);
}

/// Two real tables: the first is a file, the second is made from its text.
fn small() -> Definition {
    let mut d = builtin();
    d.id = "stats".into();
    let keep = ["doctors", "milk"];
    let s = d.statistics.take().unwrap();
    let r = d.request.as_mut().unwrap();
    let pairs = r.urls.drain(..).zip(s.tables);
    let (urls, mut tables): (Vec<_>, Vec<_>) =
        pairs.filter(|(_, t)| keep.contains(&&*t.id)).unzip();
    r.urls = urls;
    tables[1].sheet = "Показатель".into();
    d.mapping.props.retain(|p| keep.contains(&&*p.id));
    d.statistics = Some(Statistics {
        tables,
        territories: Default::default(),
        derived: Vec::new(),
    });
    d
}

#[test]
fn from_the_network_to_a_package_and_back() {
    let b = Bench::new(Mode::Online);
    let e = b.open();
    let d = small();
    e.add(d.clone()).unwrap();
    // 0: as it is; 1: a corrected value; 2: another file instead.
    let state = std::sync::Arc::new(AtomicU32::new(0));
    let now = state.clone();
    b.answers(move |g| {
        let doctors = g.url.contains("/3690/");
        let (tag, body) = match (doctors, now.load(SeqCst)) {
            (true, _) => ("d", DOCTORS.to_vec()),
            (_, 0) => ("m0", table(text("milk"))),
            (_, 1) => ("m1", table(&text("milk").replace("|315.8", "|316.8"))),
            _ => ("m2", table("Реестр форм|2026")),
        };
        if g.etag.as_deref() == Some(tag) {
            return Ok(Reply {
                status: 304,
                not_modified: true,
                ..Reply::default()
            });
        }
        Ok(Reply {
            etag: Some(tag.into()),
            ..reply(body)
        })
    });
    let run = |cause| {
        b.pass(2 * 86400);
        e.sync("stats", cause).unwrap()
    };
    let r = run("manual");
    assert_eq!(
        (r.state, r.version, r.error),
        (RunState::Done, Some(1), None)
    );
    let abai = e.object("stats", "100000000-2025").unwrap();
    assert_eq!(abai.props["doctors"], 2766.0);
    assert_eq!(abai.props["milk"], 315_800.0);
    assert_eq!(abai.names["en"], "Abai Region");
    assert_eq!(abai.category.as_deref(), Some("region"));
    // What the Bureau does not give is absent.
    let q = Query {
        text: Some("Кеген".into()),
        limit: 100,
        ..Query::default()
    };
    let (kegen, n) = e.query("stats", &q).unwrap();
    assert_eq!(n, 3);
    assert!(kegen.iter().all(|o| !o.props.contains_key("doctors")));

    assert_eq!(run("schedule").state, RunState::Unchanged);
    state.store(1, SeqCst);
    let r = run("schedule");
    assert_eq!(
        (r.state, r.changed, r.version),
        (RunState::Done, 1, Some(2))
    );
    // Another file under the same address: the data stays.
    state.store(2, SeqCst);
    let r = run("schedule");
    assert_eq!(r.state, RunState::Failed);
    assert_eq!(r.error.as_deref(), Some("bad_mapping"));
    let milk =
        |e: &crate::Engine| e.object("stats", "100000000-2025").unwrap().props["milk"].clone();
    assert_eq!(milk(&e), 316_800.0);
    e.rollback("stats", 1).unwrap();
    assert_eq!(milk(&e), 315_800.0);
    e.rollback("stats", 2).unwrap();

    // One file is not all tables.
    let file = b.dir.path().join("t.xlsx");
    std::fs::write(&file, DOCTORS).unwrap();
    let r = e.import_file("stats", crate::definition::Format::Xlsx, &file);
    assert!(matches!(r, Err(Error::Invalid(_))));

    let whole = b.dir.path().join("whole.jsonl");
    let update = b.dir.path().join("update.jsonl");
    let (head, _) = e.export_layer("stats", None, None, &whole).unwrap();
    assert_eq!(head.schema, 2);
    let (_, c) = e.export_layer("stats", Some(1), None, &update).unwrap();
    assert_eq!((c.added, c.changed, c.removed), (0, 1, 0));

    // Without a network the package brings everything the map needs.
    let far = Bench::new(Mode::AirGapped);
    let there = far.open();
    there.import_layers(&[whole], false).unwrap();
    assert_eq!(milk(&there), 316_800.0);
    let s = there.source("stats").unwrap();
    assert_eq!(s.definition.statistics, d.statistics);
    assert_eq!(s.blocked.as_deref(), Some("air_gapped"));
    assert_eq!(far.requests(), 0);
}

/// A program that does not know `statistics` has to say it is too old, not
/// that the file is wrong.
#[test]
fn an_older_program_gets_a_number_it_does_not_know() {
    let b = Bench::new(Mode::Online);
    let e = b.open();
    let mut d = small();
    let head = |d: &Definition, schema: u32| {
        serde_json::json!({ "schema": schema, "definition": d, "version": 1, "base": null,
            "observed": null, "fetched": 1 })
        .to_string()
    };
    let end = r#"{"end":{"put":0,"del":0}}"#;
    let file = b.dir.path().join("f.jsonl");
    let put = |text: String| {
        std::fs::write(&file, format!("{text}\n{end}\n")).unwrap();
        e.import_layers(std::slice::from_ref(&file), true)
    };
    let says = |r: crate::Result<Vec<crate::Run>>, what: &str| {
        let text = r.unwrap_err().to_string();
        assert!(text.contains(what), "{text}");
    };
    says(put(head(&d, 4)), "newer program");
    // The number and what is inside have to agree.
    says(put(head(&d, 1)), "a wrong head");
    assert!(put(head(&d, 2)).is_ok());
    d.statistics = None;
    d.request = None;
    d.mapping.lon = Some("lon".into());
    d.mapping.lat = Some("lat".into());
    says(put(head(&d, 2)), "a wrong head");
}

#[test]
fn descriptions_that_cannot_work() {
    let good = small();
    good.check(true).unwrap();
    let bad = |f: &dyn Fn(&mut Definition)| {
        let mut d = good.clone();
        f(&mut d);
        assert!(d.check(true).is_err());
    };
    let stat = |d: &mut Definition| d.statistics.clone().unwrap();
    bad(&|d| d.statistics = None);
    bad(&|d| d.request = None);
    bad(&|d| d.request.as_mut().unwrap().urls.truncate(1));
    bad(&|d| d.request.as_mut().unwrap().urls[0].push_str("{since}"));
    bad(&|d| d.kind = crate::definition::Kind::Observation);
    bad(&|d| d.mapping.props.truncate(1));
    for change in [
        (|s| s.tables[1].id = s.tables[0].id.clone()) as fn(&mut Statistics),
        |s| s.tables[0].layout = Layout::Across,
        |s| s.tables[0].layout = Layout::List,
        |s| s.tables[0].from = 1,
        |s| s.tables[0].page = "javascript:alert(1)".into(),
        |s| s.tables[0].about.clear(),
    ] {
        bad(&|d| {
            let mut s = stat(d);
            change(&mut s);
            // An empty note is fine, half of one is not.
            if s.tables[0].about.is_empty() {
                s.tables[0].about.insert("ru".into(), "только".into());
            }
            d.statistics = Some(s);
        });
    }
    // Per person without the population.
    bad(&|d| {
        let mut s = stat(d);
        s.derived = builtin().statistics.unwrap().derived;
        s.derived.retain(|n| n.of == "doctors");
        d.statistics = Some(s);
    });
}

const PEOPLE: &[u8] = include_bytes!("../../tests/data/wb_population.zip");
const INFLATION: &[u8] = include_bytes!("../../tests/data/wb_inflation.zip");

fn world() -> Definition {
    let toml = include_str!("../../sources/world-statistics.toml");
    Definition::builtin("world-statistics", toml).unwrap()
}

fn of_world(id: &str, file: &[u8]) -> Result<Read, FormatError> {
    let d = world();
    let tables = &d.statistics.as_ref().unwrap().tables;
    read(&d, tables.iter().position(|t| t.id == id).unwrap(), file)
}

#[test]
fn countries_have_a_place_and_three_names() {
    let all = &*countries::ALL;
    assert_eq!((all[0].code, all.len()), (countries::WORLD, 232));
    assert!(all.windows(2).skip(1).all(|w| w[0].code < w[1].code));
    for c in all {
        assert!(c.code.len() == 3 && !c.at.is_empty(), "{c:?}");
        assert!(c.names.len() == 3 && c.names.values().all(|n| !n.is_empty()));
    }
}

#[test]
fn values_of_countries() {
    let r = of_world("population", PEOPLE).unwrap();
    assert_eq!(r.dropped, BTreeMap::new());
    // 217 countries and the world, seven years; no groups of countries.
    assert_eq!(r.records.len(), 218 * 7);
    let get = |r: &Read, id: &str, prop: &str| {
        let o = r.records.iter().find(|r| r.object.id == id)?;
        o.object.props.get(prop)?.as_f64()
    };
    assert_eq!(get(&r, "KAZ-2025", "population"), Some(20_843_754.0));
    assert_eq!(get(&r, "WLD-2025", "population"), Some(8_216_360_214.0));
    assert!(r.records.iter().all(|r| !r.object.id.starts_with("EUU")));

    // Below zero is a value, an empty cell is none and never a zero.
    let r = of_world("inflation", INFLATION).unwrap();
    assert_eq!(get(&r, "CHE-2020", "inflation"), Some(-0.725_865_212_9));
    assert_eq!(get(&r, "ABW-2020", "inflation"), None);
    assert!(r.records.iter().all(|r| !r.object.id.starts_with("PRK")));
}

#[test]
fn another_file_of_the_bank_is_refused() {
    for file in [INFLATION, &PEOPLE[..PEOPLE.len() / 2], b"<html>", DOCTORS] {
        assert!(of_world("population", file).is_err());
    }
}
