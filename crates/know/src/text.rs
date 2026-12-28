//! Words as they are looked for: without endings, the same when the index is
//! built and when it is asked.

/// Lower case without accents of stress; `ё` is `е`.
pub fn fold(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, '\u{300}' | '\u{301}'))
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'ё' => 'е',
            '’' | '`' | 'ʼ' => '\'',
            c => c,
        })
        .collect()
}

/// Words with where they stand, in bytes.
pub fn words(s: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut from = None;
    for (i, c) in s.char_indices().chain([(s.len(), ' ')]) {
        let inside = c.is_alphanumeric() || matches!(c, '\u{300}' | '\u{301}');
        match (inside, from) {
            (true, None) => from = Some(i),
            (false, Some(f)) => {
                out.push((f, &s[f..i]));
                from = None;
            }
            _ => {}
        }
    }
    out
}

/// Longest first.
const RU: &[&str] = &[
    "иями", "ями", "ами", "иям", "иях", "ием", "ией", "ого", "его", "ому", "ему", "ыми", "ими",
    "ешь", "ишь", "ает", "яет", "уют", "ают", "яют", "ить", "ать", "ять", "еть", "ии", "ия", "ию",
    "ие", "ой", "ей", "ий", "ый", "ая", "яя", "ое", "ее", "ые", "ую", "юю", "ым", "им", "ом", "ем",
    "ам", "ям", "ах", "ях", "ых", "их", "ов", "ев", "ью", "ья", "ье", "ьи", "ут", "ют", "ит", "ат",
    "ят", "ла", "ло", "ли", "а", "я", "о", "е", "и", "ы", "у", "ю", "й", "ь",
];
const KK: &[&str] = &[
    "ндағы",
    "ндегі",
    "сының",
    "сінің",
    "ының",
    "інің",
    "лардың",
    "лердің",
    "лары",
    "лері",
    "дары",
    "дері",
    "тары",
    "тері",
    "ның",
    "нің",
    "дың",
    "дің",
    "тың",
    "тің",
    "дағы",
    "дегі",
    "тағы",
    "тегі",
    "ында",
    "інде",
    "ынан",
    "інен",
    "сында",
    "сінде",
    "лар",
    "лер",
    "дар",
    "дер",
    "тар",
    "тер",
    "нан",
    "нен",
    "дан",
    "ден",
    "тан",
    "тен",
    "мен",
    "бен",
    "пен",
    "сы",
    "сі",
    "ға",
    "ге",
    "қа",
    "ке",
    "на",
    "не",
    "да",
    "де",
    "та",
    "те",
    "ды",
    "ді",
    "ты",
    "ті",
    "ны",
    "ні",
    "ы",
    "і",
];
const EN: &[&str] = &["ies", "ing", "ed", "es", "s", "e", "y"];

/// The word without its ending. It need not be right, only always the same.
pub fn stem(word: &str) -> String {
    let w = fold(word);
    let n = w.chars().count();
    if n < 4 || w.chars().any(char::is_numeric) {
        return w;
    }
    let kazakh = w.chars().any(|c| "әғқңөұүһі".contains(c));
    let list = if w.is_ascii() {
        EN
    } else if kazakh {
        KK
    } else {
        RU
    };
    let cut = |w: &str, list: &[&str]| -> Option<String> {
        list.iter()
            .filter_map(|e| w.strip_suffix(e))
            .find(|r| r.chars().count() >= 3)
            .map(str::to_owned)
    };
    let mut s = cut(&w, list).unwrap_or(w);
    if kazakh && let Some(more) = cut(&s, list) {
        s = more;
    }
    // "длинный" and "длина".
    if !s.is_ascii()
        && s.ends_with("нн")
        && s.chars().count() > 4
        && let Some(one) = s.strip_suffix('н')
    {
        return one.to_owned();
    }
    s
}

/// The stem of a word with a Kazakh ending: "телефонды" and "Американы" have
/// no letter to know the language by.
pub fn stem_kk(word: &str) -> String {
    let w = fold(word);
    let short = KK
        .iter()
        .filter_map(|e| w.strip_suffix(e))
        .find(|r| r.chars().count() >= 4);
    stem(short.unwrap_or(&w))
}

/// A name without its endings.
pub fn key(name: &str) -> String {
    let list: Vec<String> = words(name).iter().map(|w| stem(w.1)).collect();
    list.join(" ")
}

/// Short words that end with a dot and do not end a sentence.
const SHORT: &[&str] = &[
    "г",
    "гг",
    "в",
    "устар",
    "офиц",
    "лат",
    "англ",
    "греч",
    "казах",
    "каз",
    "вв",
    "н",
    "э",
    "т",
    "д",
    "п",
    "к",
    "км",
    "м",
    "см",
    "кв",
    "тыс",
    "млн",
    "млрд",
    "им",
    "ок",
    "др",
    "пр",
    "св",
    "род",
    "ум",
    "лат",
    "англ",
    "нем",
    "фр",
    "каз",
    "греч",
    "араб",
    "тур",
    "ул",
    "обл",
    "сокр",
    "англ",
    "рус",
    "укр",
    "ст",
    "стр",
    "напр",
    "чел",
    "с",
    "о",
    "оз",
    "р",
    "st",
    "dr",
    "mr",
    "mrs",
    "c",
    "ca",
    "e",
    "i",
    "no",
    "vs",
    "jr",
    "approx",
    "ж",
    "ғ",
    "мың",
];

/// Before the name of a section.
pub const HEAD: char = '\u{1}';

/// Sentences, each with the name of its section.
pub fn told(text: &str) -> Vec<(&str, String)> {
    let mut out = Vec::new();
    let mut head = "";
    let mut from = 0;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if let Some(h) = line.strip_prefix(HEAD) {
            out.extend(sentences(&text[from..at]).into_iter().map(|s| (head, s)));
            head = h.trim();
            from = at + line.len();
        }
        at += line.len();
    }
    out.extend(sentences(&text[from..]).into_iter().map(|s| (head, s)));
    out
}

pub fn sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines().filter(|l| !l.starts_with(HEAD)) {
        let line = line.trim();
        let mut from = 0;
        let marks: Vec<(usize, char)> = line.char_indices().collect();
        let mut deep = 0i32;
        for (k, &(i, c)) in marks.iter().enumerate() {
            match c {
                '(' | '[' => deep += 1,
                ')' | ']' => deep -= 1,
                _ => {}
            }
            if !matches!(c, '.' | '!' | '?') || deep > 0 {
                continue;
            }
            let mut after = marks[k + 1..].iter().map(|x| x.1);
            if after.next().is_some_and(|c| !c.is_whitespace())
                || after
                    .next()
                    .is_some_and(|c| !c.is_uppercase() && !c.is_numeric() && !"«\"“—(".contains(c))
            {
                continue;
            }
            let last = line[from..i]
                .rsplit(|c: char| !c.is_alphanumeric())
                .next()
                .unwrap_or("");
            // An initial: "А. С. Пушкин".
            let initial = last.chars().count() == 1 && last.chars().all(char::is_uppercase);
            if c == '.' && k + 1 < marks.len() && (initial || SHORT.contains(&last)) {
                continue;
            }
            out.push(line[from..=i].trim().to_owned());
            from = i + c.len_utf8();
        }
        let rest = line[from..].trim();
        if !rest.is_empty() {
            out.push(rest.to_owned());
        }
    }
    out.retain(|s| s.chars().filter(|c| c.is_alphabetic()).count() > 5);
    out
}

/// An article without what is not read aloud: stress, sounds of names, names
/// in other languages and what templates have left empty.
pub fn clean(text: &str) -> String {
    let mut s: String = text
        .chars()
        .filter(|c| {
            !matches!(
                c,
                '\u{301}' | '\u{300}' | '\u{ad}' | '\u{200b}' | '\u{200e}'
            )
        })
        .map(|c| {
            if c == '\u{a0}' || c == '\u{202f}' {
                ' '
            } else {
                c
            }
        })
        .collect();
    // From the end, so that what stands before does not move.
    let mut open = Vec::new();
    let mut pairs = Vec::new();
    for (i, c) in s.char_indices() {
        match c {
            '(' => open.push(i),
            ')' => {
                if let Some(from) = open.pop()
                    && open.is_empty()
                {
                    pairs.push((from, i));
                }
            }
            _ => {}
        }
    }
    for (from, to) in pairs.into_iter().rev() {
        if let Some(new) = bracket(&s[from + 1..to]) {
            let new = if new.is_empty() {
                String::new()
            } else {
                format!("({new})")
            };
            s.replace_range(from..=to, &new);
        }
    }
    let mut out = String::with_capacity(s.len());
    for line in s.lines() {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if !line.is_empty() {
            out += &line;
            out.push('\n');
        }
    }
    for (a, b) in [
        (" ,", ","),
        (" .", "."),
        (" ;", ";"),
        (" :", ":"),
        ("( ", "("),
        (" )", ")"),
    ] {
        out = out.replace(a, b);
    }
    out.trim().to_owned()
}

/// What to leave of a bracket; `None`: all of it.
fn bracket(inner: &str) -> Option<String> {
    const FOREIGN: &[&str] = &[
        "МФА",
        "[",
        "англ.",
        "лат.",
        "нем.",
        "фр.",
        "каз.",
        "греч.",
        "араб.",
        "тур.",
        "исп.",
        "итал.",
        "ит.",
        "порт.",
        "кит.",
        "яп.",
        "перс.",
        "узб.",
        "кирг.",
        "укр.",
        "белор.",
        "польск.",
        "IPA",
        "Arabic:",
        "Greek:",
        "Latin:",
        "French:",
        "German:",
        "Russian:",
        "Kazakh:",
        "Chinese:",
        "Japanese:",
        "Turkish:",
        "Spanish:",
        "listen",
        "pronounced",
        "romanized",
        "ағыл.",
        "орыс.",
        "өзб.",
        "/",
        "др.-",
        "монг.",
        "кор.",
        "хинди",
        "санскр.",
        "ивр.",
        "груз.",
        "арм.",
    ];
    if inner.trim().trim_matches([',', ';', ' ']).is_empty() {
        return Some(String::new());
    }
    let foreign = |p: &str| FOREIGN.iter().any(|f| p.contains(f));
    if !foreign(inner) {
        return None;
    }
    let good: Vec<&str> = inner
        .split(';')
        .map(str::trim)
        .filter(|p| !foreign(p) && p.chars().any(|c| c.is_ascii_digit()))
        .collect();
    Some(good.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_borrowed_word_loses_its_kazakh_ending() {
        for (w, name) in [
            ("телефонды", "телефон"),
            ("Американы", "Америка"),
            ("Африкада", "Африка"),
            ("Қазақстанда", "Қазақстан"),
        ] {
            assert_eq!(stem_kk(w), stem(name), "{w}");
        }
    }

    #[test]
    fn a_word_has_the_same_stem_in_its_cases() {
        for list in [
            &["Австралия", "Австралии", "Австралию", "Австралией"][..],
            &["Турция", "Турции", "Турцию"],
            &["Алматы"],
            &["река", "реки", "реке", "рекой"],
            &["Каспийское", "Каспийском", "Каспийского"],
            &["Қазақстан", "Қазақстанның", "Қазақстанда"],
            &["river", "rivers"],
        ] {
            let first = stem(list[0]);
            for w in list {
                assert_eq!(stem(w), first, "{w}");
            }
        }
    }

    #[test]
    fn sentences_do_not_end_at_short_words() {
        let s = sentences(
            "Основан в 1854 г. русскими. Население — 2 млн. чел. в 2020 г. А. С. Пушкин был тут.",
        );
        assert_eq!(s.len(), 2, "{s:?}");
    }

    #[test]
    fn brackets_keep_dates_and_lose_sounds() {
        assert_eq!(
            clean("Ту́рция (тур. Türkiye [ˈtyr̝cije]), официально"),
            "Турция, официально"
        );
        assert_eq!(
            clean("Абай (каз. Абай; 1845, Жидебай — 1904) — поэт"),
            "Абай (1845, Жидебай — 1904) — поэт"
        );
        assert_eq!(clean("Азии (97 %) и"), "Азии (97 %) и");
    }
}
