//! Texts of the help, as in the descriptions of the arguments: English,
//! Kazakh, Russian.

pub const TEXTS: clitext::Table = &[
    (
        "A `.pub` file. Compare the fingerprint with its owner by another way than the one the file came",
        "`.pub` файлы. Бармақ ізін иесімен файл келген жолдан басқа жолмен салыстырыңыз",
        "Файл `.pub`. Отпечаток сверьте с владельцем не тем путём, каким пришёл файл",
    ),
    (
        "Accept a download of up to this many megabytes. Larger plans than 100 MB are refused without it",
        "Осынша мегабайтқа дейін жүктеуге келісу. 100 МБ-тан асатын жүктеу онсыз орындалмайды",
        "Согласиться на загрузку до стольких мегабайт. Больше 100 МБ без этого не загружается",
    ),
    (
        "Address in the browser, needed behind a proxy: https://maps.example.kz",
        "Браузердегі мекенжай, прокси артында керек: https://maps.example.kz",
        "Адрес в браузере, нужен за прокси: https://maps.example.kz",
    ),
    (
        "Address or site told to data sources that want to know who asks",
        "Кім сұрап тұрғанын білгісі келетін дереккөздерге айтылатын пошта не сайт",
        "Почта или сайт для источников, которые хотят знать, кто спрашивает",
    ),
    (
        "Agreed HTTP proxy for requests to the outside: http://proxy:3128",
        "Сыртқа сұрау жіберетін келісілген HTTP-прокси: http://proxy:3128",
        "Согласованный HTTP-прокси для запросов наружу: http://proxy:3128",
    ),
    (
        "Build a dataset from downloaded files and make it current",
        "Жүктелген файлдардан жинақ құрастырып, оны қолданысқа қосу",
        "Собрать набор из загруженных файлов и сделать его действующим",
    ),
    (
        "Built web application; without it only the API is served",
        "Құрастырылған веб-қосымша; онсыз тек API беріледі",
        "Собранное веб-приложение; без него раздаётся только API",
    ),
    (
        "Check a signature made by `sign` against the trusted keys, or against one public key",
        "`sign` жасаған қолтаңбаны сенімді кілттермен немесе бір ашық кілтпен тексеру",
        "Проверить подпись, сделанную `sign`, доверенными ключами или одним открытым ключом",
    ),
    (
        "Check all files of a dataset against its manifest and their checksums",
        "Жинақтың барлық файлын манифест пен бақылау сомалары бойынша тексеру",
        "Сверить все файлы набора с манифестом и их контрольными суммами",
    ),
    (
        "Check that the audit log was not altered",
        "Аудит журналының өзгертілмегенін тексеру",
        "Проверить, что журнал аудита не изменён",
    ),
    (
        "Copy the database into a new directory; the server may keep running",
        "Дерекқорды жаңа қалтаға көшіру; сервер жұмыс істей береді",
        "Скопировать базу в новый каталог; сервер может работать",
    ),
    (
        "Create a signing key. The public half is written next to it, `.pub`: give that one to those who install the packages",
        "Қол қою кілтін жасау. Ашық бөлігі қасына `.pub` болып жазылады: пакет орнататындарға соны беріңіз",
        "Создать ключ подписи. Рядом появится открытая часть, `.pub`: её отдают тем, кто ставит пакеты",
    ),
    (
        "Create an organization with its owner. The password is read from standard input",
        "Ұйымды иесімен бірге құру. Құпиясөз стандартты енгізуден оқылады",
        "Создать организацию с владельцем. Пароль читается со стандартного ввода",
    ),
    (
        "Directory with `sources/` and `datasets/`",
        "`sources/` және `datasets/` бар қалта",
        "Каталог с `sources/` и `datasets/`",
    ),
    (
        "Do not make the built version the current one",
        "Құрастырылған нұсқаны қолданысқа қоспау",
        "Не делать собранную версию действующей",
    ),
    (
        "Do not use these sources even if they are downloaded",
        "Бұл дереккөздерді жүктелген болса да алмау",
        "Не брать эти источники, даже если они загружены",
    ),
    (
        "Download one more source for the region instead of its map",
        "Өңірдің картасын емес, тағы бір дереккөзін жүктеу",
        "Загрузить ещё один источник региона вместо его карты",
    ),
    (
        "Download the heights of the country (Copernicus DEM, gigabytes) instead of its map",
        "Елдің картасын емес, биіктіктерін жүктеу (Copernicus DEM, гигабайттар)",
        "Загрузить высоты страны (Copernicus DEM, гигабайты) вместо её карты",
    ),
    (
        "Download the newest source files of a region",
        "Өңірдің ең жаңа бастапқы файлдарын жүктеу",
        "Загрузить новейшие исходные файлы региона",
    ),
    (
        "Encrypt stored data with a new key. Stop the server first",
        "Сақталған деректерді жаңа кілтпен шифрлау. Алдымен серверді тоқтатыңыз",
        "Зашифровать данные новым ключом. Сначала остановите сервер",
    ),
    (
        "Forget the token instead",
        "Оның орнына токенді ұмыту",
        "Вместо этого забыть токен",
    ),
    (
        "Install a package of a trusted signer. Interrupted, it continues. Layers are in use at once; for them the server has to be stopped",
        "Сенімді қол қоюшының пакетін орнату. Үзілсе, жалғастырады. Қабаттар бірден қолданысқа енеді; ол үшін сервер тоқтатылуы керек",
        "Установить пакет доверенного издателя. Прерванная установка продолжается. Слои действуют сразу; для них сервер нужно остановить",
    ),
    (
        "Install it even if it is older than what is in use",
        "Қолданыстағыдан ескі болса да орнату",
        "Установить, даже если он старше действующего",
    ),
    (
        "Jafari Maps command line",
        "Jafari Maps командалары",
        "Команды Jafari Maps",
    ),
    (
        "Keep the token for the repository of updates, made by `jmaps-hub token create`. It is read from standard input and stored encrypted",
        "`jmaps-hub token create` жасаған жаңартулар репозиторийінің токенін сақтау. Ол стандартты енгізуден оқылып, шифрланып сақталады",
        "Сохранить токен репозитория обновлений, созданный `jmaps-hub token create`. Он читается со стандартного ввода и хранится зашифрованным",
    ),
    (
        "Language of messages and help; by default that of the locale. JSON, codes of errors and the journal of the server do not depend on it",
        "Хабарлар мен анықтаманың тілі; әдепкіде — жүйе локалінің тілі. JSON, қате кодтары және сервер журналы оған тәуелді емес",
        "Язык сообщений и справки; по умолчанию — язык локали. JSON, коды ошибок и журнал сервера от него не зависят",
    ),
    (
        "Leave out these parts",
        "Бұл бөліктерді қоспау",
        "Не включать эти части",
    ),
    (
        "Let administrators of the first organization install, switch, export and delete map data in the browser. The data directory must be writable",
        "Бірінші ұйымның әкімшілеріне карта деректерін браузерде орнатуға, ауыстыруға, экспорттауға және жоюға рұқсат беру. Деректер қалтасына жазуға болатын болуы керек",
        "Разрешить администраторам первой организации ставить, переключать, выгружать и удалять данные карты в браузере. Каталог данных должен быть доступен на запись",
    ),
    (
        "List built datasets",
        "Құрастырылған жинақтар тізімі",
        "Список собранных наборов",
    ),
    (
        "List regions that can be downloaded",
        "Жүктеуге болатын өңірлер тізімі",
        "Список регионов, которые можно загрузить",
    ),
    (
        "Maintain the server's own database",
        "Сервердің өз дерекқорына қызмет көрсету",
        "Обслуживание базы самого сервера",
    ),
    (
        "Make a larger update, for servers older than 0.3 and for those that answer `cannot_rebuild`",
        "0.3-тен ескі және `cannot_rebuild` деп жауап беретін серверлерге арналған үлкенірек жаңарту жасау",
        "Сделать дополнение побольше: для серверов старше 0.3 и для тех, что отвечают `cannot_rebuild`",
    ),
    (
        "Make an update for servers that have this version",
        "Осы нұсқасы бар серверлерге жаңарту жасау",
        "Сделать дополнение для серверов, у которых есть эта версия",
    ),
    (
        "Make it the current version; a running server follows",
        "Оны қолданыстағы нұсқа ету; жұмыс істеп тұрған сервер соған көшеді",
        "Сделать её действующей; работающий сервер перейдёт на неё сам",
    ),
    (
        "More origins allowed to use sessions, such as a development server",
        "Сеанс қолдана алатын басқа мекенжайлар, мысалы, әзірлеу сервері",
        "Другие адреса, которым можно пользоваться сеансом, например сервер разработки",
    ),
    (
        "Name of the area for those who will install it: \"Алматы қаласы\"",
        "Орнататындарға арналған аумақ атауы: \"Алматы қаласы\"",
        "Название территории для тех, кто будет ставить: \"Алматы қаласы\"",
    ),
    (
        "Name of the owner as it will be shown to them: \"Отдел карт\"",
        "Оларға көрсетілетін иесінің атауы: \"Отдел карт\"",
        "Имя владельца, каким его увидят: \"Отдел карт\"",
    ),
    (
        "Name of the version to build, when it is not that of the source files. Other versions are not touched",
        "Бастапқы файлдардікінен өзгеше болса, құрастырылатын нұсқаның атауы. Басқа нұсқаларға тимейді",
        "Имя собираемой версии, если оно не такое, как у исходных файлов. Другие версии не меняются",
    ),
    (
        "Networks of the organization: 10.0.0.0/8,192.168.0.0/16. Only sources marked as internal and updates may use them; when air-gapped, nothing else is reached at all",
        "Ұйым желілері: 10.0.0.0/8,192.168.0.0/16. Оларды тек ішкі деп белгіленген дереккөздер мен жаңартулар қолданады; air-gapped режимінде басқа ешқайда шықпайды",
        "Сети организации: 10.0.0.0/8,192.168.0.0/16. Ими пользуются только источники, отмеченные как внутренние, и обновления; в air-gapped больше никуда обращений нет",
    ),
    (
        "Only these files: tiles.jgf,search.jgf",
        "Тек осы файлдар: tiles.jgf,search.jgf",
        "Только эти файлы: tiles.jgf,search.jgf",
    ),
    (
        "PEM file with the certificate authority of the organization: trusted, beside those of the system, for https to addresses of --internal-net",
        "Ұйымның сертификаттау орталығы бар PEM файлы: --internal-net мекенжайларына https үшін жүйедегілерге қоса сенім білдіріледі",
        "Файл PEM с центром сертификации организации: ему верят, вдобавок к центрам системы, для https к адресам из --internal-net",
    ),
    (
        "Pack a dataset, or its differences from another version",
        "Жинақты немесе оның басқа нұсқадан айырмасын қаптау",
        "Упаковать набор или его отличия от другой версии",
    ),
    (
        "Proxies whose X-Forwarded-For is believed: 10.0.0.0/8",
        "X-Forwarded-For тақырыбына сенуге болатын проксилер: 10.0.0.0/8",
        "Прокси, чьему X-Forwarded-For можно верить: 10.0.0.0/8",
    ),
    (
        "Rebuild only these parts; the others must exist already",
        "Тек осы бөліктерді қайта құрастыру; қалғандары бұрыннан болуы керек",
        "Пересобрать только эти части; остальные уже должны быть",
    ),
    (
        "Remove the old keys: older backups become unreadable",
        "Ескі кілттерді жою: бұрынғы көшірмелер оқылмайтын болады",
        "Удалить старые ключи: прежние копии станет не прочесть",
    ),
    (
        "Remove what an interrupted installation of the package left",
        "Пакеттің үзілген орнатылуынан қалғанды жою",
        "Убрать то, что осталось от прерванной установки пакета",
    ),
    (
        "Replace the database with a backup. Stop the server first",
        "Дерекқорды көшірмемен ауыстыру. Алдымен серверді тоқтатыңыз",
        "Заменить базу копией. Сначала остановите сервер",
    ),
    (
        "Repository of packages made by jmaps-hub",
        "jmaps-hub жасаған пакеттер репозиторийі",
        "Репозиторий пакетов, сделанный jmaps-hub",
    ),
    (
        "Require signing in for the map, search and routing too",
        "Карта, іздеу және маршрут үшін де кіруді талап ету",
        "Требовать входа и для карты, поиска и маршрутов",
    ),
    ("Run the server", "Серверді іске қосу", "Запустить сервер"),
    (
        "Run without external data sources and their layers",
        "Сыртқы дереккөздер мен олардың қабаттарынсыз жұмыс істеу",
        "Работать без внешних источников и их слоёв",
    ),
    (
        "SPDX identifier of the license of the files. Needed for OpenAddresses, where every file has its own",
        "Файлдар лицензиясының SPDX белгісі. Әр файлдың өз лицензиясы бар OpenAddresses үшін керек",
        "Обозначение SPDX лицензии файлов. Нужно для OpenAddresses, где у каждого файла она своя",
    ),
    (
        "Show what changed on the map between two built versions",
        "Құрастырылған екі нұсқаның арасында картада не өзгергенін көрсету",
        "Показать, что изменилось на карте между двумя собранными версиями",
    ),
    (
        "Show what is in a package, who signed it and what it would change here",
        "Пакетте не бар, кім қол қойған және ол мұнда нені өзгертетінін көрсету",
        "Показать, что в пакете, кто его подписал и что он здесь изменит",
    ),
    (
        "Sign a text file, such as a list of checksums: the signature is written next to it, `.sig`. OpenSSL can check it",
        "Мәтіндік файлға, мысалы, бақылау сомаларының тізіміне қол қою: қолтаңба қасына `.sig` болып жазылады. Оны OpenSSL тексере алады",
        "Подписать текстовый файл, например список контрольных сумм: подпись ляжет рядом, `.sig`. Её может проверить OpenSSL",
    ),
    (
        "Sign-in through LDAP or Active Directory: a TOML or JSON file, see docs/SECURITY.md",
        "LDAP немесе Active Directory арқылы кіру: TOML не JSON файлы, docs/SECURITY.md қараңыз",
        "Вход через LDAP или Active Directory: файл TOML или JSON, см. docs/SECURITY.md",
    ),
    (
        "Signed map packages (.jmp): to carry maps and updates between servers",
        "Қол қойылған карта пакеттері (.jmp): карталар мен жаңартуларды серверлер арасында тасымалдауға",
        "Подписанные пакеты карт (.jmp): переносить карты и обновления между серверами",
    ),
    (
        "Start faster: compare sizes of data files, not their checksums",
        "Тезірек іске қосылу: деректер файлдарының бақылау сомаларын емес, өлшемдерін салыстыру",
        "Запуститься быстрее: сверять размеры файлов данных, а не их суммы",
    ),
    (
        "Stop trusting a key by its name",
        "Атауы бойынша кілтке сенуді тоқтату",
        "Больше не доверять ключу с этим именем",
    ),
    (
        "Switch a region to another built version; a running server follows",
        "Өңірді құрастырылған басқа нұсқаға ауыстыру; жұмыс істеп тұрған сервер соған көшеді",
        "Перевести регион на другую собранную версию; работающий сервер перейдёт на неё сам",
    ),
    (
        "Take files of a source that were downloaded elsewhere",
        "Дереккөздің басқа жерде жүктелген файлдарын алу",
        "Взять файлы источника, загруженные в другом месте",
    ),
    (
        "The address the token is for, as the server has it",
        "Токен арналған мекенжай, сервердегідей",
        "Адрес, для которого токен, каким он задан у сервера",
    ),
    (
        "The current version by default",
        "Әдепкіде — қолданыстағы нұсқа",
        "По умолчанию — действующая версия",
    ),
    (
        "The server's own files: database and keys. Keep it private",
        "Сервердің өз файлдары: дерекқор мен кілттер. Бөгде адамдарға ашпаңыз",
        "Собственные файлы сервера: база и ключи. Посторонним их не открывайте",
    ),
    (
        "The server's own files; trusted keys are in `trust/` there",
        "Сервердің өз файлдары; сенімді кілттер ондағы `trust/` ішінде",
        "Собственные файлы сервера; доверенные ключи — там же, в `trust/`",
    ),
    (
        "Trust the owner of a public key, or list the trusted keys",
        "Ашық кілттің иесіне сену немесе сенімді кілттерді көрсету",
        "Доверять владельцу открытого ключа или показать доверенные ключи",
    ),
    (
        "Version of the data: the release of Overture, or the date as YYMMDD",
        "Деректер нұсқасы: Overture шығарылымы немесе YYMMDD түріндегі күн",
        "Версия данных: выпуск Overture или дата в виде YYMMDD",
    ),
    (
        "Version of the source files; the newest downloaded by default",
        "Бастапқы файлдардың нұсқасы; әдепкіде — ең жаңа жүктелгені",
        "Версия исходных файлов; по умолчанию — новейшая загруженная",
    ),
    (
        "Where this installation is: online, on-premise or air-gapped. In air-gapped mode nothing here opens a connection to the internet",
        "Бұл орнату қайда тұр: online, on-premise немесе air-gapped. air-gapped режимінде мұнда ештеңе интернетке қосылмайды",
        "Где стоит эта установка: online, on-premise или air-gapped. В air-gapped отсюда ничто не соединяется с интернетом",
    ),
    (
        "Which data of Overture Maps to take. Buildings are large, more than a gigabyte for Kazakhstan; addresses do not cover every country",
        "Overture Maps-тің қандай деректерін алу. Ғимараттар үлкен, Қазақстан үшін гигабайттан асады; мекенжайлар барлық елді қамтымайды",
        "Какие данные Overture Maps взять. Здания велики, для Казахстана больше гигабайта; адреса есть не для всех стран",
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
