//! What is asked of a subject, by the beginnings of words in three languages.

/// `kinds`: of what it is asked; a subject of another kind is not meant.
pub struct Rel {
    pub id: &'static str,
    /// Properties, the best first.
    pub props: &'static [&'static str],
    /// All words of one of the lines, by their beginnings.
    pub words: &'static [&'static str],
    pub kinds: &'static [&'static str],
    /// Beginnings of words that a sentence with the answer has.
    pub said: &'static [&'static str],
}

const LAND: &[&str] = &["land"];
/// The first that fits.
pub const RELS: &[Rel] = &[
    Rel {
        id: "capital",
        props: &["P36"],
        words: &["столиц", "астанасы", "астанасын", "елорда", "capital"],
        kinds: &[],
        said: &["столиц", "астана", "capital"],
    },
    Rel {
        id: "currency",
        props: &["P38"],
        words: &["валют", "деньг", "деньги", "ақша", "currenc", "money"],
        kinds: LAND,
        said: &["валют", "currenc"],
    },
    Rel {
        id: "language",
        props: &["P37"],
        words: &[
            "язык",
            "говорят",
            "тіл",
            "сөйлейді",
            "language",
            "speak",
            "spoken",
        ],
        kinds: LAND,
        said: &["язык", "тіл", "language"],
    },
    Rel {
        id: "borders",
        props: &["P47"],
        words: &[
            "гранич",
            "сосед",
            "шектес",
            "шекаралас",
            "көршілес",
            "border",
            "neighbo",
        ],
        kinds: LAND,
        said: &["гранич", "шекарал", "шектес", "border"],
    },
    Rel {
        id: "head",
        props: &["P35", "P6"],
        words: &[
            "президент",
            "король",
            "королев",
            "императ",
            "монарх",
            "глав государств",
            "правит",
            "president",
            "king",
            "queen",
            "monarch",
            "head state",
            "rules",
        ],
        kinds: LAND,
        said: &["президент", "корол", "монарх", "president", "king"],
    },
    Rel {
        id: "government",
        props: &["P6"],
        words: &[
            "премьер",
            "мэр",
            "аким",
            "әкім",
            "глав правительств",
            "prime minister",
            "mayor",
            "head government",
        ],
        kinds: &["land", "town"],
        said: &["премьер", "мэр", "аким", "әкім", "minister", "mayor"],
    },
    Rel {
        id: "seas",
        props: &["P206"],
        words: &[
            "мор омыва",
            "мор выход",
            "омыва",
            "как мор",
            "каки мор",
            "теңіз шайып",
            "теңіз шығ",
            "which sea",
            "what sea",
            "seas border",
            "seas surround",
        ],
        kinds: &["land", "town", "island"],
        said: &["омыва", "мор", "теңіз", "sea", "ocean"],
    },
    Rel {
        id: "area",
        props: &["P2046"],
        words: &[
            "площад",
            "аумағ",
            "аумақ",
            "жер көлем",
            "ауданы қанша",
            "how big",
            "how large",
            "area",
        ],
        kinds: &["land", "town", "lake", "island", "sea", "desert", "river"],
        said: &["площад", "км²", "аумағ", "area"],
    },
    Rel {
        id: "length",
        props: &["P2043"],
        words: &["длин", "протяж", "ұзындығ", "length", "how long is"],
        kinds: &["river", "range", "building", "canyon", "lake"],
        said: &["длин", "протяж", "ұзынд", "length", "long"],
    },
    Rel {
        id: "depth",
        props: &["P4511"],
        words: &["глубин", "глубок", "тереңдіг", "depth", "deep"],
        kinds: &["lake", "sea", "canyon", "river"],
        said: &["глуб", "терең", "deep", "depth"],
    },
    Rel {
        id: "tall",
        props: &["P2048"],
        words: &["высот", "высок", "биіктіг", "height", "tall", "high"],
        kinds: &["building", "waterfall"],
        said: &["высот", "биік", "height", "tall", "high"],
    },
    Rel {
        id: "height",
        props: &["P2044", "P2048"],
        words: &[
            "высот",
            "высок",
            "биіктіг",
            "height",
            "tall",
            "high",
            "elevation",
        ],
        kinds: &["mountain", "volcano", "range"],
        said: &["высот", "биік", "height", "elevation", "high"],
    },
    Rel {
        id: "born",
        props: &["P569", "P19"],
        words: &["родил", "рожден", "туған", "туды", "born"],
        kinds: &["person"],
        said: &["родил", "туған", "born"],
    },
    Rel {
        id: "died",
        props: &["P570", "P20"],
        words: &["умер", "погиб", "смерт", "қайтыс", "died", "death", "die"],
        kinds: &["person"],
        said: &["умер", "погиб", "қайтыс", "died"],
    },
    Rel {
        id: "founded",
        props: &["P571", "P1619"],
        words: &[
            "основан",
            "основал",
            "возник",
            "образован",
            "построен",
            "построил",
            "создан",
            "когда появил",
            "сколько лет",
            "возраст",
            "құрыл",
            "салынған",
            "негізі",
            "founded",
            "built",
            "established",
            "how old",
        ],
        kinds: &["land", "town", "building"],
        said: &[
            "основан",
            "возник",
            "построен",
            "образован",
            "создан",
            "құрыл",
            "салын",
            "founded",
            "built",
            "established",
        ],
    },
    Rel {
        id: "mouth",
        props: &["P403"],
        words: &[
            "впада",
            "устье",
            "құяды",
            "flow into",
            "flows into",
            "mouth",
        ],
        kinds: &["river"],
        said: &["впада", "құяд", "flows"],
    },
    Rel {
        id: "population",
        props: &["P1082"],
        words: &[
            "населен",
            "сколько люд",
            "сколько жител",
            "сколько жив",
            "халқы",
            "халық сан",
            "қанша адам",
            "population",
            "how many people",
            "people live",
        ],
        kinds: &["land", "town", "island"],
        said: &["населен", "жител", "халқ", "тұрғын", "population"],
    },
    Rel {
        id: "named",
        props: &["P138"],
        words: &[
            "назван",
            "называ",
            "названи",
            "атал",
            "аталған",
            "неге деп",
            "named",
            "called",
            "name mean",
        ],
        kinds: &[],
        said: &[
            "назван",
            "назва",
            "этимолог",
            "переводит",
            "атау",
            "атал",
            "named",
            "name",
        ],
    },
    Rel {
        id: "phone",
        props: &["P474"],
        words: &[
            "телефон код",
            "код телефон",
            "phone code",
            "dialing code",
            "calling code",
        ],
        kinds: LAND,
        said: &["телефон"],
    },
];

/// "Where is it?", "what country is it in?".
pub const WHERE: &[&str] = &[
    "где наход",
    "где располож",
    "где эт",
    "где протека",
    "в как стран",
    "в какой стран",
    "на как контин",
    "қай елде",
    "қайда",
    "қай жерде",
    "where is",
    "where are",
    "which countr",
    "what countr",
    "located",
];

/// "Where do tigers live" asks for lands, not for a point.
pub const LIVES: &[&str] = &[
    "мекенде",
    "тіршілік",
    "қоныстан",
    "кездеседі",
    "өседі",
    "өмір",
];

pub struct Class {
    pub kind: &'static str,
    pub words: &'static [&'static str],
    /// What the greatest one of them is by, and with which words.
    pub by: &'static [(&'static str, &'static [&'static str])],
}
const BIG: &[&str] = &[
    "больш",
    "крупн",
    "огромн",
    "маленьк",
    "үлкен",
    "ірі",
    "кіші",
    "large",
    "big",
    "small",
];
const HIGH: &[&str] = &["высок", "высоч", "биік", "high", "tall", "низк"];
const LONG: &[&str] = &["длин", "ұзын", "long", "коротк", "short"];
const DEEP: &[&str] = &["глубок", "глубоч", "терең", "deep"];
pub const CLASSES: &[Class] = &[
    Class {
        kind: "lake",
        words: &["озер", "озеро", "көл", "көлі", "lake"],
        by: &[("P4511", DEEP), ("P2046", BIG)],
    },
    Class {
        kind: "river",
        words: &["река", "реки", "рек", "өзен", "river"],
        by: &[("P2043", LONG), ("P2043", BIG)],
    },
    Class {
        kind: "island",
        words: &["остров", "арал", "island"],
        by: &[("P2046", BIG)],
    },
    Class {
        kind: "sea",
        words: &["море", "моря", "океан", "теңіз", "мұхит", "sea", "ocean"],
        by: &[("P4511", DEEP), ("P2046", BIG)],
    },
    Class {
        kind: "desert",
        words: &["пустын", "шөл", "desert"],
        by: &[("P2046", BIG)],
    },
    Class {
        kind: "waterfall",
        words: &["водопад", "сарқырама", "waterfall"],
        by: &[("P2048", HIGH), ("P2048", BIG)],
    },
    Class {
        kind: "volcano",
        words: &["вулкан", "жанартау", "volcano"],
        by: &[("P2044", HIGH), ("P2044", BIG)],
    },
    Class {
        kind: "mountain",
        words: &[
            "гора",
            "гору",
            "горы",
            "горой",
            "вершин",
            "пик",
            "тауы",
            "тау",
            "шың",
            "mountain",
            "peak",
            "summit",
        ],
        by: &[("P2044", HIGH), ("P2044", BIG)],
    },
    Class {
        kind: "building",
        words: &[
            "здани",
            "небоскр",
            "башн",
            "ғимарат",
            "мұнара",
            "building",
            "skyscraper",
            "tower",
        ],
        by: &[("P2048", HIGH), ("P2048", BIG)],
    },
    Class {
        kind: "land",
        words: &[
            "стран",
            "государств",
            "мемлекет",
            "елі",
            "country",
            "nation",
        ],
        by: &[("P2046", BIG)],
    },
];
pub const MOST: &[&str] = &[
    "сам",
    "наибол",
    "ең",
    "most",
    "largest",
    "biggest",
    "highest",
    "tallest",
    "longest",
    "deepest",
    "smallest",
    "shortest",
    "lowest",
    "highest",
];
pub const LEAST: &[&str] = &[
    "маленьк",
    "низк",
    "коротк",
    "мелк",
    "кіші",
    "аласа",
    "қысқа",
    "small",
    "short",
    "low",
    "least",
];

/// Words of a question that say nothing of what is asked.
pub const EMPTY: &str = " қайсы кайсы қандай кандай зовут нее ней него нем ними них ему также а б в и к о с у я на по до от за из со во об он она оно они его ее их им ей ему том той там тут это эта этот эти эту то та те тот ту ли бы же не ни да нет или но как какая какой какое какие каких каким какую каком какого кто кого кому кем что чего чему чем чей чья чье чьи где куда откуда когда почему зачем отчего сколько насколько который которая которое которые час есть был была было были быть будет ну вот мне меня ты тебя вы вас мы нас свой сейчас щас сегодня теперь сам самая самый самое самые самую самой самого самых всего всех очень так такое такой такая такие расскажи расскажите рассказать скажи скажите подскажи подскажите покажи знаешь знаете можешь можно мочь мог хочу хочется узнать пожалуйста про обо для при над под между через около его один одна два ещё еще уже только если находится расположен расположена расположено расположены называется зовут известен известна известно знаменит знаменита знаменито славится интересного интересно интересный история историю истории факты факт информация информацию год году года годы лет вообще значит означает мире мира свете планете земле именно \
 не неге неліктен қай қайда қашан қандай қанша неше кім кімнің кімді қалай туралы жайлы жайында айтшы айт бер берші деген бар ма ме ба бе па пе мен бен пен үшін ол оның осы бұл сол ең болған болды болады болып екен екі және де да та те не нені немен тарихы дүниежүзінде әлемде етеді тұрады сүреді сүрген орналасқан деп аталады айтылады \
 the a an of in on at to for from by with and or is are was were be been do does did has have had it its this that these those there here what which who whom whose where when why how much many can could would should tell me about say show please i you we they he she his her their my your so some any now today most very known famous called name situated located history story facts world ";
/// Nouns that say of what kind the subject is: "the city of Turkestan".
pub const KINDS: &str = " город города городе городу страна страны стране стран озеро озера озере река реки реке реку гора горы гору горе море моря остров острова пустыня пустыню вулкан вулкана водопад столица столицы место места қала қаласы қалада ел елі елде көл көлі өзен өзені тау тауы шың аралы city town country lake river mountain mount sea island desert volcano waterfall place person человек человека ";
/// Of what kind such a noun is.
pub fn kind_of(word: &str) -> Option<&'static str> {
    const OF: &[(&str, &[&str])] = &[
        (
            "town",
            &[
                "город",
                "города",
                "городе",
                "қала",
                "қаласы",
                "қаласының",
                "city",
                "town",
            ],
        ),
        ("land", &["страна", "страны", "стране", "страну", "country"]),
        ("lake", &["озеро", "озера", "озере", "көлі", "lake"]),
        ("river", &["река", "реки", "реке", "реку", "өзені", "river"]),
        (
            "mountain",
            &[
                "гора", "горы", "горе", "гору", "пик", "тауы", "шыңы", "mountain", "mount",
            ],
        ),
        ("volcano", &["вулкан", "вулкана", "volcano"]),
        ("island", &["остров", "острова", "аралы", "island"]),
        ("sea", &["море", "моря", "океан", "теңізі", "sea", "ocean"]),
        ("person", &["человек", "писатель", "поэт", "ученый", "ақын"]),
    ];
    OF.iter().find(|o| o.1.contains(&word)).map(|o| o.0)
}
pub fn is_kind(word: &str) -> bool {
    KINDS.split(' ').any(|w| w == word)
}
pub fn is_empty(word: &str) -> bool {
    EMPTY.split(' ').any(|w| w == word)
}

/// Whether one of the lines is in the words: every part of a line begins one
/// of them.
pub fn has(folded: &[String], lines: &[&str]) -> bool {
    lines.iter().any(|line| {
        let mut parts = line.split(' ');
        parts.all(|p| {
            folded.iter().any(|w| {
                w.starts_with(p)
                    && (p.chars().count() > 3 || w.chars().count() <= p.chars().count() + 2)
            })
        })
    })
}
