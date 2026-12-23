//! House numbers and streets written in different ways.

use crate::names::skeleton;
use geocore::Attrs;

/// Sets `addr:street` and `addr:housenumber` if both make sense.
pub fn put(a: &mut Attrs, street: &str, number: &str) -> Result<(), &'static str> {
    let (street, number) = (street.trim(), number.trim());
    let digits = number.bytes().any(|b| b.is_ascii_digit());
    if !digits || number.chars().count() > 20 || number.contains(char::is_control) {
        return Err("bad_number");
    }
    let letters = street.chars().filter(|c| c.is_alphanumeric()).count();
    if letters < 2 || street.len() > 200 || street.contains(char::is_control) {
        return Err("no_street");
    }
    a.set("addr:street", street);
    a.set("addr:housenumber", number);
    Ok(())
}

/// Takes «ул. Абая, 10/2» apart. `None` unless it is exactly a street and
/// a number: half an address is worse than none.
pub fn split(line: &str) -> Option<(String, String)> {
    let line = line.trim().trim_end_matches(['.', ',']);
    let parts: Vec<&str> = line
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    let (street, number) = match parts[..] {
        [one] => one.rsplit_once(' ')?,
        [street, number] => (street, number),
        _ => return None,
    };
    let lower = number.to_lowercase();
    let number = ["дом ", "д. ", "д."]
        .iter()
        .find_map(|p| lower.starts_with(p).then(|| &number[p.len()..]))
        .unwrap_or(number)
        .trim();
    let body = number.trim_start_matches(|c: char| c.is_ascii_digit());
    let digits = number.len() - body.len();
    // "10", "10/2", "10А", "10-2", "10к2"; not "2-й" and not "050000".
    let tail = body.chars().count() <= 5
        && body
            .chars()
            .all(|c| c.is_alphanumeric() || "/-".contains(c))
        && !matches!(body, "-й" | "-я" | "-ая" | "-ші" | "-шы" | "-ый" | "-ой");
    let own = street.trim().trim_end_matches(',');
    let words = own.chars().filter(|c| c.is_alphabetic()).count() >= 3;
    // «микрорайон 5», «8 микрорайон»: the number is a part of the name.
    let bare = names_a_kind(own);
    (matches!(digits, 1..=4) && tail && words && !bare).then(|| (own.to_owned(), number.to_owned()))
}

fn names_a_kind(street: &str) -> bool {
    let one = !street.trim().contains(' ');
    let s = street.trim().trim_end_matches('.').to_lowercase();
    one && matches!(
        s.as_str(),
        "микрорайон"
            | "мкр"
            | "мкрн"
            | "мкр-н"
            | "ул"
            | "улица"
            | "көшесі"
            | "квартал"
            | "строение"
            | "дом"
            | "офис"
            | "бутик"
            | "павильон"
            | "участок"
            | "ряд"
            | "место"
    )
}

/// One spelling for equal numbers: «10 А», "10a" and «10-А» are `10a`;
/// «10 корпус 2», "10/2" and «10к2» are `10/2`.
pub fn number_key(number: &str) -> String {
    let lower = number.to_lowercase();
    let mut runs: Vec<String> = Vec::new();
    let mut last = None;
    for c in lower.chars() {
        if !c.is_alphanumeric() {
            last = None;
            continue;
        }
        let digit = c.is_ascii_digit();
        match runs.last_mut() {
            Some(r) if last == Some(digit) => r.push(c),
            _ => runs.push(c.into()),
        }
        last = Some(digit);
    }
    let digit = |r: &String| r.as_bytes()[0].is_ascii_digit();
    let Some(first) = runs.iter().position(digit) else {
        return String::new();
    };
    let mut out = String::new();
    for i in first..runs.len() {
        let r = &runs[i];
        if digit(r) {
            if i > first {
                out.push('/');
            }
            let n = r.trim_start_matches('0');
            out.push_str(if n.is_empty() { "0" } else { n });
        } else if matches!(
            r.as_str(),
            "к" | "корпус" | "корп" | "стр" | "строение" | "блок"
        ) && runs.get(i + 1).is_some_and(digit)
        {
            // Joins the next number.
        } else {
            out.push_str(&skeleton(r));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_written_differently() {
        for group in [
            &["10", "010", "дом 10", "№10"][..],
            &["10/2", "10 корпус 2", "10к2", "10-2"],
            &["10А", "10 а", "10-А", "10a"],
        ] {
            for n in group {
                assert_eq!(number_key(n), number_key(group[0]), "{n}");
            }
        }
        assert_ne!(number_key("10"), number_key("10/2"));
        assert_ne!(number_key("10а"), number_key("10б"));
        assert_eq!(number_key("б/н"), "");
    }

    #[test]
    fn lines_with_an_address() {
        let ok = |s: &str| split(s).map(|(a, b)| format!("{a}|{b}"));
        assert_eq!(ok("ул. Абая, 10/2").as_deref(), Some("ул. Абая|10/2"));
        assert_eq!(ok("Abay Ave 10").as_deref(), Some("Abay Ave|10"));
        assert_eq!(ok("улица Абая, дом 5А").as_deref(), Some("улица Абая|5А"));
        for bad in [
            "",
            "Алматы",
            "ТРЦ Мега, 2 этаж, бутик 15",
            "050000 Алматы",
            "Алматы 050000",
            "мкр 5",
            "улица Абая 2-й",
            "10",
        ] {
            assert_eq!(ok(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn senseless_addresses_are_refused() {
        let mut a = Attrs::default();
        for (s, n) in [
            ("Абая", "б/н"),
            ("", "5"),
            ("-", "5"),
            ("Абая", &"1".repeat(30)),
        ] {
            assert!(put(&mut a, s, n).is_err(), "{s} {n}");
        }
        assert!(a.is_empty());
        assert_eq!(put(&mut a, " Абая ", "5 "), Ok(()));
        assert_eq!(a.get("addr:street"), Some("Абая"));
    }
}
