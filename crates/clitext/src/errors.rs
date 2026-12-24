//! Errors of the libraries. They speak English and have codes; people get
//! the text in their language and the code beside it, to look it up.

use crate::tr;
use dataengine::net::NetError;
use geosource::fetch::FetchError;
use mappackage::Error as PackageError;
use std::error::Error as StdError;
use std::io::ErrorKind;

type Part = (String, Option<String>);

/// The error with its reasons in one line, and its code if there is one.
pub fn explain(e: &anyhow::Error) -> String {
    let mut out = String::new();
    let mut code = None;
    for link in e.chain() {
        let (text, own) = part(link);
        // Some name their reason themselves.
        if !text.is_empty() && !out.contains(&text) {
            if !out.is_empty() {
                out += ": ";
            }
            out += &text;
        }
        code = code.or(own);
    }
    match code {
        Some(c) => format!("{out} [{c}]"),
        None => out,
    }
}

/// The error with advice after it, instead of before it as with a context.
pub fn with_hint(e: impl StdError + Send + Sync + 'static, hint: &str) -> anyhow::Error {
    let text = format!("{}. {hint}", part(&e).0);
    anyhow::Error::from(e).context(text)
}

fn part(e: &(dyn StdError + 'static)) -> Part {
    if let Some(e) = e.downcast_ref::<PackageError>() {
        return (package(e), Some(e.code().into()));
    }
    if let Some(e) = e.downcast_ref::<NetError>() {
        return (net(e), Some(e.code()));
    }
    if let Some(e) = e.downcast_ref::<dataengine::Error>() {
        return engine(e);
    }
    if let Some(e) = e.downcast_ref::<FetchError>() {
        return (fetch(e), None);
    }
    if let Some(e) = e.downcast_ref::<std::io::Error>() {
        return (io(e), None);
    }
    (e.to_string(), None)
}

fn io(e: &std::io::Error) -> String {
    match e.kind() {
        ErrorKind::NotFound => tr!(
            kk: "мұндай файл немесе қалта жоқ", ru: "нет такого файла или каталога",
            en: "no such file or directory"),
        ErrorKind::PermissionDenied => tr!(
            kk: "рұқсат жоқ", ru: "нет прав доступа", en: "permission denied"),
        ErrorKind::StorageFull => tr!(
            kk: "дискіде орын қалмады", ru: "на диске не осталось места",
            en: "no space left on the disk"),
        ErrorKind::ReadOnlyFilesystem => tr!(
            kk: "файлдық жүйе тек оқуға арналған", ru: "файловая система только для чтения",
            en: "the file system is read-only"),
        ErrorKind::AddrInUse => tr!(
            kk: "бұл мекенжай мен порт бос емес", ru: "адрес и порт уже заняты",
            en: "the address and port are in use"),
        ErrorKind::AddrNotAvailable => tr!(
            kk: "бұл машинада мұндай мекенжай жоқ", ru: "у этой машины нет такого адреса",
            en: "this machine has no such address"),
        _ => e.to_string(),
    }
}

fn package(e: &PackageError) -> String {
    use PackageError as E;
    match e {
        E::NotPackage => tr!(
            kk: "бұл карта пакеті емес", ru: "это не пакет карты", en: "not a map package"),
        E::Format(n) => tr!(
            kk: "{n} пакет пішімі бұл бағдарлама қолдайтыннан жаңа",
            ru: "формат пакета {n} новее, чем понимает эта программа",
            en: "package format {n} is newer than this program supports"),
        E::Damaged(what) => tr!(
            kk: "пакет бүлінген: {what}", ru: "пакет повреждён: {what}",
            en: "the package is damaged: {what}"),
        E::BadSignature => tr!(
            kk: "қолтаңба сәйкес емес: пакет өзгертілген",
            ru: "подпись не сходится: пакет изменён",
            en: "the signature does not match: the package was altered"),
        E::Untrusted(key) => tr!(
            kk: "белгісіз кілтпен қол қойылған: {key}", ru: "подписано неизвестным ключом {key}",
            en: "signed with an unknown key {key}"),
        E::Platform(v) => tr!(
            kk: "пакетке Jafari Maps {v} немесе жаңарақ нұсқа керек",
            ru: "пакету нужна Jafari Maps {v} или новее",
            en: "the package needs Jafari Maps {v} or newer"),
        E::NeedsBase(v) => tr!(
            kk: "бұл — орнатылмаған {v} нұсқасына арналған жаңарту",
            ru: "это дополнение к версии {v}, а она не установлена",
            en: "this is an update for version {v}, which is not installed"),
        E::WrongBase(v) => tr!(
            kk: "орнатылған негізгі нұсқа жаңарту жасалған нұсқадан өзгеше: {v}",
            ru: "установленная основа отличается от той, для которой сделано дополнение: {v}",
            en: "the installed base version differs from the one this update was made for: {v}"),
        E::Exists(what) => tr!(
            kk: "{what} бар, бірақ мазмұны басқа", ru: "{what} уже есть, но с другим содержимым",
            en: "{what} is already there with other contents"),
        E::Rebuild => tr!(
            kk: "бұл бағдарлама деректерді жаңартуды жасаған бағдарламадан басқаша сығады: толық пакетті немесе --plain арқылы жасалған жаңартуды алыңыз",
            ru: "эта программа сжимает данные не так, как та, что сделала дополнение: возьмите полный пакет или дополнение, сделанное с --plain",
            en: "this program compresses data differently than the one that made the update: use a complete package, or an update made with --plain"),
        E::NoSpace { need, free } => no_space(*need, *free),
        E::Older { package, installed } => tr!(
            kk: "пакет қолданыстағыдан ескі: {package}, ал орнатылғаны {installed}",
            ru: "пакет старее того, что действует: {package} против {installed}",
            en: "the package is older than what is in use: {package} against {installed}"),
        E::Kind(what) => tr!(
            kk: "пакеттің түрі басқа: {what}", ru: "пакет другого вида: {what}",
            en: "the package carries {what}"),
        E::Busy => tr!(
            kk: "басқа орнату жүріп жатыр", ru: "уже идёт другая установка",
            en: "another installation is running"),
        E::Paused => tr!(kk: "кідіртілді", ru: "приостановлено", en: "paused"),
        E::Cancelled => cancelled(),
        E::Dataset(what) => tr!(
            kk: "карта жинағы: {what}", ru: "набор карты: {what}", en: "dataset: {what}"),
        E::Key(what) => tr!(kk: "кілт: {what}", ru: "ключ: {what}", en: "key: {what}"),
        E::Io { path, source } => format!("{}: {}", path.display(), io(source)),
    }
}

fn no_space(need: u64, free: u64) -> String {
    let (need, free) = (need.div_ceil(1_000_000), free / 1_000_000);
    tr!(
        kk: "дискіде орын жетпейді: {need} МБ керек, {free} МБ бос",
        ru: "не хватает места на диске: нужно {need} МБ, свободно {free} МБ",
        en: "not enough disk space: {need} MB needed, {free} MB free")
}

fn cancelled() -> String {
    tr!(kk: "тоқтатылды", ru: "отменено", en: "cancelled")
}

fn engine(e: &dataengine::Error) -> Part {
    use dataengine::Error as E;
    let (text, code) = match e {
        E::NotFound => (
            tr!(kk: "мұндай дереккөз немесе нысан жоқ", ru: "нет такого источника или объекта",
                en: "no such source or object"),
            "not_found",
        ),
        E::Blocked(why) => (
            tr!(kk: "дереккөз жұмыс істей алмайды", ru: "источник не может работать",
                en: "the source cannot run"),
            *why,
        ),
        E::Invalid(what) => return (what.clone(), None),
        E::LicenseForbids => (
            tr!(kk: "лицензия бұған рұқсат бермейді", ru: "лицензия этого не разрешает",
                en: "the license does not allow it"),
            "license_forbids",
        ),
        E::WrongBase => (
            tr!(kk: "басқа нұсқадан жасалған", ru: "сделано от другой версии",
                en: "made from another version"),
            "wrong_base",
        ),
        E::Older => (
            tr!(kk: "орнатылғаннан ескі", ru: "старее установленного",
                en: "older than what is installed"),
            "older",
        ),
        E::Busy => (
            tr!(kk: "бұл қалтамен басқа процесс жұмыс істеп тұр",
                ru: "с этим каталогом работает другой процесс",
                en: "busy: another process works with this directory"),
            "busy",
        ),
        E::Cancelled => (cancelled(), "cancelled"),
        E::Net(e) => return (net(e), Some(e.code())),
        // Its own chain: this link hides it.
        E::Other(e) => return (explain(e), None),
    };
    (text, Some(code.into()))
}

fn net(e: &NetError) -> String {
    use NetError as E;
    match e {
        E::BadAddress => tr!(
            kk: "мекенжай қате жазылған", ru: "адрес записан неверно", en: "not a valid address"),
        E::BadHeader => tr!(
            kk: "тақырып жарамайды", ru: "негодный заголовок", en: "not a valid header"),
        E::AddressForbidden => tr!(
            kk: "бұл мекенжайға қосылуға болмайды", ru: "к этому адресу обращаться нельзя",
            en: "this address may not be used"),
        E::AirGapped => tr!(
            kk: "орнату оқшауланған (air-gapped)", ru: "установка изолирована (air-gapped)",
            en: "the installation is air-gapped"),
        E::NameNotFound => tr!(
            kk: "сервер атауы табылмады", ru: "имя сервера не найдено",
            en: "the name cannot be resolved"),
        E::Http(s) => tr!(
            kk: "сервер {s} деп жауап берді", ru: "сервер ответил {s}", en: "the server answered {s}"),
        E::RetryLater { status, after } => {
            let after = after.as_secs();
            tr!(
                kk: "сервер {status} деп жауап берді және {after} с күтуді сұрады",
                ru: "сервер ответил {status} и просит подождать {after} с",
                en: "the server answered {status} and wants a pause of {after} s")
        }
        E::TooLarge => tr!(
            kk: "жауап рұқсат етілгеннен үлкен", ru: "ответ больше допустимого",
            en: "the answer is larger than allowed"),
        E::Timeout => tr!(
            kk: "уақытында жауап болмады", ru: "ответа не дождались", en: "no answer in time"),
        E::Connect => tr!(
            kk: "қосылу мүмкін болмады", ru: "не удалось соединиться", en: "cannot connect"),
        E::Tls => tr!(
            kk: "сенімді шифрланған қосылым орнамады",
            ru: "не удалось установить доверенное шифрованное соединение",
            en: "no trusted encrypted connection"),
        E::CertificateUntrusted => tr!(
            kk: "сервер сертификатын сенімсіз орталық берген",
            ru: "сертификат сервера выдан центром, которому здесь не доверяют",
            en: "the certificate of the server is not of a trusted authority"),
        E::CertificateExpired => tr!(
            kk: "сервер сертификатының мерзімі өткен немесе әлі басталмаған",
            ru: "срок сертификата сервера истёк или ещё не начался",
            en: "the certificate of the server has expired or is not valid yet"),
        E::CertificateName => tr!(
            kk: "сертификат басқа сервер атауына берілген", ru: "сертификат выдан на другое имя сервера",
            en: "the certificate is of a server with another name"),
        E::Redirect => tr!(
            kk: "қайта бағыттау дұрыс емес", ru: "неверное перенаправление", en: "a wrong redirect"),
        E::Damaged => tr!(
            kk: "жауап бүлінген немесе үзілген", ru: "ответ повреждён или оборван",
            en: "the answer is damaged or was cut"),
        E::Cancelled => cancelled(),
        E::File(e) => {
            let e = io(e);
            tr!(kk: "файлға жазу мүмкін емес: {e}", ru: "не удаётся записать файл: {e}",
                en: "cannot write the file: {e}")
        }
    }
}

fn fetch(e: &FetchError) -> String {
    use FetchError as E;
    match e {
        E::Io(e) => io(e),
        // The reason is the server's or the library's own words.
        E::Http { url, reason } => format!("{url}: {reason}"),
        E::UnknownSource(s) => tr!(
            kk: "{s} дереккөзінің лицензиясы жазылмаған, оны қолдануға болмайды",
            ru: "у источника {s} не записана лицензия, использовать его нельзя",
            en: "source {s} has no license record and cannot be used"),
        E::NeedsConfirmation { bytes } => {
            let mb = bytes.div_ceil(1_000_000);
            tr!(
                kk: "жүктеу көлемі {mb} МБ, растау керек: --confirm-mb {mb} қосыңыз",
                ru: "загрузка — {mb} МБ, нужно подтверждение: добавьте --confirm-mb {mb}",
                en: "this download is {mb} MB and needs a confirmation: add --confirm-mb {mb}")
        }
        E::Checksum(f) => tr!(
            kk: "{f}: бақылау қосындысы сәйкес емес, файл жойылды",
            ru: "{f}: контрольная сумма не сходится, файл удалён",
            en: "{f}: the checksum does not match; the file was discarded"),
        E::Busy(p) => {
            let p = p.display();
            tr!(kk: "{p} файлын басқа процесс жүктеп жатыр", ru: "{p} уже загружает другой процесс",
                en: "{p} is being downloaded by another process")
        }
        E::Unknown(what) => tr!(
            kk: "сервер мынаны айтпады: {what}", ru: "сервер не сообщил: {what}",
            en: "the server did not say {what}"),
        E::NoSpace { need, free } => no_space(*need, *free),
        E::NoTerrain(what) => tr!(
            kk: "{what} үшін биіктік деректері жоқ", ru: "нет данных о высотах: {what}",
            en: "no elevation data for {what}"),
        E::Changed(what) => tr!(
            kk: "{what} жүктеу кезінде серверде ауыстырылды: қайта бастаңыз",
            ru: "{what} заменили на сервере во время загрузки: начните заново",
            en: "{what} was replaced on the server during the download; start again"),
        E::NotACountry(source, area) => tr!(
            kk: "{source} тек жеке елдерді қамтиды, ал {area} ел емес",
            ru: "{source} есть только для отдельных стран, а {area} — не страна",
            en: "{source} covers single countries only, and {area} is not one"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Context;

    #[test]
    fn reasons_are_named_once_with_the_code_of_the_deepest_known() {
        let missing = || std::io::Error::from(ErrorKind::NotFound);
        let e = PackageError::Io {
            path: "/x/map.jmp".into(),
            source: missing(),
        };
        let e = Err::<(), _>(e).context("installing").unwrap_err();
        let no_file = "no such file or directory";
        assert_eq!(
            explain(&e),
            format!("installing: /x/map.jmp: {no_file} [io]")
        );
        let e = anyhow::Error::from(dataengine::Error::Net(NetError::Http(404)));
        assert_eq!(explain(&e), "the server answered 404 [http_404]");
        let e = anyhow::Error::from(missing()).context("a").context("b");
        assert_eq!(explain(&e), format!("b: a: {no_file}"));
        let e = with_hint(PackageError::Busy, "Wait.");
        assert_eq!(explain(&e), "another installation is running. Wait. [busy]");
        let e = dataengine::Error::Other(anyhow::Error::from(missing()).context("a"));
        assert_eq!(explain(&e.into()), format!("a: {no_file}"));
    }
}
