//! Help and errors of the arguments. `clap` has one language, so the texts
//! are replaced in the finished description of the command.

use crate::{Lang, lang, tr};
use clap::builder::StyledStr;
use clap::error::{ContextKind, ContextValue, ErrorKind};
use clap::{Arg, ArgAction, ArgMatches, Command, Parser};
use std::ffi::OsString;

/// Texts of the help: English as `clap` has it, Kazakh, Russian.
pub type Table = &'static [(&'static str, &'static str, &'static str)];

fn find(table: Table, lang: Lang, en: &str) -> Option<&'static str> {
    let line = table.iter().find(|l| l.0 == en)?;
    Some(match lang {
        Lang::Kk => line.1,
        Lang::Ru => line.2,
        Lang::En => line.0,
    })
}

fn replaced(table: Table, lang: Lang, text: Option<&StyledStr>) -> Option<StyledStr> {
    let text = text?.to_string();
    Some(find(table, lang, &text).map_or_else(|| text.clone().into(), Into::into))
}

fn translated(mut c: Command, table: Table, lang: Lang, top: bool) -> Command {
    let version = c.get_version().is_some() && top;
    let (about, long) = (
        replaced(table, lang, c.get_about()),
        replaced(table, lang, c.get_long_about()),
    );
    let nested = c.has_subcommands();
    let word = |kk: &'static str, ru: &'static str| if lang == Lang::Kk { kk } else { ru };
    let usage = word("Қолданылуы", "Использование");
    let own = |id: &'static str, short, action, help: &'static str| {
        let a = Arg::new(id).short(short).long(id);
        a.action(action).help(help)
    };
    if let Some(t) = about {
        c = c.about(t);
    }
    if let Some(t) = long {
        c = c.long_about(t);
    }
    c = c
        .help_template(format!(
            "{{before-help}}{{about-with-newline}}\n{usage}: {{usage}}\n\n{{all-args}}{{after-help}}"
        ))
        .subcommand_help_heading(word("Командалар", "Команды"))
        .disable_help_flag(true)
        .disable_help_subcommand(true)
        .arg(own("help", 'h', ArgAction::Help, word("Анықтаманы көрсету", "Показать справку")));
    if nested {
        // `subcommand_value_name` would also change the text of usage.
        let help = Command::new("help")
            .about(word("Команданың анықтамасы", "Справка о команде"))
            .arg(Arg::new("command").num_args(0..).hide(true));
        c = c
            .subcommand_value_name(word("КОМАНДА", "КОМАНДА"))
            .subcommand(help);
    }
    if version {
        c = c.disable_version_flag(true).arg(own(
            "version",
            'V',
            ArgAction::Version,
            word("Нұсқаны көрсету", "Показать версию"),
        ));
    }
    c.mut_args(|a| {
        let heading = if a.is_positional() {
            word("Аргументтер", "Аргументы")
        } else {
            word("Параметрлер", "Параметры")
        };
        let (help, long) = (
            replaced(table, lang, a.get_help()),
            replaced(table, lang, a.get_long_help()),
        );
        let mut a = a.help_heading(heading);
        if let Some(t) = help {
            a = a.help(t);
        }
        if let Some(t) = long {
            a = a.long_help(t);
        }
        a
    })
    .mut_subcommands(|c| {
        if c.get_name() == "help" {
            c
        } else {
            translated(c, table, lang, false)
        }
    })
}

/// Texts of the help that `table` does not have; for a test of the program.
pub fn untranslated(c: &Command, table: Table) -> Vec<String> {
    let mut texts = vec![c.get_about(), c.get_long_about()];
    for a in c.get_arguments() {
        texts.extend([a.get_help(), a.get_long_help()]);
    }
    let mut out: Vec<String> = texts
        .into_iter()
        .flatten()
        .map(|t| t.to_string())
        .filter(|t| find(table, Lang::En, t).is_none())
        .collect();
    out.extend(c.get_subcommands().flat_map(|c| untranslated(c, table)));
    out.sort();
    out.dedup();
    out
}

/// `help package trust`: the words after `help`, with those before it.
fn asked(m: &ArgMatches) -> Option<Vec<OsString>> {
    let (name, below) = m.subcommand()?;
    if name == "help" {
        let words = below.try_get_many::<String>("command").ok()??;
        return Some(words.map(OsString::from).collect());
    }
    let mut path = asked(below)?;
    path.insert(0, name.into());
    Some(path)
}

pub(crate) fn parse<T: Parser>(table: Table, args: Vec<OsString>) -> T {
    let lang = lang();
    if lang == Lang::En {
        return T::parse_from(args);
    }
    let command = translated(T::command(), table, lang, true);
    let program = args.first().cloned().unwrap_or_default();
    let run = |args: Vec<OsString>| command.clone().try_get_matches_from(args);
    let m = run(args).and_then(|m| match asked(&m) {
        // Ends with the help, which is an "error" of its own kind.
        Some(path) => run([vec![program], path, vec!["--help".into()]].concat()),
        // `help` alone has no words.
        None if m.subcommand_name() == Some("help") => run(vec![program, "--help".into()]),
        None => Ok(m),
    });
    let e = match m.and_then(|m| T::from_arg_matches(&m)) {
        Ok(t) => return t,
        Err(e) => e,
    };
    let Some(text) = refusal(&e) else { e.exit() };
    eprintln!("{}: {text}", tr!(kk: "қате", ru: "ошибка", en: "error"));
    if let Some(ContextValue::StyledStr(u)) = e.get(ContextKind::Usage) {
        let word = tr!(kk: "Қолданылуы", ru: "Использование", en: "Usage");
        eprintln!("\n{}", u.to_string().replacen("Usage", &word, 1));
    }
    let more = tr!(kk: "Толығырақ: --help", ru: "Подробнее: --help", en: "See --help");
    eprintln!("\n{more}");
    std::process::exit(e.exit_code())
}

/// What is wrong with the arguments; `None`: leave it to `clap`.
fn refusal(e: &clap::Error) -> Option<String> {
    let word = |k: ContextKind| match e.get(k)? {
        ContextValue::String(s) => Some(s.clone()),
        ContextValue::Strings(l) => Some(l.join(", ")),
        _ => None,
    };
    let arg = word(ContextKind::InvalidArg);
    let mut text = match e.kind() {
        ErrorKind::UnknownArgument => {
            let a = arg?;
            tr!(kk: "«{a}» аргументі белгісіз", ru: "неизвестный аргумент «{a}»", en: "unknown argument {a}")
        }
        ErrorKind::InvalidSubcommand => {
            let c = word(ContextKind::InvalidSubcommand)?;
            tr!(kk: "«{c}» командасы жоқ", ru: "нет команды «{c}»", en: "no command {c}")
        }
        ErrorKind::MissingRequiredArgument => {
            let a = arg?;
            tr!(kk: "мыналар керек: {a}", ru: "не хватает: {a}", en: "missing: {a}")
        }
        ErrorKind::ArgumentConflict => {
            let (a, b) = (arg?, word(ContextKind::PriorArg)?);
            tr!(kk: "«{a}» мен «{b}» бірге қолданылмайды", ru: "«{a}» и «{b}» вместе не используются",
                en: "{a} and {b} do not go together")
        }
        ErrorKind::InvalidValue | ErrorKind::ValueValidation => {
            let (a, v) = (arg?, word(ContextKind::InvalidValue).unwrap_or_default());
            if v.is_empty() {
                tr!(kk: "«{a}» үшін мән керек", ru: "для «{a}» нужно значение", en: "{a} needs a value")
            } else {
                tr!(kk: "«{a}» үшін «{v}» мәні жарамайды", ru: "для «{a}» не годится значение «{v}»",
                    en: "{v} is not a value of {a}")
            }
        }
        ErrorKind::WrongNumberOfValues | ErrorKind::TooFewValues => {
            let a = arg?;
            tr!(kk: "«{a}» үшін мәндер саны қате", ru: "для «{a}» указано не столько значений",
                en: "a wrong number of values of {a}")
        }
        _ => return None,
    };
    // The reason is the program's own, in English.
    if let Some(e) = std::error::Error::source(e) {
        text += &format!(": {e}");
    }
    let suggested = [
        ContextKind::SuggestedArg,
        ContextKind::SuggestedSubcommand,
        ContextKind::SuggestedValue,
    ];
    if let Some(s) = suggested.into_iter().find_map(word) {
        text += &tr!(kk: "; мүмкін, {s}?", ru: "; может быть, {s}?", en: "; perhaps {s}?");
    }
    if let Some(v) = word(ContextKind::ValidValue).filter(|v| !v.is_empty()) {
        text += &tr!(kk: "\n  болатын мәндер: {v}", ru: "\n  возможные значения: {v}",
            en: "\n  possible values: {v}");
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, clap::Parser)]
    #[command(name = "x", version, about = "About x")]
    struct Cli {
        /// A setting
        #[arg(long, global = true)]
        set: Option<String>,
        #[command(subcommand)]
        command: Sub,
    }

    #[derive(Debug, clap::Subcommand)]
    enum Sub {
        /// Do it
        Make {
            /// What to do
            what: String,
        },
        #[command(subcommand)]
        Deep(Deep),
    }

    #[derive(Debug, clap::Subcommand)]
    enum Deep {
        /// Deeper
        Er,
    }

    const TABLE: Table = &[
        ("About x", "x туралы", "О программе x"),
        ("A setting", "Баптау", "Настройка"),
        ("Do it", "Жасау", "Сделать"),
        ("What to do", "Не істеу", "Что сделать"),
        ("Deeper", "Тереңірек", "Глубже"),
    ];

    #[test]
    fn help_is_translated_at_every_depth() {
        use clap::CommandFactory;
        assert!(untranslated(&Cli::command(), TABLE).is_empty());
        assert_eq!(untranslated(&Cli::command(), &TABLE[1..]), ["About x"]);
        let c = translated(Cli::command(), TABLE, Lang::Ru, true);
        c.clone().debug_assert();
        let help = |args: &[&str]| {
            let e = c.clone().try_get_matches_from(args).unwrap_err();
            assert_eq!(e.kind(), ErrorKind::DisplayHelp);
            e.to_string()
        };
        let top = help(&["x", "--help"]);
        for t in [
            "О программе x",
            "Использование: x",
            "Команды:",
            "Сделать",
            "Параметры:",
            "Настройка",
            "Показать справку",
            "Показать версию",
            "Справка о команде",
        ] {
            assert!(top.contains(t), "{t}: {top}");
        }
        assert!(!top.contains("Options") && !top.contains("Print"), "{top}");
        let make = help(&["x", "make", "-h"]);
        assert!(
            make.contains("Аргументы:") && make.contains("Что сделать"),
            "{make}"
        );
        assert!(make.contains("Настройка"), "{make}");

        let words = |args: &[&str]| asked(&c.clone().try_get_matches_from(args).unwrap());
        assert_eq!(words(&["x", "help", "deep", "er"]).unwrap(), ["deep", "er"]);
        assert_eq!(words(&["x", "deep", "help", "er"]).unwrap(), ["deep", "er"]);
        assert_eq!(words(&["x", "deep", "er"]), None);
    }

    #[test]
    fn wrong_arguments_are_explained() {
        let c = translated(Cli::command_for_tests(), TABLE, Lang::Ru, true);
        let e = |args: &[&str]| refusal(&c.clone().try_get_matches_from(args).unwrap_err());
        // English here: the language of the run is chosen once for a process.
        assert_eq!(e(&["x", "mak"]).unwrap(), "no command mak; perhaps make?");
        assert_eq!(
            e(&["x", "make", "a", "--sat"]).unwrap(),
            "unknown argument --sat; perhaps --set?"
        );
        assert_eq!(e(&["x", "make"]).unwrap(), "missing: <WHAT>");
        assert_eq!(e(&["x", "--help"]), None);
    }

    impl Cli {
        fn command_for_tests() -> Command {
            use clap::CommandFactory;
            Self::command()
        }
    }
}
