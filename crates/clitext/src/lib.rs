//! The language of `jmaps` and `jmaps-hub`: messages, errors and help in
//! Kazakh, Russian and English. What programs read — JSON, codes of errors,
//! exit codes, the journal of a service — is the same in all of them.

mod errors;
mod help;

pub use errors::{explain, with_hint};
pub use help::{Table, untranslated};

use std::ffi::{OsStr, OsString};
use std::process::ExitCode;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, clap::ValueEnum)]
pub enum Lang {
    Kk,
    Ru,
    #[default]
    En,
}

static LANG: OnceLock<Lang> = OnceLock::new();

/// English until [`start`] has chosen.
pub fn lang() -> Lang {
    LANG.get().copied().unwrap_or_default()
}

/// A message in the language of the run. All three have to use the same
/// arguments: the compiler sees to it.
#[macro_export]
macro_rules! tr {
    (kk: $kk:literal, ru: $ru:literal, en: $en:literal $(, $($args:tt)*)?) => {
        match $crate::lang() {
            $crate::Lang::Kk => format!($kk $(, $($args)*)?),
            $crate::Lang::Ru => format!($ru $(, $($args)*)?),
            $crate::Lang::En => format!($en $(, $($args)*)?),
        }
    };
}

/// `println!` of [`tr!`].
#[macro_export]
macro_rules! say {
    ($($t:tt)*) => { println!("{}", $crate::tr!($($t)*)) };
}

impl Lang {
    /// Of a value of `--lang` or `JMAPS_LANG`.
    fn named(v: &OsStr) -> Option<Self> {
        clap::ValueEnum::from_str(v.to_str()?, true).ok()
    }

    /// Of a locale: `ru_RU.UTF-8`, `kk`. Another language gets English.
    fn of_locale(v: &OsStr) -> Self {
        let v = v.to_string_lossy();
        match v.split(['_', '.', '@', '-']).next().unwrap_or_default() {
            "kk" => Self::Kk,
            "ru" => Self::Ru,
            _ => Self::En,
        }
    }

    /// Before the arguments are parsed: their errors have a language too. A
    /// wrong value is left for the parser to report.
    fn choose(args: &[OsString], var: impl Fn(&str) -> Option<OsString>) -> Self {
        let mut args = args.iter().skip(1).take_while(|a| *a != "--");
        while let Some(a) = args.next() {
            let value = match a.to_str() {
                Some("--lang") => args.next().map(OsString::as_os_str),
                Some(a) => a.strip_prefix("--lang=").map(OsStr::new),
                None => None,
            };
            if let Some(l) = value.and_then(Self::named) {
                return l;
            }
        }
        let var = |n: &str| var(n).filter(|v| !v.is_empty());
        if let Some(l) = var("JMAPS_LANG").as_deref().and_then(Self::named) {
            return l;
        }
        // The order of POSIX.
        let locale = ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter().find_map(var);
        locale.map_or(Self::En, |v| Self::of_locale(&v))
    }
}

/// Compose files and files of systemd pass a setting that is not set as an
/// empty variable, which `clap` would take for a value.
fn drop_empty() {
    let empty: Vec<OsString> = std::env::vars_os()
        .filter(|(name, value)| value.is_empty() && name.as_encoded_bytes().starts_with(b"JMAPS_"))
        .map(|(name, _)| name)
        .collect();
    for name in empty {
        // SAFETY: called first in `main`, before there is another thread, so
        // nobody reads the environment.
        unsafe { std::env::remove_var(name) };
    }
}

/// The body of `main`: chooses the language, parses the arguments, runs, and
/// reports the error.
pub fn start<T: clap::Parser>(table: Table, run: fn(T) -> anyhow::Result<()>) -> ExitCode {
    drop_empty();
    let args: Vec<OsString> = std::env::args_os().collect();
    let _ = LANG.set(Lang::choose(&args, |n| std::env::var_os(n)));
    match run(help::parse(table, args)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            let word = tr!(kk: "Қате", ru: "Ошибка", en: "Error");
            eprintln!("{word}: {}", explain(&e));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choose(args: &[&str], vars: &[(&str, &str)]) -> Lang {
        let args: Vec<_> = args.iter().map(OsString::from).collect();
        Lang::choose(&args, |n| {
            let v = vars.iter().find(|(name, _)| *name == n)?.1;
            Some(v.into())
        })
    }

    #[test]
    fn the_flag_then_the_variable_then_the_locale() {
        use Lang::*;
        let ru = [("LANG", "ru_RU.UTF-8")];
        assert_eq!(choose(&["x"], &[]), En);
        assert_eq!(choose(&["x"], &ru), Ru);
        assert_eq!(choose(&["x"], &[("LANG", "kk_KZ.UTF-8")]), Kk);
        assert_eq!(choose(&["x"], &[("LANG", "C.UTF-8")]), En);
        assert_eq!(choose(&["x"], &[("LANG", "krl_RU")]), En);
        let both = [("LANG", "kk_KZ"), ("LC_ALL", ""), ("LC_MESSAGES", "ru_KZ")];
        assert_eq!(choose(&["x"], &both), Ru);
        let set = [("LANG", "ru_RU"), ("JMAPS_LANG", "kk")];
        assert_eq!(choose(&["x"], &set), Kk);
        assert_eq!(choose(&["x", "list", "--lang", "en"], &set), En);
        assert_eq!(choose(&["x", "--lang=ru", "list"], &set), Ru);
        // Not ours: a value after `--`, and one that the parser will refuse.
        assert_eq!(choose(&["x", "--", "--lang", "en"], &set), Kk);
        assert_eq!(choose(&["x", "--lang", "de"], &ru), Ru);
    }
}
