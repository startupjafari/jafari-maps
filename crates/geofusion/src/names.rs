//! Are two names the same name? Kazakh, Russian and English spellings of one
//! word share a Latin skeleton; words that only say what kind of thing it is
//! weigh little; different numbers mean different places.

/// Words that name a kind, a legal form or a place around, and so prove
/// little. Words of one line mean the same; they are compared as skeletons.
const WEAK: &[&str] = &[
    "тоо жшс ип ао ақ оо кх рго ltd llp llc inc",
    "кгу кгп гкп гккп гу кгкп",
    "company компания",
    "group групп группа",
    "магазин дүкен дүкені shop store",
    "маркет market минимаркет супермаркет supermarket",
    "центр орталық орталығы center centre",
    "торговый сауда trade trading",
    "үйі дом house",
    "тц трц тд mall plaza",
    "бц",
    "кафе cafe",
    "ресторан restaurant мейрамхана мейрамханасы",
    "пиццерия пиццерий pizzeria пицца pizza",
    "сеть желісі chain",
    "bar бар lounge лаунж паб pub",
    "кофейня coffee кофе кофехана",
    "столовая асхана",
    "аптека дәріхана дәріханасы pharmacy",
    "bank банк банкі",
    "банкомат atm",
    "филиал branch отделение бөлімшесі",
    "офис office кеңсе",
    "гостиница отель hotel қонақүй қонақүйі",
    "хостел hostel",
    "апартаменты apartments apartment",
    "школа мектеп мектебі school",
    "гимназия gymnasium гимназиясы",
    "лицей lyceum лицейі",
    "детский балалар балабақша балабақшасы kindergarten ясли бөбекжай",
    "сад бақша garden",
    "университет university университеті",
    "институт institute институты",
    "колледж college колледжі",
    "больница hospital аурухана ауруханасы",
    "клиника clinic клиникасы поликлиника емхана емханасы",
    "медицинский медцентр medical",
    "стоматология dental стоматологиялық стоматологическая",
    "салон salon",
    "beauty красоты сұлулық",
    "студия studio",
    "автомойка carwash",
    "service сервис services автосервис",
    "азс gas station заправка",
    "парк park саябақ саябағы",
    "мечеть мешіт мешіті mosque",
    "церковь church храм",
    "музей museum мұражай мұражайы",
    "театр theatre theater театры",
    "город қала қаласы city",
    "область облысы region",
    "район ауданы district",
    "улица көшесі street ул проспект даңғылы avenue ave пр микрорайон мкр переулок пер тұйығы",
    "батыр батыра batyr",
    "академик академика генерал генерала",
    "имени им атындағы named",
    "the of in and и в на при для №",
    "номер number no",
    "автовокзал вокзал автостанция автобекет станция station",
    "казахстан қазақстан kazakhstan рк kz kaz",
    "республика республикасы republic республиканский республикалық",
    "алматы almaty",
    "астана astana",
    "шымкент shymkent",
    "караганда қарағанды karaganda",
    "актобе ақтөбе aktobe",
    "атырау atyrau",
    "уральск орал uralsk",
    "актау ақтау aktau",
    "костанай қостанай kostanay",
    "павлодар pavlodar",
    "семей semey",
    "тараз taraz",
    "петропавловск petropavlovsk",
    "кокшетау көкшетау kokshetau",
    "туркестан түркістан turkistan",
    "кызылорда қызылорда kyzylorda",
    "талдыкорган талдықорған taldykorgan",
    "усть каменогорск өскемен",
    "акимат әкімдігі әкімдік akimat",
    "городской қалалық областной облыстық районный аудандық",
    "государственный мемлекеттік государственное коммунальное коммуналдық",
    "национальный ұлттық national",
];

/// The first word of the line of `word`, if it is a weak one.
fn weak(word: &str) -> Option<&'static str> {
    use std::collections::HashMap;
    use std::sync::LazyLock;
    static ALL: LazyLock<HashMap<String, &str>> = LazyLock::new(|| {
        let mut all = HashMap::new();
        for line in WEAK {
            let first = line.split(' ').next().unwrap_or_default();
            for w in line.split(' ').map(skeleton).filter(|w| !w.is_empty()) {
                all.entry(w).or_insert(first);
            }
        }
        all
    });
    // Single letters are initials.
    ALL.get(word).copied().or((word.len() < 2).then_some(""))
}

/// A lower-case word reduced to Latin letters and digits so that usual
/// romanisations of the Cyrillic and both Kazakh alphabets coincide:
/// «Қазыбек», "Kazybek" and "Qazybek" are all `kazibek`.
pub fn skeleton(word: &str) -> String {
    let c: Vec<char> = word.chars().flat_map(char::to_lowercase).collect();
    let mut out = String::with_capacity(c.len() + 2);
    let mut i = 0;
    while i < c.len() {
        let rest = &c[i..];
        let two = rest.get(..2).map(|p| (p[0], p[1]));
        let (n, s) = match two {
            _ if rest.starts_with(&['s', 'h', 'c', 'h']) => (4, "w"),
            Some(('s', 'h')) => (2, "w"),
            Some(('z', 'h') | ('d', 'j') | ('д', 'ж')) => (2, "j"),
            Some(('k', 'h')) => (2, "h"),
            Some(('c', 'h')) => (2, "c"),
            Some(('p', 'h')) => (2, "f"),
            Some(('c', 'k')) => (2, "k"),
            Some(('t', 's')) => (2, "ts"),
            Some(('y' | 'j' | 'i', 'a')) => (2, "ia"),
            Some(('y' | 'j', 'u')) => (2, "iu"),
            Some(('y', 'e' | 'o') | ('й', 'е')) => (2, "e"),
            _ => (1, letter(c[i], rest.get(1).copied())),
        };
        // Doubled letters are the most common difference of spelling, but
        // doubled digits are another number.
        for ch in s.chars() {
            if ch.is_ascii_digit() || !out.ends_with(ch) {
                out.push(ch);
            }
        }
        if s.is_empty() && c[i].is_alphanumeric() && !matches!(c[i], 'ь' | 'ъ') {
            out.push(c[i]); // another script stays as it is
        }
        i += n;
    }
    out
}

fn letter(c: char, next: Option<char>) -> &'static str {
    match c {
        'а' | 'ә' | 'a' | 'ä' | 'á' | 'à' | 'â' | 'ã' | 'å' | 'ā' => "a",
        'б' | 'b' => "b",
        'в' | 'v' => "v",
        'г' | 'ғ' | 'g' | 'ğ' | 'ǵ' => "g",
        'д' | 'd' => "d",
        'е' | 'ё' | 'э' | 'є' | 'e' | 'é' | 'è' | 'ê' | 'ë' => "e",
        'ж' | 'j' => "j",
        'з' | 'z' | 'ž' => "z",
        'и' | 'й' | 'ы' | 'і' | 'ї' | 'i' | 'y' | 'ı' | 'í' | 'î' | 'ï' | 'ý' | 'ī' => {
            "i"
        }
        'к' | 'қ' | 'k' | 'q' => "k",
        'л' | 'l' | 'ł' => "l",
        'м' | 'm' => "m",
        'н' | 'ң' | 'n' | 'ñ' | 'ń' => "n",
        'о' | 'ө' | 'o' | 'ö' | 'ó' | 'ô' | 'õ' | 'ø' => "o",
        'п' | 'p' => "p",
        'р' | 'r' => "r",
        'с' | 's' | 'ß' => "s",
        'т' | 't' => "t",
        'у' | 'ұ' | 'ү' | 'ў' | 'u' | 'ü' | 'ū' | 'ú' | 'û' | 'w' => "u",
        'ф' | 'f' => "f",
        'х' | 'һ' | 'h' => "h",
        'x' => "ks",
        'ц' => "ts",
        'ч' | 'ç' | 'č' => "c",
        'ш' | 'щ' | 'ş' | 'š' => "w",
        'c' if matches!(next, Some('e' | 'i' | 'y')) => "s",
        'c' => "k",
        'ю' => "iu",
        'я' => "ia",
        '0'..='9' => {
            const DIGITS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
            DIGITS[c as usize - '0' as usize]
        }
        _ => "",
    }
}

/// The name of a settlement in any spelling, without words like «город»:
/// equal keys mean the same name.
pub fn settlement_key(name: &str) -> String {
    let words = name.split(|c: char| !c.is_alphanumeric()).map(skeleton);
    words
        .filter(|w| !matches!(weak(w), Some("город" | "область" | "район" | "казахстан")))
        .collect()
}

/// A name taken apart once, compared many times.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Name {
    strong: Vec<String>,
    /// What kind of place, one word for every language.
    weak: Vec<&'static str>,
    numbers: Vec<String>,
    /// Strong words in their own order without spaces.
    joined: String,
}

impl Name {
    /// `None` when there is nothing to compare.
    pub fn new(text: &str) -> Option<Self> {
        let mut out = Self::default();
        let mut word = String::new();
        let mut put = |w: &mut String| {
            if w.is_empty() {
                return;
            }
            if w.bytes().all(|b| b.is_ascii_digit()) {
                let n = w.trim_start_matches('0');
                out.numbers
                    .push(if n.is_empty() { "0" } else { n }.to_owned());
            } else {
                let s = skeleton(w);
                match weak(&s) {
                    Some(w) => out.weak.push(w),
                    None => {
                        out.joined.push_str(&s);
                        out.strong.push(s);
                    }
                }
            }
            w.clear();
        };
        let mut digits = false;
        for c in text.chars() {
            if matches!(c, '\'' | '’' | '‘' | 'ʼ' | '`' | '\u{300}'..='\u{36f}') {
                continue; // "McDonald's" is one word
            }
            let d = c.is_ascii_digit();
            if !c.is_alphanumeric() || (d != digits && !word.is_empty()) {
                put(&mut word);
            }
            if c.is_alphanumeric() {
                word.push(c);
            }
            digits = d;
        }
        put(&mut word);
        // "Magnum" and "Magnum Cash&Carry Magnum" have the word once.
        for list in [&mut out.strong, &mut out.numbers] {
            list.sort_unstable();
            list.dedup();
        }
        out.weak.sort_unstable();
        out.weak.dedup();
        let empty = out.strong.is_empty() && out.weak.is_empty() && out.numbers.is_empty();
        (!empty).then_some(out)
    }

    /// Says only what kind of place it is: «Аптека», "Coffee shop".
    pub fn is_generic(&self) -> bool {
        self.strong.is_empty() && self.numbers.is_empty()
    }
}

/// How much two words have in common, 0 to 1.
fn word(a: &str, b: &str) -> f32 {
    if a == b {
        return 1.0;
    }
    let (short, long) = if a.len() < b.len() { (a, b) } else { (b, a) };
    // Endings: «Абая» and «Абай», «Алматинская» and «Алматинский».
    let common = short
        .bytes()
        .zip(long.bytes())
        .take_while(|(x, y)| x == y)
        .count();
    // «Адил» is not «Адилет»: short words have short endings.
    let ending = if short.len() <= 5 { 1 } else { 4 };
    if common >= 4 && common + 2 >= short.len() && long.len() - common <= ending {
        return 0.9;
    }
    let allowed = match short.len() {
        0..=5 => 0,
        6..=8 => 1,
        _ => 2,
    };
    // «Береке» and «Мереке» are different words: a first letter is rarely lost.
    if allowed > 0
        && short.as_bytes()[0] == long.as_bytes()[0]
        && distance(short.as_bytes(), long.as_bytes(), allowed).is_some()
    {
        return 0.85;
    }
    0.0
}

/// Levenshtein distance if it is at most `max`.
fn distance(a: &[u8], b: &[u8], max: usize) -> Option<usize> {
    if a.len().abs_diff(b.len()) > max {
        return None;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut left_up = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let v = (left_up + usize::from(x != y))
                .min(row[j] + 1)
                .min(row[j + 1] + 1);
            left_up = std::mem::replace(&mut row[j + 1], v);
        }
        if row.iter().all(|v| *v > max) {
            return None;
        }
    }
    Some(row[b.len()]).filter(|d| *d <= max)
}

/// Sum of the best partners of the words of `a` in `b`, each used once.
fn shared(a: &[String], b: &[String]) -> f32 {
    let mut free: Vec<&String> = b.iter().collect();
    let mut sum = 0.0;
    for w in a {
        let best = free
            .iter()
            .enumerate()
            .map(|(i, f)| (word(w, f), i))
            .max_by(|x, y| x.0.total_cmp(&y.0));
        if let Some((s, i)) = best.filter(|b| b.0 > 0.0) {
            sum += s;
            free.swap_remove(i);
        }
    }
    sum
}

/// Similarity of two names, 0 to 1. Names that only say the kind of a place
/// are never more alike than 0.5: two pharmacies are not one pharmacy.
pub fn similarity(a: &Name, b: &Name) -> f32 {
    if !a.numbers.is_empty() && !b.numbers.is_empty() {
        let common = a.numbers.iter().any(|n| b.numbers.contains(n));
        if !common {
            return 0.0; // School 15 is not school 16.
        }
    }
    if a == b {
        return if a.is_generic() { 0.5 } else { 1.0 };
    }
    if a.strong.is_empty() || b.strong.is_empty() {
        let numbers = !a.numbers.is_empty() && a.numbers == b.numbers;
        let kind = a.weak.iter().any(|w| !w.is_empty() && b.weak.contains(w));
        return match (a.strong.is_empty() && b.strong.is_empty(), numbers, kind) {
            (true, true, true) => 0.9, // «Школа № 15», "School 15"
            (true, true, false) => 0.6,
            (true, false, true) if a.numbers.is_empty() && b.numbers.is_empty() => 0.5,
            (true, false, true) => 0.3,
            _ => 0.0,
        };
    }
    let (na, nb) = (a.strong.len() as f32, b.strong.len() as f32);
    let common = shared(&a.strong, &b.strong);
    // «Толе би» and «Толеби», "KFC" and "K F C".
    if common < na.min(nb) {
        let (x, y) = (&a.joined, &b.joined);
        if x.len() >= 4 && word(x, y) > 0.0 {
            return 0.95 * word(x, y) - one_number(a, b);
        }
    }
    let dice = 2.0 * common / (na + nb);
    // All of the shorter name inside of the longer one: "Magnum" and
    // "Magnum Cash&Carry". Weaker the more is left over.
    let inside = common / na.min(nb);
    let left = (na - nb).abs();
    let score = dice.max(inside * (0.85 - 0.08 * left).max(0.5));
    // Names shared by chance: single short words in long names.
    (score - one_number(a, b)).max(0.0)
}

fn one_number(a: &Name, b: &Name) -> f32 {
    if a.numbers.is_empty() != b.numbers.is_empty() {
        0.1
    } else {
        0.0
    }
}

/// Best similarity among all names of two objects.
pub fn best(a: &[Name], b: &[Name]) -> f32 {
    a.iter()
        .flat_map(|x| b.iter().map(|y| similarity(x, y)))
        .fold(0.0, f32::max)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sim(a: &str, b: &str) -> f32 {
        similarity(&Name::new(a).unwrap(), &Name::new(b).unwrap())
    }

    #[test]
    fn spellings_of_one_name() {
        for (a, b) in [
            ("Рамстор", "Ramstore"),
            ("Қазыбек би", "Kazybek Bi"),
            ("Жеті қазына", "Zheti Qazyna"),
            ("Аптека Биосфера", "Биосфера"),
            ("Magnum", "Магнум"),
            ("McDonald's", "Mcdonalds"),
            ("Школа № 15", "School #15"),
            (
                "Абай атындағы опера және балет театры",
                "Абай атындағы Опера және Балет театры",
            ),
            ("Толеби", "Толе би"),
            ("ПЕСЧАННЫЙ 2 ПЕР", "2-й Песчаный переулок"),
            ("ПЕСЧАННЫЙ 2 ПЕР", "Песчанная 2 переулок"),
            ("КОЙКЕЛЬДЫ БАТЫРА", "Койгельды"),
            ("ТОО «Алма-Ата Сервис»", "Алма Ата Service"),
        ] {
            assert!(sim(a, b) >= 0.8, "{a} {b} {}", sim(a, b));
        }
    }

    #[test]
    fn different_places() {
        for (a, b) in [
            ("Школа № 15", "Школа № 16"),
            ("Кафе Арман", "Кафе Айгерим"),
            ("Halyk Bank", "Kaspi Bank"),
            ("Аптека", "Дәріхана Плюс"),
            ("Аптека Адил", "Адилет"),
            ("ТОО Alldata", "adata.kz"),
            ("ТОО Береке", "ТОО Мереке Групп"),
            ("Dostyk Plaza", "Esentai Mall"),
        ] {
            assert!(sim(a, b) < 0.6, "{a} {b} {}", sim(a, b));
        }
        assert!(sim("Аптека", "Pharmacy") <= 0.5);
        assert!(Name::new("Аптека").unwrap().is_generic());
        assert!(Name::new(" — ! ").is_none());
    }

    #[test]
    fn settlements_in_any_spelling() {
        assert_eq!(settlement_key("Aqtau Qalasy"), settlement_key("Актау"));
        assert_eq!(settlement_key("Сары-Агаш"), settlement_key("Сарыағаш"));
        assert_ne!(settlement_key("Кафе Актау"), settlement_key("Актау"));
    }

    #[test]
    fn is_symmetric_and_bounded() {
        let names = [
            "Абая 15",
            "ТОО Абай",
            "Abai Mall",
            "15",
            "北京",
            "a",
            "Кофе",
        ];
        for a in names {
            for b in names {
                let (x, y) = (sim(a, b), sim(b, a));
                assert!((x - y).abs() < 1e-6 && (0.0..=1.0).contains(&x), "{a} {b}");
            }
            assert!(sim(a, a) >= 0.5, "{a}");
        }
    }
}
