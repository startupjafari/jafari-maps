//! Texts of the help, as in the descriptions of the arguments: English,
//! Kazakh, Russian.

pub const TEXTS: clitext::Table = &[
    (
        "Add a source from its description",
        "Дереккөзді сипаттамасы бойынша қосу",
        "Добавить источник по его описанию",
    ),
    (
        "Address or page given to the sources that ask for a contact",
        "Байланыс сұрайтын дереккөздерге берілетін пошта не сайт",
        "Почта или сайт для источников, которые просят контакт",
    ),
    (
        "By default the time",
        "Әдепкіде — уақыт",
        "По умолчанию — время",
    ),
    (
        "Check a published repository: signatures, hashes, contents",
        "Жарияланған репозиторийді тексеру: қолтаңбалар, хештер, мазмұны",
        "Проверить опубликованный репозиторий: подписи, хеши, содержимое",
    ),
    (
        "Check descriptions without any request; without files, the built-in ones",
        "Сипаттамаларды сұраусыз тексеру; файлсыз — кіріктірілгендерін",
        "Проверить описания без единого запроса; без файлов — встроенные",
    ),
    (
        "Directory with `datasets/`: maps to pack",
        "`datasets/` бар қалта: қапталатын карталар",
        "Каталог с `datasets/`: карты для упаковки",
    ),
    (
        "File with the hashes of the tokens; `<dir>/access/tokens` by default",
        "Токендердің хештері бар файл; әдепкіде — `<dir>/access/tokens`",
        "Файл с хешами токенов; по умолчанию `<dir>/access/tokens`",
    ),
    (
        "Give the repository only to those with a token of this file, see `token`. Without it, `<dir>/access/tokens` counts as soon as it is there. Over the network tokens need TLS",
        "Репозиторийді тек осы файлдағы токені барларға беру, `token` қараңыз. Көрсетілмесе, `<dir>/access/tokens` пайда болған сәттен бастап қолданылады. Желі арқылы токендерге TLS керек",
        "Отдавать репозиторий только тем, у кого есть токен из этого файла, см. `token`. Без него `<dir>/access/tokens` действует, как только появится. По сети токенам нужен TLS",
    ),
    (
        "Give the repository out over HTTPS or HTTP, read only",
        "Репозиторийді HTTPS немесе HTTP арқылы тек оқуға беру",
        "Раздавать репозиторий по HTTPS или HTTP, только для чтения",
    ),
    (
        "HTTP proxy that all requests go through, `http://host:port`",
        "Барлық сұрау өтетін HTTP-прокси, `http://host:port`",
        "HTTP-прокси, через который идут все запросы, `http://host:port`",
    ),
    ("Jafari Data Hub", "Jafari Data Hub", "Jafari Data Hub"),
    (
        "Keys of the sources that need one",
        "Кілт керек дереккөздердің кілттері",
        "Ключи источников, которым они нужны",
    ),
    (
        "Language of messages and help; by default that of the locale. JSON, codes of errors and the journal do not depend on it",
        "Хабарлар мен анықтаманың тілі; әдепкіде — жүйе локалінің тілі. JSON, қате кодтары және журнал оған тәуелді емес",
        "Язык сообщений и справки; по умолчанию — язык локали. JSON, коды ошибок и журнал от него не зависят",
    ),
    (
        "Load a file into a source without an address",
        "Мекенжайы жоқ дереккөзге файл жүктеу",
        "Загрузить файл в источник без адреса",
    ),
    (
        "Load the enabled sources, or the named ones, now",
        "Қосулы немесе аталған дереккөздерді қазір жүктеу",
        "Загрузить сейчас включённые источники или названные",
    ),
    (
        "Make a token for one reader and print it. It is shown only once: enter it in the administration of the server of maps",
        "Бір оқырманға токен жасап, оны басып шығару. Ол бір рет қана көрсетіледі: оны карта серверінің басқару бөліміне енгізіңіз",
        "Создать токен для одного читателя и напечатать его. Он показывается один раз: введите его в управлении сервера карт",
    ),
    (
        "Make an update for servers that have this version",
        "Осы нұсқасы бар серверлерге жаңарту жасау",
        "Сделать дополнение для серверов, у которых есть эта версия",
    ),
    (
        "Maps to pack when they get a new version",
        "Жаңа нұсқасы шыққанда қапталатын карталар",
        "Карты, которые упаковать, когда у них появится новая версия",
    ),
    (
        "Minutes between passes; every source keeps its own schedule",
        "Айналымдар арасындағы минуттар; әр дереккөздің өз кестесі бар",
        "Минуты между проходами; у каждого источника своё расписание",
    ),
    (
        "Name of the area, for people",
        "Адамдарға арналған аумақ атауы",
        "Название территории, для людей",
    ),
    (
        "Name of the reader, to revoke the token by",
        "Токенді кейін қайтарып алуға арналған оқырман атауы",
        "Имя читателя, чтобы потом отозвать токен",
    ),
    (
        "Name of the series: servers look for updates by it",
        "Серия атауы: серверлер жаңартуды сол бойынша іздейді",
        "Имя серии: по нему серверы ищут обновления",
    ),
    (
        "Names of the readers and the days their tokens were made",
        "Оқырмандардың атаулары және токендері жасалған күндер",
        "Имена читателей и дни, когда созданы их токены",
    ),
    (
        "Networks of the organization that internal sources may be in: `10.0.0.0/8,192.168.1.0/24`",
        "Ішкі дереккөздер орналаса алатын ұйым желілері: `10.0.0.0/8,192.168.1.0/24`",
        "Сети организации, в которых могут быть внутренние источники: `10.0.0.0/8,192.168.1.0/24`",
    ),
    (
        "One pass, for an outside schedule",
        "Бір айналым, сыртқы кесте үшін",
        "Один проход, для внешнего расписания",
    ),
    (
        "Only objects in the box of an administrative unit: <map>:<name>, such as \"kazakhstan:Алматинская область\". The border is taken from that map",
        "Тек әкімшілік бірліктің рамкасындағы нысандар: <карта>:<атауы>, мысалы \"kazakhstan:Алматинская область\". Шекара сол картадан алынады",
        "Только объекты в рамке административной единицы: <карта>:<название>, например \"kazakhstan:Алматинская область\". Граница берётся из этой карты",
    ),
    (
        "Only objects in this box: west,south,east,north",
        "Тек осы рамкадағы нысандар: батыс,оңтүстік,шығыс,солтүстік",
        "Только объекты в этой рамке: запад,юг,восток,север",
    ),
    (
        "Only these files: tiles.jgf,search.jgf",
        "Тек осы файлдар: tiles.jgf,search.jgf",
        "Только эти файлы: tiles.jgf,search.jgf",
    ),
    (
        "Open no connections to the internet: only files and internal sources",
        "Интернетке қосылмау: тек файлдар мен ішкі дереккөздер",
        "Не соединяться с интернетом: только файлы и внутренние источники",
    ),
    (
        "PEM certificate chain, the own certificate first. Renewed files are taken over without a restart",
        "PEM сертификаттар тізбегі, өз сертификаты бірінші. Жаңартылған файлдар қайта іске қосусыз қабылданады",
        "Цепочка сертификатов PEM, свой первым. Обновлённые файлы подхватываются без перезапуска",
    ),
    (
        "PEM file with the certificate authority of the organization: trusted, beside those of the system, for https to addresses of --internal-net",
        "Ұйымның сертификаттау орталығы бар PEM файлы: --internal-net мекенжайларына https үшін жүйедегілерге қоса сенім білдіріледі",
        "Файл PEM с центром сертификации организации: ему верят, вдобавок к центрам системы, для https к адресам из --internal-net",
    ),
    ("PEM private key", "PEM жабық кілті", "Закрытый ключ PEM"),
    (
        "Pack a map built by `jmaps build`",
        "`jmaps build` құрастырған картаны қаптау",
        "Упаковать карту, собранную `jmaps build`",
    ),
    (
        "Pack layers into a signed package",
        "Қабаттарды қол қойылған пакетке қаптау",
        "Упаковать слои в подписанный пакет",
    ),
    (
        "Pack only the differences from this package: its file or version",
        "Тек осы пакеттен айырмасын қаптау: оның файлы немесе нұсқасы",
        "Упаковать только отличия от этого пакета: его файл или версия",
    ),
    (
        "Public key of its owner; the hub's own signing key by default",
        "Иесінің ашық кілті; әдепкіде — хабтың өз қол қою кілті",
        "Открытый ключ владельца; по умолчанию — собственный ключ подписи хаба",
    ),
    (
        "Put the packages into the repository and sign its catalogue",
        "Пакеттерді репозиторийге салып, оның каталогына қол қою",
        "Положить пакеты в репозиторий и подписать его каталог",
    ),
    (
        "Read a key from the standard input, so that it stays out of the history and the list of processes",
        "Кілтті стандартты енгізуден оқу: сонда ол тарихта да, процестер тізімінде де қалмайды",
        "Прочитать ключ со стандартного ввода: так он не останется в истории и списке процессов",
    ),
    (
        "Signing key made by `jmaps package keygen`",
        "`jmaps package keygen` жасаған қол қою кілті",
        "Ключ подписи, созданный `jmaps package keygen`",
    ),
    (
        "Sources: what there is, and their descriptions",
        "Дереккөздер: не бар және олардың сипаттамалары",
        "Источники: какие есть и их описания",
    ),
    (
        "Sources; with --theme too, all of both. By default everything whose license lets the data be passed on",
        "Дереккөздер; --theme болса — екеуінің де бәрі. Әдепкіде — лицензиясы деректерді таратуға рұқсат бергеннің бәрі",
        "Источники; вместе с --theme — все из обоих. По умолчанию всё, чья лицензия разрешает передавать данные",
    ),
    (
        "Sync, pack and publish again and again",
        "Қайта-қайта жүктеу, қаптау және жариялау",
        "Снова и снова получать, упаковывать и публиковать",
    ),
    (
        "Take a token back; it stops working at once",
        "Токенді қайтарып алу; ол бірден жарамсыз болады",
        "Отозвать токен; он перестаёт действовать сразу",
    ),
    (
        "The current version by default",
        "Әдепкіде — қолданыстағы нұсқа",
        "По умолчанию — действующая версия",
    ),
    (
        "The hub's own directory: database, packages, repository",
        "Хабтың өз қалтасы: дерекқор, пакеттер, репозиторий",
        "Собственный каталог хаба: база, пакеты, репозиторий",
    ),
    (
        "Tokens of those who may read the repository. While there is no token it is open to everybody who reaches the port",
        "Репозиторийді оқи алатындардың токендері. Бірде-бір токен болмаса, ол портқа жеткеннің бәріне ашық",
        "Токены тех, кому можно читать репозиторий. Пока ни одного нет, он открыт всем, кто достанет до порта",
    ),
    (
        "Versions kept of every map and series",
        "Әр карта мен серияның сақталатын нұсқалар саны",
        "Сколько версий каждой карты и серии хранить",
    ),
    (
        "Without TLS, listen on more than the machine itself: whoever is on the way sees the data",
        "TLS-сіз осы машинадан тыс та тыңдау: деректерді жолдағылардың бәрі көреді",
        "Без TLS слушать не только саму машину: данные видят все, кто на пути",
    ),
    (
        "`<dir>/repo` by default",
        "Әдепкіде — `<dir>/repo`",
        "По умолчанию `<dir>/repo`",
    ),
    (
        "geojson, csv, json, xml, kml, gpx, geoparquet, shapefile, geopackage",
        "geojson, csv, json, xml, kml, gpx, geoparquet, shapefile, geopackage",
        "geojson, csv, json, xml, kml, gpx, geoparquet, shapefile, geopackage",
    ),
];

#[cfg(test)]
mod tests {
    #[test]
    fn every_text_of_the_help_is_translated() {
        use clap::CommandFactory;
        let missing = clitext::untranslated(&crate::Cli::command(), super::TEXTS);
        assert!(missing.is_empty(), "{missing:#?}");
        for (en, kk, ru) in super::TEXTS {
            assert!(!kk.is_empty() && !ru.is_empty(), "{en}");
        }
    }
}
