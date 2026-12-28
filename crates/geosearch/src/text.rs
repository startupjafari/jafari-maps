//! Text analysis for Kazakh, Russian and English.
//!
//! Every word gets two forms. `norm` is the lower-case word as written; it only
//! breaks ties. `key` is an ASCII skeleton in which Cyrillic, the old and new
//! Kazakh alphabets and the usual romanisations of one word coincide:
//! «Қазыбек», «Казыбек», "Kazybek" and "Qazybek" are all `kazibek`.

/// Longest key kept, in bytes. Longer words are cut the same way on both sides.
pub const MAX_KEY: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Kind {
    Street,
    Avenue,
    Lane,
    Boulevard,
    Highway,
    Square,
    Embankment,
    Passage,
    Microdistrict,
    City,
    Village,
    District,
    Region,
    /// "house", "дом": says that a number follows.
    House,
    /// Lakes and seas.
    Water,
    River,
    Peak,
    /// "корпус", "блок": joins the next part to the house number.
    Block,
    /// Words that only link other words.
    Stop,
    /// "рядом", "near me", «жақын».
    Near,
}

impl Kind {
    pub const fn bit(self) -> u32 {
        1 << self as u8
    }
    pub const STREETS: u32 = Self::Street.bit()
        | Self::Avenue.bit()
        | Self::Lane.bit()
        | Self::Boulevard.bit()
        | Self::Highway.bit()
        | Self::Square.bit()
        | Self::Embankment.bit()
        | Self::Passage.bit();
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub norm: String,
    /// Skeleton without the ending; this is what the dictionary holds.
    pub key: String,
    /// Starts with a digit.
    pub number: bool,
    pub kind: Option<Kind>,
    /// The character right before the word ('/' matters in house numbers).
    pub glue: char,
}

/// Words with a role in addresses, as normalised text.
const KINDS: &[(Kind, &str)] = &[
    (
        Kind::Street,
        "улица ул улицы көшесі көше көш кошеси коше кош ксі street str st kosesi koshesi köşesi koshe köşe",
    ),
    (
        Kind::Avenue,
        "проспект просп пр прт пркт даңғылы даңғыл даңғ дангылы дангыл данг длы avenue ave av prospekt prospekty dangyl prospect prospekti dangyly dañğyly",
    ),
    (
        Kind::Lane,
        "переулок пер прк тұйығы тұйық туйык туйыгы lane ln pereulok",
    ),
    (
        Kind::Boulevard,
        "бульвар бул бр бульвары boulevard blvd bulvar bulvary",
    ),
    (
        Kind::Highway,
        "шоссе ш шсе трасса тасжолы highway hwy road rd trassa shosse",
    ),
    (
        Kind::Square,
        "площадь пл алаңы алаң square sq ploshchad alany",
    ),
    (Kind::Embankment, "набережная наб жағалауы embankment"),
    (Kind::Passage, "проезд прд өткелі өтпежолы passage proezd"),
    (
        Kind::Microdistrict,
        "микрорайон мкр мкрн мкрайон мрн мн ықшамаудан ықшамауданы ықшам шағынаудан шағынауданы шағын мөлтекаудан мөлтекауданы мөлтек ша ма microdistrict mikrorayon mikroraion mkr mkrn microraion md массив жилмассив жм квартал quarter",
    ),
    (
        Kind::City,
        "город г гор қаласы қала каласы кала қ city town gorod qalasy kalasy",
    ),
    (
        Kind::Village,
        "село с аул ауыл ауылы поселок пос п пгт станица деревня кенті кент а village aul auyl auyly selo poselok",
    ),
    (
        Kind::District,
        "район рн ауданы аудан ауд district raion rayon audany",
    ),
    (
        Kind::Region,
        "область обл облысы облыс region oblast oblysy",
    ),
    (Kind::House, "дом д үй үйі house uy"),
    (
        Kind::Water,
        "озеро көлі көл lake водохранилище суқоймасы reservoir море теңізі теңіз sea ozero",
    ),
    (Kind::River, "река өзені өзен river реки"),
    (Kind::Peak, "пик гора шыңы шың тауы peak mount mountain"),
    (
        Kind::Block,
        "корпус корп к кор блок строение стр литер литера лит block building bldg",
    ),
    (
        Kind::Stop,
        "на в во и у по от до из the of in at on and to мен және бен пен угол уголок уг перекресток пересечение қиылысы қиылысында бұрышы бұрышында corner crossing intersection имени им атындағы ат",
    ),
    (
        Kind::Near,
        "рядом поблизости ближайший ближайшая ближайшее ближайшие около возле недалеко near nearby nearest me мной со мной жақын жақындағы жанында маңында маған",
    ),
];

fn kind_of(norm: &str) -> Option<Kind> {
    use std::collections::HashMap;
    use std::sync::LazyLock;
    static MAP: LazyLock<HashMap<&'static str, Kind>> = LazyLock::new(|| {
        KINDS
            .iter()
            .flat_map(|(k, words)| words.split(' ').map(move |w| (w, *k)))
            .collect()
    });
    MAP.get(norm).copied()
}

/// Lower case, precomposed й/ё, no other combining marks, ё → е, no stress
/// marks, apostrophes or soft hyphens.
pub fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\u{306}' if out.ends_with('и') => {
                out.pop();
                out.push('й');
            }
            '\u{300}'..='\u{36f}' | '\u{ad}' | '\'' | '’' | '‘' | 'ʼ' | '`' | '´' | 'ʹ' | 'ʻ' =>
                {}
            '\u{200b}'..='\u{200f}' | '\u{2060}' | '\u{feff}' => {}
            // Full-width forms.
            '\u{ff01}'..='\u{ff5e}' => out.extend(
                char::from_u32(c as u32 - 0xfee0)
                    .unwrap_or(' ')
                    .to_lowercase(),
            ),
            'İ' => out.push('i'),
            // Arabic: vowel signs and the filler are optional, and one
            // letter has several codes in Persian, Uyghur and Arabic.
            '\u{64b}'..='\u{65f}' | '\u{670}' | '\u{640}' => {}
            'أ' | 'إ' | 'آ' | 'ٱ' => out.push('ا'),
            'ي' | 'ى' => out.push('ی'),
            'ك' => out.push('ک'),
            'ة' => out.push('ه'),
            'ς' => out.push('σ'),
            'ά' | 'Ά' => out.push('α'),
            'έ' | 'Έ' => out.push('ε'),
            'ή' | 'Ή' => out.push('η'),
            'ί' | 'Ί' => out.push('ι'),
            'ό' | 'Ό' => out.push('ο'),
            'ύ' | 'Ύ' => out.push('υ'),
            'ώ' | 'Ώ' => out.push('ω'),
            'ϊ' | 'ΐ' | 'Ϊ' => out.push('ι'),
            'ϋ' | 'ΰ' | 'Ϋ' => out.push('υ'),
            c if is_mark(c) => {}
            c if !c.is_ascii() && digit(c).is_some() => out.extend(digit(c)),
            _ => out.extend(c.to_lowercase().map(|c| if c == 'ё' { 'е' } else { c })),
        }
    }
    out
}

/// Signs inside words that are not letters to Unicode and would cut a word in
/// two: Hebrew points, Thai and Lao tones, signs of Indian scripts for a
/// consonant without a vowel and for borrowed sounds.
fn is_mark(c: char) -> bool {
    matches!(c,
        '\u{591}'..='\u{5bd}' | '\u{5bf}'..='\u{5c2}' | '\u{5c4}'..='\u{5c7}' | '\u{5f3}' | '\u{5f4}'
        | '\u{e47}'..='\u{e4e}' | '\u{ec8}'..='\u{ecd}'
        | '\u{93c}' | '\u{94d}' | '\u{9bc}' | '\u{9cd}' | '\u{a3c}' | '\u{a4d}' | '\u{abc}' | '\u{acd}'
        | '\u{b3c}' | '\u{b4d}' | '\u{bcd}' | '\u{c4d}' | '\u{cbc}' | '\u{ccd}' | '\u{d4d}' | '\u{dca}'
        | '\u{1037}' | '\u{1039}' | '\u{103a}' | '\u{17c9}'..='\u{17d3}')
}

/// The digit that a decimal digit of another script stands for.
fn digit(c: char) -> Option<char> {
    const ZEROS: [u32; 14] = [
        0x660, 0x6f0, 0x966, 0x9e6, 0xa66, 0xae6, 0xb66, 0xbe6, 0xc66, 0xce6, 0xd66, 0xe50, 0x1040,
        0x17e0,
    ];
    let d = ZEROS
        .iter()
        .find_map(|z| (c as u32).checked_sub(*z).filter(|d| *d < 10))?;
    char::from_digit(d, 10)
}

/// A postcode in the form the index keeps it, "a05 e6k3" as "A05E6K3";
/// `None` for what cannot be one.
pub fn postcode(s: &str) -> Option<String> {
    let s: String = normalize(s)
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| match c.to_ascii_uppercase() {
            // Letters that look alike in Cyrillic.
            'а' => 'A',
            'в' => 'B',
            'е' => 'E',
            'к' => 'K',
            'м' => 'M',
            'н' => 'H',
            'о' => 'O',
            'р' => 'P',
            'с' => 'C',
            'т' => 'T',
            'у' => 'Y',
            'х' => 'X',
            c => c,
        })
        .collect();
    let digits = s.bytes().filter(u8::is_ascii_digit).count();
    let letters = s.bytes().filter(u8::is_ascii_uppercase).count();
    let whole = digits + letters == s.len();
    // Plain numbers of four digits and fewer are houses.
    (whole && s.len() <= 10 && digits >= 2 && s.len() >= 5).then_some(s)
}

/// Splits text into words and assigns roles.
pub fn tokenize(s: &str) -> Vec<Token> {
    let s = normalize(s);
    let mut out: Vec<Token> = Vec::new();
    let mut glue = ' ';
    let mut chars = s.char_indices().peekable();
    while let Some((start, c)) = chars.next() {
        if !c.is_alphanumeric() {
            glue = c;
            continue;
        }
        let digit = c.is_ascii_digit();
        let mut end = start + c.len_utf8();
        while let Some(&(i, c)) = chars.peek() {
            if !c.is_alphanumeric() || (!digit && c.is_ascii_digit()) {
                break;
            }
            end = i + c.len_utf8();
            chars.next();
        }
        push_word(&mut out, &s[start..end], glue);
        glue = '\0'; // "м36" continues without a separator
    }
    join_abbreviations(&mut out);
    out
}

fn token(word: &str, glue: char) -> Token {
    Token {
        key: stem(key(word)),
        number: word.starts_with(|c: char| c.is_ascii_digit()),
        kind: kind_of(word),
        norm: word.to_owned(),
        glue,
    }
}

fn push_word(out: &mut Vec<Token>, word: &str, glue: char) {
    let digits = word.bytes().take_while(u8::is_ascii_digit).count();
    let tail = &word[digits..];
    if digits > 0 && !tail.is_empty() {
        // "8мкр", "10корпус", "5й": a number and a separate word or an ending.
        if ORDINALS.contains(&tail) && tail.chars().count() > 1 {
            out.push(token(&word[..digits], glue));
            return;
        }
        if tail.chars().count() > 1 && !tail.contains(|c: char| c.is_ascii_digit()) {
            out.push(token(&word[..digits], glue));
            out.push(token(tail, '\0'));
            return;
        }
    }
    // "4-й", "5-ші": the ending adds nothing.
    if matches!(glue, '-' | '‑' | '–')
        && ORDINALS.contains(&word)
        && out.last().is_some_and(|t| t.number)
    {
        return;
    }
    out.push(token(word, glue));
}

const ORDINALS: &[&str] = &[
    "й", "я", "ый", "ой", "ий", "ая", "ые", "е", "го", "ші", "шы", "ыншы", "інші", "нші", "ншы",
    "st", "nd", "rd", "th",
];

/// "пр-т", "б-р", "ш/а", "тас жолы" become one word with a role.
fn join_abbreviations(out: &mut Vec<Token>) {
    let mut i = 0;
    while i + 1 < out.len() {
        let (a, b) = (&out[i], &out[i + 1]);
        let short = a.norm.chars().count() <= 3 && b.norm.chars().count() <= 5;
        let hyphen = matches!(b.glue, '-' | '‑' | '/' | '.') && short && !a.number && !b.number;
        let words = b.glue == ' '
            && matches!(
                (a.norm.as_str(), b.norm.as_str()),
                ("тас", "жолы")
                    | ("су", "қоймасы")
                    | ("ықшам" | "шағын" | "мөлтек", "аудан" | "ауданы" | "ауд")
            );
        if hyphen || words {
            let joined = format!("{}{}", a.norm, b.norm);
            if joined.chars().count() > 1 && kind_of(&joined).is_some() {
                out[i] = token(&joined, a.glue);
                out.remove(i + 1);
            }
        }
        i += 1;
    }
}

/// The ASCII skeleton of one normalised word.
pub fn key(word: &str) -> String {
    let new_kazakh = word.contains(['ä', 'ğ', 'ı', 'ñ', 'ö', 'q', 'ş', 'ū', 'ü']);
    let c: Vec<char> = word.chars().collect();
    let mut out = String::with_capacity(c.len() + 4);
    let mut i = 0;
    while i < c.len() {
        let rest = &c[i..];
        // Digraphs of romanisation, longest first.
        let two = |a, b| rest.len() > 1 && rest[0] == a && rest[1] == b;
        let (n, s) = if rest.starts_with(&['s', 'h', 'c', 'h']) {
            (4, "w")
        } else if two('s', 'h') {
            (2, "w")
        } else if two('z', 'h') || two('d', 'j') || two('д', 'ж') {
            (2, "j")
        } else if rest.starts_with(&['d', 'z', 'h']) {
            (3, "j")
        } else if two('k', 'h') {
            (2, "h")
        } else if two('c', 'h') {
            (2, "c")
        } else if two('p', 'h') {
            (2, "f")
        } else if two('c', 'k') {
            (2, "k")
        } else if two('y', 'e') || two('й', 'е') {
            (2, "e")
        } else {
            let next = rest.get(1).map(|c| match plain(*c) {
                Some(p) => char::from(p.as_bytes()[0]),
                None => *c,
            });
            (1, letter(c[i], next, new_kazakh))
        };
        if s.is_empty() && !c[i].is_ascii_alphanumeric() && !matches!(c[i], 'ь' | 'ъ') {
            // Another script: keep the character itself.
            out.push(c[i]);
        } else if s.is_empty() && c[i].is_ascii_digit() {
            out.push(c[i]);
        } else {
            for ch in s.chars() {
                // Doubled letters are the most common spelling difference.
                if !out.ends_with(ch) {
                    out.push(ch);
                }
            }
        }
        i += n;
    }
    if out.len() > MAX_KEY {
        let mut cut = MAX_KEY;
        while !out.is_char_boundary(cut) {
            cut -= 1;
        }
        out.truncate(cut);
    }
    out
}

/// Cuts the endings that differ between forms of one name: «Абая» — «Абай»,
/// «Рыскулова» — «Рысқұлов», «Алматинская» — «Алматинский». Takes a [`key`].
pub fn stem(mut key: String) -> String {
    const ADJECTIVE: [&str; 7] = ["skaia", "skogo", "skoi", "skoe", "skie", "ski", "skom"];
    if let Some(e) = ADJECTIVE.iter().find(|e| key.ends_with(**e))
        && key.len() >= e.len() + 3
    {
        key.truncate(key.len() - e.len() + 2);
        return key;
    }
    let b = key.as_bytes();
    let n = b.len();
    let vowel = |c: u8| b"aeiou".contains(&c);
    let cut = match b {
        [.., v, b'i', b'a'] if vowel(*v) && n >= 5 => 1, // abaia
        [.., c, b'i', b'a'] if c.is_ascii_lowercase() && !vowel(*c) && n >= 6 => 2, // gogolia
        [.., c, b'a'] if c.is_ascii_lowercase() && !vowel(*c) && n >= 5 => 1, // satpaeva
        _ => 0,
    };
    key.truncate(n - cut);
    key
}

/// The term of two words written as one: «Толе би» — «Толеби».
pub fn joined(a: &Token, b: &Token) -> String {
    stem(key(&format!("{}{}", a.norm, b.norm)))
}

fn letter(c: char, next: Option<char>, new_kazakh: bool) -> &'static str {
    match c {
        'а' | 'ә' | 'a' | 'ä' | 'á' | 'à' | 'â' | 'ã' | 'å' | 'ā' => "a",
        'б' | 'b' => "b",
        'в' | 'v' => "v",
        'г' | 'ғ' | 'g' | 'ğ' | 'ǵ' | 'ґ' => "g",
        'д' | 'd' => "d",
        'е' | 'э' | 'є' | 'e' | 'é' | 'è' | 'ê' | 'ë' | 'ē' => "e",
        'ж' | 'j' => "j",
        'з' | 'z' | 'ž' => "z",
        'и' | 'й' | 'ы' | 'і' | 'ї' | 'i' | 'y' | 'ı' | 'í' | 'ì' | 'î' | 'ï' | 'ý' | 'ī' => {
            "i"
        }
        'к' | 'қ' | 'k' | 'q' => "k",
        'л' | 'l' | 'ł' => "l",
        'м' | 'm' => "m",
        'н' | 'ң' | 'n' | 'ñ' | 'ń' | 'ŋ' => "n",
        'о' | 'ө' | 'o' | 'ö' | 'ó' | 'ò' | 'ô' | 'õ' | 'ø' | 'ō' => "o",
        'п' | 'p' => "p",
        'р' | 'r' => "r",
        'с' | 's' => "s",
        'т' | 't' => "t",
        'у' | 'ұ' | 'ү' | 'ў' | 'u' | 'ü' | 'ū' | 'ú' | 'ù' | 'û' | 'w' => "u",
        'ф' | 'f' => "f",
        'х' | 'һ' | 'h' => "h",
        'x' if new_kazakh => "h",
        'x' => "ks",
        'ц' => "ts",
        'ч' | 'ç' | 'č' => "c",
        'ш' | 'щ' | 'ş' | 'š' => "w",
        'c' if matches!(next, Some('e' | 'i' | 'y')) => "s",
        'c' => "k",
        'ß' => "s",
        'ю' => "iu",
        'я' => "ia",
        // One letter with two codes, a comma or a cedilla below.
        'ș' => "w",
        _ => match plain(c) {
            Some(p) if p.len() > 1 => p,
            Some(p) => letter(char::from(p.as_bytes()[0]), next, new_kazakh),
            None => "",
        },
    }
}

/// Latin letters with marks and joined ones by what people type for them.
const PLAIN: &[(&str, &str)] = &[
    ("a", "àáâãäåāăąǎǟǡǻȁȃȧḁạảấầẩẫậắằẳẵặə"),
    ("ae", "æǽǣ"),
    ("b", "ƀḃḅḇɓ"),
    ("c", "çćĉċčḉ"),
    ("d", "ðďđḋḍḏḑḓɖɗ"),
    ("e", "èéêëēĕėęěȅȇȩḕḗḙḛḝẹẻẽếềểễệɛ"),
    ("f", "ḟ"),
    ("g", "ĝğġģǧǵḡ"),
    ("h", "ĥħȟḣḥḧḩḫẖ"),
    ("i", "ìíîïĩīĭįıǐȉȋḭḯỉịɨ"),
    ("ij", "ĳ"),
    ("j", "ĵǰ"),
    ("k", "ķĸƙǩḱḳḵ"),
    ("l", "ĺļľŀłḷḹḻḽ"),
    ("m", "ḿṁṃ"),
    ("n", "ñńņňŋǹṅṇṉṋ"),
    ("o", "òóôõöøōŏőơǒǫǭǿȍȏȫȭȯȱṍṏṑṓọỏốồổỗộớờởỡợɔ"),
    ("oe", "œ"),
    ("p", "ṕṗ"),
    ("r", "ŕŗřȑȓṙṛṝṟ"),
    ("s", "śŝşšșṡṣṥṧṩ"),
    ("ss", "ß"),
    ("t", "ţťŧțṫṭṯṱẗ"),
    ("th", "þ"),
    ("u", "ùúûüũūŭůűųưǔǖǘǚǜȕȗṳṵṷṹṻụủứừửữựʉ"),
    ("v", "ṽṿ"),
    ("w", "ŵẁẃẅẇẉẘ"),
    ("x", "ẋẍ"),
    ("y", "ýÿŷƴȳẏẙỳỵỷỹ"),
    ("z", "źżžẑẓẕ"),
];

fn plain(c: char) -> Option<&'static str> {
    use std::collections::HashMap;
    use std::sync::LazyLock;
    static MAP: LazyLock<HashMap<char, &'static str>> = LazyLock::new(|| {
        let all = PLAIN.iter();
        all.flat_map(|(p, l)| l.chars().map(move |c| (c, *p)))
            .collect()
    });
    // Everything else is decided without the table: most text is Cyrillic.
    let latin = matches!(c as u32, 0xdf..=0x24f | 0x253..=0x289 | 0x1e00..=0x1eff);
    latin.then(|| MAP.get(&c).copied()).flatten()
}

/// The key of a normalised word typed without marks on Latin letters, if it
/// differs from [`key`]: «Şişli» is `wiwli` by its sound, but "Sisli" on a
/// keyboard that has no ş. Not a [`stem`] yet.
pub fn plain_key(word: &str) -> Option<String> {
    if !word.contains(|c| plain(c).is_some()) {
        return None;
    }
    let mut bare = String::with_capacity(word.len());
    for c in word.chars() {
        match plain(c) {
            Some(p) => bare.push_str(p),
            None => bare.push(c),
        }
    }
    Some(key(&bare)).filter(|k| *k != key(word))
}

/// The name split into its own words and address roles.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Name {
    pub words: Vec<Token>,
    /// [`Kind::bit`] of the role words.
    pub kinds: u32,
}

/// Analyses an object name. Role words ("улица") are taken out unless there
/// is nothing else, as in a shop called «Проспект».
pub fn analyze(name: &str) -> Name {
    let all = tokenize(name);
    let mut out = Name::default();
    let last = all.len().wrapping_sub(1);
    for (i, t) in all.iter().enumerate() {
        match t.kind {
            // Single letters are roles only as abbreviations at the edges;
            // inside a name they are initials.
            Some(k) if t.norm.chars().count() > 1 || (i == 0 && last > 0) => out.kinds |= k.bit(),
            _ => out.words.push(t.clone()),
        }
    }
    if out.words.is_empty() {
        out.words = all;
        out.kinds = 0;
    }
    out
}

impl Name {
    /// Identity of a street name inside one town.
    pub fn identity(&self) -> String {
        let mut s = self.content();
        // "Абая" and "улица Абая" are the same; "проспект Абая" is not.
        let k = self.kinds & Kind::STREETS & !Kind::Street.bit()
            | self.kinds & Kind::Microdistrict.bit();
        s.push('|');
        s.push_str(&k.to_string());
        s
    }

    /// Only the own words, without roles.
    pub fn content(&self) -> String {
        let w: Vec<_> = self.words.iter().map(|t| t.key.as_str()).collect();
        w.join(" ")
    }
}

/// A house number in comparable form.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct HouseNumber {
    pub lead: u32,
    /// Remaining parts: letters or numbers; the separator is not kept.
    pub parts: Vec<String>,
}

impl HouseNumber {
    /// Reads "10", "10/2", "10к2", "10 корпус 2", "10А", "10-А", "10 блок Б".
    pub fn parse(s: &str) -> Option<Self> {
        let s = normalize(s);
        let mut runs: Vec<String> = Vec::new();
        let mut digit = None;
        for c in s.chars() {
            if !c.is_alphanumeric() {
                digit = None;
                continue;
            }
            let d = Some(c.is_ascii_digit());
            match runs.last_mut() {
                Some(r) if digit == d => r.push(c),
                _ => runs.push(c.into()),
            }
            digit = d;
        }
        // "дом 10", "№10": skip role words in front of the number.
        let first = runs.iter().position(|r| r.as_bytes()[0].is_ascii_digit())?;
        let mut parts = Vec::new();
        match &runs[..first] {
            [] => {}
            [r] if kind_of(r) == Some(Kind::House) || r == "n" => {}
            // "С1715": the letter is part of the number.
            [r] if r.chars().count() == 1 => parts.push(format!("^{}", house_letter(r))),
            _ => return None,
        }
        let lead = runs[first].parse().ok()?;
        let tail = &runs[first + 1..];
        for (i, r) in tail.iter().enumerate() {
            // "к" joins a number: "10к2"; alone it is a letter: "10К".
            if i + 1 < tail.len() && kind_of(r) == Some(Kind::Block) {
                continue;
            }
            parts.push(match r.as_bytes()[0].is_ascii_digit() {
                true => r.trim_start_matches('0').to_owned(),
                false => house_letter(r),
            });
        }
        Some(Self { lead, parts })
    }
}

/// "10C" and "10С" look the same and mean the same.
fn house_letter(s: &str) -> String {
    if s == "c" { "s".into() } else { key(s) }
}

/// The same keys pressed with the other keyboard layout, if that changes the
/// text: "fkvfns" → «алматы», «фдьфен» → "almaty".
pub fn other_layout(s: &str) -> Option<String> {
    let s = s.to_lowercase();
    let cyrillic = s.chars().filter(|c| ('а'..='я').contains(c)).count();
    let latin = s.chars().filter(char::is_ascii_lowercase).count();
    if (cyrillic == 0) == (latin == 0) {
        return None; // both or none
    }
    Some(s.chars().map(|c| swap_key(c, latin > 0)).collect())
}

/// The character on the same key of the Russian or the English layout.
fn swap_key(c: char, to_cyrillic: bool) -> char {
    const LAT: &str = "`qwertyuiop[]asdfghjkl;'zxcvbnm,./";
    const CYR: &str = "ёйцукенгшщзхъфывапролджэячсмитьбю.";
    let (from, to) = if to_cyrillic { (LAT, CYR) } else { (CYR, LAT) };
    let i = from.chars().position(|f| f == c);
    i.and_then(|i| to.chars().nth(i)).unwrap_or(c)
}

/// Kazakh letters that take the digit row of the keyboard.
const DIGIT_ROW: [(char, char); 9] = [
    ('2', 'ә'),
    ('3', 'і'),
    ('4', 'ң'),
    ('5', 'ғ'),
    ('8', 'ү'),
    ('9', 'ұ'),
    ('0', 'қ'),
    ('-', 'ө'),
    ('=', 'һ'),
];

/// A digit of the Kazakh row with letters on both sides.
pub fn digit_inside_word(s: &str) -> bool {
    let c: Vec<char> = s.chars().collect();
    c.windows(3).any(|w| {
        w[0].is_alphabetic() && w[2].is_alphabetic() && matches!(w[1], '0' | '2'..='5' | '8' | '9')
    })
}

/// The digit row pressed with the Kazakh layout off: "т95ыртас" or
/// "n95shnfc" → «тұғыртас»; and with it on: «абая әғ» → «абая 25».
pub fn kazakh_layout(s: &str) -> Option<String> {
    let s = s.to_lowercase();
    let latin = s.contains(|c: char| c.is_ascii_lowercase());
    let letter = |c: char| c.is_alphabetic();
    let typed = |c: char| DIGIT_ROW.iter().find(|p| p.0 == c).map(|p| p.1);
    let meant = |c: char| match c {
        '"' => Some('1'),
        ',' => Some('6'),
        '.' => Some('7'),
        _ => DIGIT_ROW.iter().find(|p| p.1 == c).map(|p| p.0),
    };
    let mut changed = false;
    let words: Vec<String> = s
        .split_whitespace()
        .map(|w| {
            // "10/2", "20а" and plain numbers stay: they hold no letters or
            // digits without a Kazakh letter.
            let is_word = w.contains(letter) && !w.contains(['1', '6', '7']);
            if w.contains(letter) && w.chars().all(|c| meant(c).is_some()) {
                changed = true;
                return w.chars().filter_map(meant).collect();
            }
            let w: String = match is_word && w.contains(|c| typed(c).is_some()) {
                true => {
                    changed = true;
                    w.chars().map(|c| typed(c).unwrap_or(c)).collect()
                }
                false => w.to_owned(),
            };
            match latin && w.contains(letter) {
                true => w.chars().map(|c| swap_key(c, true)).collect(),
                false => w,
            }
        })
        .collect();
    changed.then(|| words.join(" "))
}

/// Optimal string alignment distance, at most `max` (`None` when larger).
pub fn distance(a: &[u8], b: &[u8], max: u8) -> Option<u8> {
    if a.len().abs_diff(b.len()) > max as usize || a.len() > MAX_KEY || b.len() > MAX_KEY {
        return None;
    }
    let mut rows = [[0u8; MAX_KEY + 1]; 3];
    for (j, v) in rows[0].iter_mut().enumerate() {
        *v = j as u8;
    }
    for i in 1..=a.len() {
        let (cur, p1, p2) = (i % 3, (i + 2) % 3, (i + 1) % 3);
        rows[cur][0] = i as u8;
        let mut best = i as u8;
        for j in 1..=b.len() {
            let sub = rows[p1][j - 1] + u8::from(a[i - 1] != b[j - 1]);
            let mut v = sub.min(rows[p1][j] + 1).min(rows[cur][j - 1] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(rows[p2][j - 2] + 1);
            }
            rows[cur][j] = v;
            best = best.min(v);
        }
        if best > max {
            return None;
        }
    }
    Some(rows[a.len() % 3][b.len()]).filter(|d| *d <= max)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(s: &str) -> String {
        analyze(s).content()
    }

    #[test]
    fn spellings_of_one_name_share_a_key() {
        for group in [
            &[
                "Қазыбек би",
                "Казыбек би",
                "Kazybek bi",
                "Qazybek bi",
                "ҚАЗЫБЕК БИ көшесі",
            ][..],
            &[
                "Алматы",
                "Almaty",
                "алматы қаласы",
                "г. Алматы",
                "Almaty city",
                "г.Алматы",
            ],
            &["Шымкент", "Shymkent", "Şymkent"],
            &["Щучинск", "Shchuchinsk"],
            &["Жамбыл", "Zhambyl", "Jambyl"],
            &[
                "Бөгенбай батыр",
                "Богенбай батыр",
                "Bogenbay Batyr",
                "Bögenbai batyr",
            ],
            &["Әл-Фараби", "Аль-Фараби", "Al-Farabi", "Al Farabi ave"],
            &["Есіл", "Есиль", "Yesil", "Esil"],
            &["Королёва", "Королева", "Koroleva"],
            &["улица Абая", "Абай көшесі", "Abay street", "Abai"],
            &["улица Рыскулова", "Рысқұлов көшесі", "Ryskulov"],
            &["улица Гоголя", "Гоголь көшесі"],
            &["Алматинская область", "Алматинский район"],
            &["улица Сатпаева", "Сатпаев"],
            &["кофе", "coffee", "Coffe"],
            &["Астана", "Astana", "АСТАНА"],
        ] {
            for s in group {
                assert_eq!(keys(s), keys(group[0]), "{s}");
            }
        }
        // й written as и + combining breve.
        assert_eq!(normalize("Абаи\u{306}"), "абай");
    }

    #[test]
    fn latin_letters_with_marks() {
        for group in [
            &["Győr", "Gyor", "GYŐR", "Gyo\u{30b}r"][..],
            &["Fertőrákos", "Fertorakos"],
            &["Częstochowa", "Czestochowa"],
            &["Łódź", "Lodz"],
            &["Gdańsk", "Gdansk"],
            &["Kraków", "Krakow"],
            &["Świętochłowice", "Swietochlowice"],
            &["Žďár", "Zdar"],
            &["Ústí", "Usti"],
            &["Brașov", "Braşov"],
            &["Bistrița", "Bistriţa", "Bistrita"],
            &["Đà Nẵng", "Da Nang"],
            &["Huế", "Hue"],
            &["Thủ Đức", "Thu Duc"],
            &["Ørsted", "Orsted"],
            &["Århus", "Aarhus"],
            &["Ærø", "Aero"],
            &["Þingvellir", "Thingvellir"],
            &["Ísafjörður", "Isafjordur"],
            &["Straße", "Strasse"],
            &["Ħamrun", "Hamrun"],
            &["Ŵern", "Wern"],
            &["Jūrmala", "Jurmala"],
            &["Ķegums", "Kegums"],
            &["Cēsis", "Cesis"],
            &["Klaipėda", "Klaipeda"],
            &["Põlva", "Polva"],
            &["Cévennes", "Cevennes"],
            &["Gəncə", "Ganca"],
        ] {
            for s in group {
                assert_eq!(keys(s), keys(group[0]), "{s}");
            }
        }
        // By sound and as typed on another keyboard.
        for (name, typed) in [
            ("Şişli", "Sisli"),
            ("Čačak", "Cacak"),
            ("Šiauliai", "Siauliai"),
            ("Timișoara", "Timisoara"),
            ("Besançon", "Besancon"),
        ] {
            let bare = plain_key(&normalize(name)).map(stem);
            assert_eq!(bare.as_deref(), Some(keys(typed).as_str()), "{name}");
        }
        for same in ["Алматы", "Қарағанды", "Almaty", "Gdańsk", "Ürjar"] {
            assert_eq!(plain_key(&normalize(same)), None, "{same}");
        }
        // Nothing of another script turns into Latin.
        assert_eq!(keys("Αθήνα"), "αθηνα");
        assert_eq!(normalize("ΰΐ"), "υι");
    }

    #[test]
    fn words_of_other_scripts_stay_whole() {
        for (s, n) in [
            ("東京都", 1),
            ("เชียงใหม่", 1),
            ("दिल्ली", 1),
            ("יְרוּשָׁלַיִם", 1),
            ("القاهرة", 1),
            ("ঢাকা", 1),
            ("Νέα Σμύρνη", 2),
        ] {
            assert_eq!(tokenize(s).len(), n, "{s}");
        }
        // Without the signs that many leave out.
        assert_eq!(keys("יְרוּשָׁלַיִם"), keys("ירושלים"));
        assert_eq!(HouseNumber::parse("٢٣"), HouseNumber::parse("23"));
        assert_eq!(HouseNumber::parse("१२/२"), HouseNumber::parse("12/2"));
    }

    #[test]
    fn address_words() {
        let k = |s: &str| analyze(s).kinds;
        assert_eq!(k("пр-т Абая"), Kind::Avenue.bit());
        assert_eq!(k("пр. Абая"), Kind::Avenue.bit());
        assert_eq!(k("Абай даңғ."), Kind::Avenue.bit());
        assert_eq!(k("Абай көш."), Kind::Street.bit());
        assert_eq!(k("8 ықшам аудан"), Kind::Microdistrict.bit());
        assert_eq!(k("8мкр"), Kind::Microdistrict.bit());
        assert_eq!(k("8-й м-н"), Kind::Microdistrict.bit());
        assert_eq!(keys("8-й м-н"), "8");
        assert_eq!(keys("Проспект"), keys("prospekt"));
        assert_eq!(keys("Аксай-3А"), "aksai 3a");
        assert_eq!(analyze("Абая").identity(), analyze("ул. Абая").identity());
        assert_ne!(analyze("Абая").identity(), analyze("пр. Абая").identity());
    }

    #[test]
    fn house_numbers() {
        let h = |s| HouseNumber::parse(s).unwrap();
        assert_eq!(h("10/2"), h("10к2"));
        assert_eq!(h("10 корпус 2"), h("10-2"));
        assert_eq!(h("10А"), h("10-a"));
        assert_eq!(h("10 блок Б"), h("10б"));
        assert_eq!(h("дом 7"), h("7"));
        assert_eq!(h("С1715"), h("c 1715"));
        assert_ne!(h("С1715"), h("1715"));
        assert_ne!(h("10"), h("10а"));
        assert_ne!(h("10К"), h("10"));
        assert_eq!(HouseNumber::parse("литер А"), None);
        assert_eq!(HouseNumber::parse("99999999999999"), None);
    }

    #[test]
    fn layouts_and_distance() {
        assert_eq!(other_layout("fkvfns").as_deref(), Some("алматы"));
        assert_eq!(other_layout("фдьфен").as_deref(), Some("almaty"));
        assert_eq!(other_layout("10"), None);
        let d = |a: &str, b: &str| distance(a.as_bytes(), b.as_bytes(), 2);
        assert_eq!(d("almati", "almati"), Some(0));
        assert_eq!(d("almati", "lamati"), Some(1));
        assert_eq!(d("almati", "alati"), Some(1));
        assert_eq!(d("almati", "astana"), None);
        assert_eq!(d("", "ab"), Some(2));
    }
}
