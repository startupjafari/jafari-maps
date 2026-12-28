//! Texts of the help, as in the descriptions of the arguments: English,
//! Kazakh, Russian.

pub const TEXTS: clitext::Table = &[
    (
        "A `.pub` file. Compare the fingerprint with its owner by another way than the one the file came",
        "`.pub` файлы. Бармақ ізін иесімен файл келген жолдан басқа жолмен салыстырыңыз",
        "Файл `.pub`. Отпечаток сверьте с владельцем не тем путём, каким пришёл файл",
    ),
    (
        "A cloudless satellite mosaic of the world, or of a part of it (Sentinel-2, 2021), as a file for the Data Center. After a break the same command goes on",
        "Әлемнің немесе оның бір бөлігінің бұлтсыз спутник мозаикасы (Sentinel-2, 2021), Деректер орталығына арналған файл. Үзілген соң сол пәрмен жалғастырады",
        "Безоблачная спутниковая мозаика мира или его части (Sentinel-2, 2021) — файл для Центра данных. После обрыва та же команда продолжит",
    ),
    (
        "Accept a download of up to this many megabytes. Larger plans than 100 MB are refused without it",
        "Осынша мегабайтқа дейін жүктеуге келісу. 100 МБ-тан асатын жүктеу онсыз орындалмайды",
        "Согласиться на загрузку до стольких мегабайт. Больше 100 МБ без этого не загружается",
    ),
    (
        "Add the relief of the world for small scales, made of the heights that `jmaps fetch planet --terrain` brings",
        "`jmaps fetch planet --terrain` әкелетін биіктіктерден ұсақ масштабтарға арналған әлем бедерін қосу",
        "Добавить рельеф мира для мелких масштабов из высот, которые приносит `jmaps fetch planet --terrain`",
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
        "Apply the daily changes since the extract of a region, build its map again and make it current. After a break the same command goes on",
        "Өңір үзіндісінен кейінгі күнделікті өзгерістерді қосып, картасын қайта жинап, қолданысқа қосу. Үзілсе, сол команда жалғастырады",
        "Применить дневные изменения, вышедшие после выгрузки региона, пересобрать карту и сделать её действующей. После обрыва та же команда продолжит",
    ),
    (
        "At most this many batches in one run",
        "Бір іске қосқанда ең көбі осынша топ",
        "Не больше стольких пачек за один запуск",
    ),
    (
        "Begin with the large countries: while the disk is empty there is room for their temporary files",
        "Үлкен елдерден бастау: диск бос кезде олардың уақытша файлдарына орын бар",
        "Начать с крупных стран: пока диск пуст, для их временных файлов есть место",
    ),
    (
        "Build a dataset from downloaded files and make it current",
        "Жүктелген файлдардан жинақ құрастырып, оны қолданысқа қосу",
        "Собрать набор из загруженных файлов и сделать его действующим",
    ),
    (
        "Build a part of the world map: with the ocean along its coast and without the overview of the rest of the world, which is a dataset of its own (`jmaps base`)",
        "Әлем картасының бөлігін жинау: жағалауындағы мұхитпен, бірақ әлемнің қалған бөлігінің шолуынсыз — ол бөлек жинақ (`jmaps base`)",
        "Собрать часть карты мира: с океаном у её берегов и без обзора остального мира — он отдельный набор (`jmaps base`)",
    ),
    (
        "Build again what is here from an older extract",
        "Ескірек үзіндіден жиналғандарды қайта жинау",
        "Пересобрать то, что собрано из более старой выгрузки",
    ),
    (
        "Build and check the countries that are not here yet",
        "Әлі жоқ елдерді жинап, тексеру",
        "Собрать и проверить страны, которых ещё нет",
    ),
    (
        "Build so many countries at once, large ones first. Small ones fill what is left of the memory",
        "Бір мезетте осынша елді жинау, алдымен үлкендері. Қалған жадты кішілері толтырады",
        "Собирать столько стран одновременно, начиная с больших. Остаток памяти занимают маленькие",
    ),
    (
        "Build the overview of the world that lies under all countries",
        "Барлық елдің астында жататын әлем шолуын жинау",
        "Собрать обзор мира, который лежит под всеми странами",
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
        "Copy the photographs of an installed source as WebP: four times smaller. Needs ffmpeg with libwebp; the server does not",
        "Орнатылған дереккөздің фотосуреттерін WebP түрінде көшіру: төрт есе кіші. libwebp бар ffmpeg керек; серверге керек емес",
        "Скопировать снимки установленного источника в WebP: вчетверо меньше. Нужен ffmpeg с libwebp; серверу он не нужен",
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
        "Cut a planet file into the extracts of all regions. After a break the same command goes on",
        "Ғаламшар файлын барлық өңірдің үзінділеріне кесу. Үзілсе, сол команда жалғастырады",
        "Разрезать файл планеты на выгрузки всех регионов. После обрыва та же команда продолжит работу",
    ),
    (
        "Cut by the outlines in this directory, `<name>.poly`, instead of by the regions of the world map",
        "Әлем картасының өңірлері бойынша емес, осы каталогтағы `<name>.poly` контурлары бойынша кесу",
        "Резать по контурам `<name>.poly` из этого каталога, а не по регионам карты мира",
    ),
    (
        "Data directory for the light dataset. The detailed one stays as it is",
        "Жеңіл жинақтың деректер каталогы. Толығы өзгеріссіз қалады",
        "Каталог данных для облегчённого набора. Подробный остаётся как есть",
    ),
    (
        "Data directory for the smaller datasets. The old ones stay as they are",
        "Кішірейтілген жинақтардың деректер каталогы. Ескілері өзгеріссіз қалады",
        "Каталог данных для уменьшенных наборов. Старые остаются как есть",
    ),
    (
        "Detailed relief for the overview of the world, or for a part of it (Copernicus DEM). Heights are downloaded piece by piece and deleted when they are used. After a break the same command goes on",
        "Әлем шолуына немесе оның бір бөлігіне арналған егжей-тегжейлі бедер (Copernicus DEM). Биіктіктер бөлік-бөлігімен жүктеледі, қолданылған соң өшіріледі. Үзілген соң сол пәрмен жалғастырады",
        "Подробный рельеф для основы мира или для её части (Copernicus DEM). Высоты загружаются по частям и удаляются, когда использованы. После обрыва та же команда продолжит",
    ),
    (
        "Directory for files in between, on a fast disk; `world/split` in the data directory by default",
        "Аралық файлдар каталогы, жылдам дискіде; әдепкіде дерек каталогындағы `world/split`",
        "Каталог промежуточных файлов, на быстром диске; по умолчанию `world/split` в каталоге данных",
    ),
    (
        "Directory for sheets and finished pieces, on a fast disk; `cache` in the data directory by default",
        "Парақтар мен дайын бөліктер каталогы, жылдам дискіде; әдепкіде дерек каталогындағы `cache`",
        "Каталог для листов и готовых частей, на быстром диске; по умолчанию `cache` в каталоге данных",
    ),
    (
        "Directory for the extracts. May be on a large and slow disk",
        "Үзінділер каталогы. Үлкен баяу дискіде болуы мүмкін",
        "Каталог для выгрузок. Может быть на большом медленном диске",
    ),
    (
        "Directory with GeoTIFF sheets of one degree: red, green and blue, 16 bits",
        "Бір градустық GeoTIFF парақтары бар каталог: қызыл, жасыл, көк, 16 бит",
        "Каталог с листами GeoTIFF в один градус: красный, зелёный, синий, 16 бит",
    ),
    (
        "Directory with `sources/` and `datasets/`",
        "`sources/` және `datasets/` бар қалта",
        "Каталог с `sources/` и `datasets/`",
    ),
    (
        "Directory with the extracts, `*.osm.pbf`, or one such file",
        "Үзінділер (`*.osm.pbf`) тұрған каталог немесе сондай бір файл",
        "Каталог с выгрузками `*.osm.pbf` или один такой файл",
    ),
    (
        "Distance between the heights that are downloaded",
        "Жүктелетін биіктіктердің арақашықтығы",
        "Расстояние между загружаемыми высотами",
    ),
    (
        "Distance between the points of the pictures",
        "Суреттер нүктелерінің арақашықтығы",
        "Расстояние между точками снимков",
    ),
    (
        "Do not delete the copies of the extracts in the data directory",
        "Дерек каталогындағы үзінді көшірмелерін жоймау",
        "Не удалять копии выгрузок в каталоге данных",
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
        "Download at most this many megabytes per second",
        "Секундына осынша мегабайттан артық жүктемеу",
        "Загружать не больше стольких мегабайт в секунду",
    ),
    (
        "Download one more source for the region instead of its map",
        "Өңірдің картасын емес, тағы бір дереккөзін жүктеу",
        "Загрузить ещё один источник региона вместо его карты",
    ),
    (
        "Download the heights of the country (Copernicus DEM, gigabytes) instead of its map; for `planet` those of the whole world for small scales (ETOPO 2022, 466 MB)",
        "Картаның орнына елдің биіктіктерін жүктеу (Copernicus DEM, гигабайттар); `planet` үшін — ұсақ масштабтарға арналған бүкіл әлем биіктіктері (ETOPO 2022, 466 МБ)",
        "Загрузить высоты страны (Copernicus DEM, гигабайты) вместо карты; для `planet` — высоты всего мира для мелких масштабов (ETOPO 2022, 466 МБ)",
    ),
    (
        "Download what goes with the map of a region: the overview of the world, heights, more sources. The map itself is brought with `import`",
        "Өңір картасына қосымшаларды жүктеу: әлем шолуы, биіктіктер, басқа дереккөздер. Картаның өзі `import` арқылы әкелінеді",
        "Загрузить то, что дополняет карту региона: обзор мира, высоты, другие источники. Саму карту приносят через `import`",
    ),
    (
        "Encrypt stored data with a new key. Stop the server first",
        "Сақталған деректерді жаңа кілтпен шифрлау. Алдымен серверді тоқтатыңыз",
        "Зашифровать данные новым ключом. Сначала остановите сервер",
    ),
    (
        "Extracts, as `jmaps world split` makes them: names with the date, `malta-261214.osm.pbf`. A file `….md5` next to one is checked",
        "`jmaps world split` жасайтын үзінділер: атауында күні бар, `malta-261214.osm.pbf`. Жанындағы `….md5` файлы тексеріледі",
        "Выгрузки, какие делает `jmaps world split`: имена с датой, `malta-261214.osm.pbf`. Файл `….md5` рядом проверяется",
    ),
    (
        "File to write, GeoJSON. The Data Center takes it too",
        "Жазылатын файл, GeoJSON. Оны Деректер орталығы да қабылдайды",
        "Файл, который будет записан, GeoJSON. Его принимает и Центр данных",
    ),
    (
        "File to write. A stopped run goes on",
        "Жазылатын файл. Тоқтаған жұмыс жалғасады",
        "Файл для записи. Прерванная работа продолжится",
    ),
    (
        "File to write. A stopped run goes on from `<file>.part`",
        "Жазылатын файл. Тоқтатылған іс `<файл>.part` файлынан жалғасады",
        "Файл результата. Прерванная работа продолжится с `<файл>.part`",
    ),
    (
        "Files downloaded at once",
        "Бір мезгілде жүктелетін файлдар",
        "Сколько файлов загружать одновременно",
    ),
    (
        "Forget the token instead",
        "Оның орнына токенді ұмыту",
        "Вместо этого забыть токен",
    ),
    (
        "Give a built dataset the finished heights of another one of the same region. Nothing else of it is built again",
        "Жиналған жинаққа сол өңірдің басқа жинағындағы дайын биіктіктерді қосу. Оның қалған бөлігі қайта жиналмайды",
        "Подключить к собранному набору готовые высоты из другого набора того же региона. Остальное не пересобирается",
    ),
    (
        "Hears speech for Jafari Nano, deploy/voice/listen.py or whisper-server: http://127.0.0.1:8691. On this machine or in --internal-net",
        "Jafari Nano үшін сөзді тыңдайды, deploy/voice/listen.py немесе whisper-server: http://127.0.0.1:8691. Осы компьютерде немесе --internal-net ішінде",
        "Распознаёт речь для Jafari Nano, deploy/voice/listen.py или whisper-server: http://127.0.0.1:8691. На этом компьютере или в --internal-net",
    ),
    (
        "ISO 3166-1 alpha-2 codes of the countries in it; needed with `--poly`",
        "Ондағы елдердің ISO 3166-1 alpha-2 кодтары; `--poly` үшін міндетті",
        "Коды ISO 3166-1 alpha-2 стран в нём; нужны вместе с `--poly`",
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
        "Jafari Nano, which understands requests to the map in plain words: http://127.0.0.1:8690. On this machine or in --internal-net",
        "Картаға қарапайым сөзбен айтылған өтініштерді түсінетін Jafari Nano: http://127.0.0.1:8690. Осы компьютерде немесе --internal-net ішінде",
        "Jafari Nano, который понимает просьбы к карте обычными словами: http://127.0.0.1:8690. На этом компьютере или в --internal-net",
    ),
    (
        "Keep so much free on the disk of a directory, as `/mnt/w:40GB`. Give the disk that really holds the data: on WSL that is a disk of Windows, and `df` inside shows space that is not there",
        "Каталог дискінде осынша бос орын қалдыру, мысалы `/mnt/w:40GB`. Дерек шын жатқан дискіні көрсетіңіз: WSL-де ол — Windows дискісі, ал ішіндегі `df` жоқ орынды көрсетеді",
        "Оставлять столько свободного места на диске каталога, например `/mnt/w:40GB`. Укажите диск, где данные лежат на деле: в WSL это диск Windows, а `df` внутри показывает место, которого нет",
    ),
    (
        "Keep the finished datasets here, on another disk; the data directory gets links to them",
        "Дайын жинақтарды осында, басқа дискіде сақтау; дерек каталогына сілтемелер қойылады",
        "Хранить готовые наборы здесь, на другом диске; в каталоге данных будут ссылки на них",
    ),
    (
        "Keep the map of a region up to date with OpenStreetMap",
        "Өңір картасын OpenStreetMap-пен бірге жаңартып отыру",
        "Поддерживать карту региона вместе с OpenStreetMap",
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
        "Leave out the routes; the same command without this adds them later from the same extract",
        "Бағыттарсыз; осы параметрсіз сол команда оларды сол үзіндіден кейін қосады",
        "Без маршрутов; та же команда без этого параметра добавит их потом из той же выгрузки",
    ),
    (
        "Leave out these parts",
        "Бұл бөліктерді қоспау",
        "Не включать эти части",
    ),
    (
        "Leave that version as it is and make a new one of this name with the same files and the heights",
        "Ол нұсқаны сол күйінде қалдырып, дәл сол файлдары мен биіктіктері бар осы атаулы жаңа нұсқа жасау",
        "Не трогать эту версию, а сделать новую с этим именем: с теми же файлами и с высотами",
    ),
    (
        "Let administrators of the first organization install, switch, export and delete map data in the browser. The data directory must be writable",
        "Бірінші ұйымның әкімшілеріне карта деректерін браузерде орнатуға, ауыстыруға, экспорттауға және жоюға рұқсат беру. Деректер қалтасына жазуға болатын болуы керек",
        "Разрешить администраторам первой организации ставить, переключать, выгружать и удалять данные карты в браузере. Каталог данных должен быть доступен на запись",
    ),
    (
        "Let the model also answer general questions in its own words. A small one is often wrong; what it says is marked",
        "Модельге жалпы сұрақтарға өз сөзімен жауап беруге рұқсат ету. Шағын модель жиі қателеседі; оның айтқаны белгіленеді",
        "Разрешить модели отвечать и на общие вопросы своими словами. Малая часто ошибается; её слова помечаются",
    ),
    (
        "List built datasets",
        "Құрастырылған жинақтар тізімі",
        "Список собранных наборов",
    ),
    (
        "List the regions of the world",
        "Әлем өңірлерінің тізімі",
        "Список регионов мира",
    ),
    (
        "Look for land in the open sea and sea on land in finished countries. A run does it too, after each country",
        "Дайын елдерден ашық теңіздегі құрлықты және құрлықтағы теңізді іздеу. Жинау да әр елден кейін осыны жасайды",
        "Искать в готовых странах сушу в открытом море и море на суше. Сборка делает это и сама, после каждой страны",
    ),
    (
        "Maintain the server's own database",
        "Сервердің өз дерекқорына қызмет көрсету",
        "Обслуживание базы самого сервера",
    ),
    (
        "Make a file of pictures for the map out of a satellite mosaic; the server takes it in the Data Center",
        "Жерсерік мозаикасынан картаға арналған суреттер файлын жасау; сервер оны «Деректер орталығында» қабылдайды",
        "Сделать из спутниковой мозаики файл снимков для карты; сервер принимает его в «Центре данных»",
    ),
    (
        "Make a larger update, for servers older than 0.3 and for those that answer `cannot_rebuild`",
        "0.3-тен ескі және `cannot_rebuild` деп жауап беретін серверлерге арналған үлкенірек жаңарту жасау",
        "Сделать дополнение побольше: для серверов старше 0.3 и для тех, что отвечают `cannot_rebuild`",
    ),
    (
        "Make a light copy of a detailed country, in a data directory of its own: the map for small scales, all settlements, the places the world knows and routes along the main roads",
        "Толық елдің жеңіл көшірмесін бөлек деректер каталогында жасау: ұсақ масштаб картасы, барлық елді мекен, әлемге белгілі орындар және басты жолдармен маршруттар",
        "Сделать облегчённую копию подробной страны в отдельном каталоге данных: карта мелких масштабов, все населённые пункты, известные миру места и маршруты по главным дорогам",
    ),
    (
        "Make again the map of countries whose sea was made by older rules. Routes and search stay as they are",
        "Теңізі ескі ережемен жасалған елдердің картасын қайта жинау. Бағыттар мен іздеу сол күйі қалады",
        "Собрать заново карту стран, море которых сделано по старым правилам. Маршруты и поиск остаются прежними",
    ),
    (
        "Make an update for servers that have this version",
        "Осы нұсқасы бар серверлерге жаңарту жасау",
        "Сделать дополнение для серверов, у которых есть эта версия",
    ),
    (
        "Make finished datasets smaller, in a data directory of their own: tiles that can be made of the objects are left out, heights are packed denser. Everything is compared with the old files. After a break the same command goes on",
        "Дайын жинақтарды бөлек деректер каталогында кішірейту: нысандардан жасауға болатын плиткалар сақталмайды, биіктіктер тығызырақ жазылады. Бәрі ескі файлдармен салыстырылады. Үзілсе, сол команда жалғастырады",
        "Уменьшить готовые наборы в отдельном каталоге данных: плитки, которые можно сделать из объектов, не хранятся, высоты пишутся плотнее. Всё сверяется со старыми файлами. После обрыва та же команда продолжит",
    ),
    (
        "Make it the current version; a running server follows",
        "Оны қолданыстағы нұсқа ету; жұмыс істеп тұрған сервер соған көшеді",
        "Сделать её действующей; работающий сервер перейдёт на неё сам",
    ),
    (
        "Make the countries of the world from a planet file, batch by batch",
        "Ғаламшар файлынан әлем елдерін топ-тобымен жасау",
        "Сделать страны мира из файла планеты, пачка за пачкой",
    ),
    (
        "Megabytes of memory for objects that are in use",
        "Қолданыстағы нысандарға арналған жад, мегабайт",
        "Память под используемые объекты, мегабайт",
    ),
    (
        "Memory for all builds that run at once",
        "Бір мезетте жүретін барлық жинауға берілетін жад",
        "Память на все сборки, которые идут одновременно",
    ),
    (
        "Memory for one build. A build that needs more is stopped, and routes are left out where they would",
        "Бір жинауға берілетін жад. Көбірек керек еткен жинау тоқтатылады, ал бағыттарға сыймайтын жерде олар жасалмайды",
        "Память на одну сборку. Сборку, которой нужно больше, останавливают, а где не хватит на маршруты, обходятся без них",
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
        "Name of the new version of the overview; the old one stays",
        "Әлем шолуының жаңа нұсқасының атауы; ескісі қалады",
        "Имя новой версии основы мира; прежняя остаётся",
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
        "Only a few regions that are hard in different ways: the date line, an extract with holes, the largest cities. Look at them before the rest",
        "Тек әр жағынан қиын бірнеше өңір: күн ауысу сызығы, ойықтары бар үзінді, ең ірі қалалар. Қалғанынан бұрын соларды қараңыз",
        "Только несколько регионов, трудных по-разному: линия перемены дат, выгрузка с дырами, крупнейшие города. Посмотрите их прежде остальных",
    ),
    (
        "Only make the new extract",
        "Тек жаңа үзіндіні жасау",
        "Только сделать новую выгрузку",
    ),
    (
        "Only regions of these continents, named as in the addresses of Geofabrik: `asia`, `europe`…",
        "Тек осы құрлықтардың өңірлері, атаулары Geofabrik мекенжайларындағыдай: `asia`, `europe`…",
        "Только регионы этих континентов, названных как в адресах Geofabrik: `asia`, `europe`…",
    ),
    (
        "Only regions with an extract of up to this many megabytes",
        "Тек үзіндісі осынша мегабайттан аспайтын өңірлер",
        "Только регионы с выгрузкой до стольких мегабайт",
    ),
    (
        "Only these files: tiles.jgf,search.jgf",
        "Тек осы файлдар: tiles.jgf,search.jgf",
        "Только эти файлы: tiles.jgf,search.jgf",
    ),
    (
        "Only these regions of `jmaps regions`; the whole world by default",
        "`jmaps regions` тізіміндегі тек осы өңірлер; әдепкіде бүкіл әлем",
        "Только эти регионы из `jmaps regions`; по умолчанию весь мир",
    ),
    (
        "Only these regions",
        "Тек осы өңірлер",
        "Только эти регионы",
    ),
    (
        "Only this rectangle: west,south,east,north in degrees",
        "Тек осы тіктөртбұрыш: батыс,оңтүстік,шығыс,солтүстік, градуспен",
        "Только этот прямоугольник: запад,юг,восток,север в градусах",
    ),
    (
        "Outline of the extract, the `.poly` file next to it at Geofabrik. Known already for the regions of `jmaps regions`",
        "Үзіндінің контуры, Geofabrik-те жанында жатқан `.poly` файлы. `jmaps regions` өңірлері үшін белгілі",
        "Контур выгрузки, файл `.poly` рядом с ней на Geofabrik. Для регионов из `jmaps regions` уже известен",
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
        "Pictures of a source in the state directory: `engine/sources/<source>.db`. It is only read; stop the server before you put the copy in its place",
        "Күй каталогындағы дереккөз суреттері: `engine/sources/<дереккөз>.db`. Ол тек оқылады; көшірмесін орнына қоярда серверді тоқтатыңыз",
        "Картинки источника в каталоге состояния: `engine/sources/<источник>.db`. Он только читается; перед заменой его копией остановите сервер",
    ),
    (
        "Pieces made at once: one is built while the next one is downloaded",
        "Бір мезгілде жасалатын бөліктер: бірі құрастырылғанда келесісі жүктеледі",
        "Сколько частей делать одновременно: пока одна собирается, загружается следующая",
    ),
    (
        "Proxies whose X-Forwarded-For is believed: 10.0.0.0/8",
        "X-Forwarded-For тақырыбына сенуге болатын проксилер: 10.0.0.0/8",
        "Прокси, чьему X-Forwarded-For можно верить: 10.0.0.0/8",
    ),
    (
        "Regions of all countries with their borders, people and open numbers, as a layer of the map. Nothing is downloaded",
        "Барлық елдердің облыстары: шекаралары, халқы және ашық көрсеткіштер — карта қабаты. Ештеңе жүктелмейді",
        "Области всех стран: границы, население и открытые показатели — слой карты. Ничего не загружается",
    ),
    (
        "File to write, GeoJSON",
        "Жазылатын файл, GeoJSON",
        "Файл для записи, GeoJSON",
    ),
    (
        "Directory with the tables: `gdp.csv`, `life.csv`, `une.csv` and `care.csv` of the OECD, `dose.csv`",
        "Кестелер каталогы: ЭЫДҰ-ның `gdp.csv`, `life.csv`, `une.csv`, `care.csv` және `dose.csv`",
        "Каталог с таблицами: `gdp.csv`, `life.csv`, `une.csv`, `care.csv` ОЭСР и `dose.csv`",
    ),
    (
        "The files of a server that is stopped now: the indexes of its maps and its layer of the population by cells",
        "Қазір тоқтатылған сервердің файлдары: карталарының индекстері және ұяшықтар бойынша халық қабаты",
        "Файлы сервера, который сейчас остановлен: индексы его карт и слой населения по ячейкам",
    ),
    (
        "Borders of regions that lie in several maps, made by the example `whole_borders` of `geobuild`",
        "Бірнеше картада жатқан облыстардың шекаралары: `geobuild` ішіндегі `whole_borders` мысалы жасайды",
        "Границы областей, которые лежат в нескольких картах: их делает пример `whole_borders` из `geobuild`",
    ),
    (
        "The file is there already: only put it into the server",
        "Файл дайын: оны тек серверге орнату",
        "Файл уже есть: только установить его в сервер",
    ),
    (
        "Only these countries, two letters each",
        "Тек осы елдер, әрқайсысы екі әріп",
        "Только эти страны, по две буквы",
    ),
    (
        "Articles: `ru=FILE.zim`, the fullest first",
        "Мақалалар: `ru=FILE.zim`, алдымен ең толығы",
        "Статьи: `ru=FILE.zim`, самые полные первыми",
    ),
    (
        "Put together the base of knowledge that answers of Jafari Nano quote: facts of Wikidata and articles of Wikipedia from ZIM files",
        "Jafari Nano жауаптары сүйенетін білім қорын жинау: Wikidata деректері және ZIM файлдарындағы Wikipedia мақалалары",
        "Собрать базу знаний, на которую опираются ответы Jafari Nano: факты Wikidata и статьи Википедии из файлов ZIM",
    ),
    (
        "Subjects with their facts, a line of JSON each (`tools/know`)",
        "Тақырыптар мен олардың деректері, әрқайсысы JSON бір жолы (`tools/know`)",
        "Темы с их фактами, по строке JSON на каждую (`tools/know`)",
    ),
    (
        "Public webcams that OpenStreetMap knows, out of the extracts of the countries, as a layer of the map. Nothing is downloaded",
        "OpenStreetMap білетін көпшілікке ашық веб-камералар: ел үзінділерінен карта қабаты. Ештеңе жүктелмейді",
        "Публичные веб-камеры, известные OpenStreetMap, из выгрузок стран — слой карты. Ничего не загружается",
    ),
    (
        "Put the layer into the server that keeps its files in this directory and is stopped now",
        "Қабатты файлдарын осы каталогта сақтайтын, қазір тоқтатылған серверге орнату",
        "Установить слой в сервер, который хранит свои файлы в этом каталоге и сейчас остановлен",
    ),
    ("Quality of WebP", "WebP сапасы", "Качество WebP"),
    (
        "Rebuild only these parts; the others must exist already",
        "Тек осы бөліктерді қайта құрастыру; қалғандары бұрыннан болуы керек",
        "Пересобрать только эти части; остальные уже должны быть",
    ),
    (
        "Region of `jmaps regions`: outside of it the picture ends softly. Otherwise it ends with the sheets",
        "`jmaps regions` тізіміндегі өңір: оның сыртында сурет біртіндеп жоғалады. Онсыз ол парақтармен бірге бітеді",
        "Регион из `jmaps regions`: за его границей снимок плавно сходит на нет. Без него он кончается вместе с листами",
    ),
    (
        "Regions; all that have a current version by default",
        "Өңірлер; көрсетілмесе — қолданыстағы нұсқасы барлардың бәрі",
        "Регионы; по умолчанию все, у которых есть действующая версия",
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
        "Round coordinates of objects to so many 1e-7 degrees; 10 moves nothing by more than 8 cm. The tiles are built again",
        "Нысандардың координаталарын осынша 1e-7 градусқа дейін дөңгелектеу; 10 болса, ештеңе 8 см-ден артық жылжымайды. Плиткалар қайта жиналады",
        "Округлить координаты объектов до стольких 1e-7 градуса; при 10 ничего не сдвигается больше чем на 8 см. Плитки собираются заново",
    ),
    (
        "Leave out heights deeper than this zoom",
        "Осы масштабтан тереңірек биіктіктерді қалдырып кету",
        "Не хранить высоты глубже этого масштаба",
    ),
    (
        "Round heights by up to so many metres",
        "Биіктіктерді осынша метрге дейін дөңгелектеу",
        "Округлить высоты не больше чем на столько метров",
    ),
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
        "Say what it takes and stop. The sizes of all files are asked for, about 2 KB each",
        "Не керек екенін айтып, тоқтау. Барлық файлдың өлшемі сұралады, әрқайсысына шамамен 2 КБ",
        "Сказать, сколько это займёт, и остановиться. Спрашиваются размеры всех файлов, около 2 КБ на каждый",
    ),
    (
        "Say which part of the world a built dataset answers for",
        "Жиналған жинақ әлемнің қай бөлігіне жауап беретінін көрсету",
        "Указать, за какую часть мира отвечает собранный набор",
    ),
    (
        "Show what a run would do, from small countries to large ones",
        "Іске қосу не істейтінін көрсету, шағын елдерден үлкендеріне қарай",
        "Показать, что сделает запуск, от малых стран к крупным",
    ),
    (
        "Show what changed on the map between two built versions",
        "Құрастырылған екі нұсқаның арасында картада не өзгергенін көрсету",
        "Показать, что изменилось на карте между двумя собранными версиями",
    ),
    (
        "Show what is done, what failed and what it took",
        "Не істелгенін, не шықпағанын және қанша кеткенін көрсету",
        "Показать, что сделано, что не удалось и сколько это заняло",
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
        "Source the pictures are for, such as `esa-worldcover-s2`",
        "Суреттер арналған дереккөз, мысалы `esa-worldcover-s2`",
        "Источник, для которого снимки, например `esa-worldcover-s2`",
    ),
    (
        "Sources of one batch, megabytes. A batch is a place to stop and look",
        "Бір топтың үзінділері, мегабайт. Топ аяқталғанда тоқтап қарауға болады",
        "Исходники одной пачки, мегабайты. После пачки удобно остановиться и посмотреть",
    ),
    (
        "Space that must stay free: a directory of a disk and a size",
        "Бос қалуы тиіс орын: диск каталогы мен мөлшері",
        "Место, которое должно остаться свободным: каталог диска и размер",
    ),
    (
        "Speaks for Jafari Nano, deploy/voice/speak.py: http://127.0.0.1:8692",
        "Jafari Nano орнына сөйлейді, deploy/voice/speak.py: http://127.0.0.1:8692",
        "Говорит за Jafari Nano, deploy/voice/speak.py: http://127.0.0.1:8692",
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
        "Stop when the files in between take more than this",
        "Аралық файлдар бұдан көп орын алса, тоқтау",
        "Остановиться, если промежуточные файлы займут больше",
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
        "Take the changes from this directory and open no connection. It has the files as the source has them: `000/005/217.osc.gz` and `000/005/217.state.txt`",
        "Өзгерістерді осы каталогтан алу, ешқандай қосылым ашпау. Файлдар дереккөздегідей орналасады: `000/005/217.osc.gz` және `000/005/217.state.txt`",
        "Взять изменения из этого каталога и не открывать соединений. Файлы лежат как у источника: `000/005/217.osc.gz` и `000/005/217.state.txt`",
    ),
    (
        "The OSM extract the country was built from; without it there are no routes",
        "Ел жиналған OSM үзіндісі; онсыз маршруттар болмайды",
        "Выгрузка OSM, из которой собрана страна; без неё не будет маршрутов",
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
        "The dataset that has the heights: its directory with `manifest.json`, here or in the data of another installation. By default the newest other version of the region",
        "Биіктіктері бар жинақ: осындағы немесе басқа орнату деректеріндегі `manifest.json` бар каталогы. Әдепкіде — өңірдің ең жаңа басқа нұсқасы",
        "Набор, в котором есть высоты: его каталог с `manifest.json`, здесь или в данных другой установки. По умолчанию — самая новая другая версия региона",
    ),
    (
        "The deepest zoom of the heights: at 11 they are 50 m apart in the middle of Kazakhstan, at 12 25 m, as fine as Copernicus DEM is",
        "Биіктіктердің ең терең масштабы: 11-де Қазақстанның ортасында олардың арасы 50 м, 12-де 25 м, Copernicus DEM дәлдігіндей",
        "Самый подробный масштаб высот: при 11 между ними 50 м в середине Казахстана, при 12 — 25 м, подробнее Copernicus DEM не бывает",
    ),
    (
        "The deepest zoom with detail of its own; a deeper one magnifies it",
        "Өз бөлшектері бар ең терең масштаб; одан тереңі соны үлкейтеді",
        "Самый глубокий масштаб со своими подробностями; глубже он просто увеличивается",
    ),
    (
        "The deepest zoom; by default as deep as the sheets go",
        "Ең терең масштаб; әдепкіде парақтардың дәлдігіне сай",
        "Самый подробный масштаб; по умолчанию — насколько хватает листов",
    ),
    (
        "The model Jafari Nano is asked for",
        "Jafari Nano-дан сұралатын модель",
        "Модель, которую просят у Jafari Nano",
    ),
    (
        "The planet, `planet-<YYMMDD>.osm.pbf`. The MD5 in `….md5` next to it is checked on the way",
        "Ғаламшар, `planet-<YYMMDD>.osm.pbf`. Жанындағы `….md5` ішіндегі MD5 жол-жөнекей тексеріледі",
        "Планета, `planet-<YYMMDD>.osm.pbf`. MD5 из `….md5` рядом проверяется попутно",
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
        "The version that gets them; the current one by default",
        "Биіктіктерді алатын нұсқа; әдепкіде қолданыстағысы",
        "Версия, которая их получит; по умолчанию действующая",
    ),
    (
        "Tiles from this zoom are left out and made of the objects when asked for; 0 keeps all of them",
        "Осы масштабтан бастап плиткалар сақталмай, сұралғанда нысандардан жасалады; 0 болса, бәрі сақталады",
        "Плитки с этого масштаба не хранятся и делаются из объектов по запросу; 0 — хранить все",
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
    (
        "Write a signed update here (.jmp) for servers that have the version that was current before",
        "Бұрын қолданыста болған нұсқасы бар серверлерге арналған қол қойылған жаңартуды (.jmp) осында жазу",
        "Записать сюда подписанное дополнение (.jmp) для серверов, где стоит прежняя действующая версия",
    ),
    (
        "Hears speech for Jafari Nano, deploy/voice/listen.py or whisper-server: http://127.0.0.1:8691. On this machine or in --internal-net",
        "Jafari Nano үшін сөзді таниды, deploy/voice/listen.py немесе whisper-server: http://127.0.0.1:8691. Осы компьютерде немесе --internal-net ішінде",
        "Распознаёт речь для Jafari Nano, deploy/voice/listen.py или whisper-server: http://127.0.0.1:8691. На этой машине или в --internal-net",
    ),
    (
        "Jafari Nano, which understands requests to the map in plain words: http://127.0.0.1:8690. On this machine or in --internal-net",
        "Картаға қарапайым сөзбен айтылған өтініштерді түсінетін Jafari Nano: http://127.0.0.1:8690. Осы компьютерде немесе --internal-net ішінде",
        "Jafari Nano, который понимает просьбы к карте обычными словами: http://127.0.0.1:8690. На этой машине или в --internal-net",
    ),
    (
        "Let the model also answer general questions in its own words. A small one is often wrong; what it says is marked",
        "Модель жалпы сұрақтарға да өз сөзімен жауап берсін. Шағын модель жиі қателеседі; оның айтқаны белгіленеді",
        "Разрешить модели отвечать и на общие вопросы своими словами. Маленькая часто ошибается; её слова помечены",
    ),
    (
        "Speaks for Jafari Nano, deploy/voice/speak.py: http://127.0.0.1:8692",
        "Jafari Nano жауаптарын дауыстап айтады, deploy/voice/speak.py: http://127.0.0.1:8692",
        "Озвучивает ответы Jafari Nano, deploy/voice/speak.py: http://127.0.0.1:8692",
    ),
    (
        "The model Jafari Nano is asked for",
        "Jafari Nano-дан сұралатын модель",
        "Какую модель спрашивать у Jafari Nano",
    ),
    (
        "Directory with the files of the archives; `<data>/sources/moon` by default",
        "Мұрағат файлдары тұрған каталог; әдепкіде `<data>/sources/moon`",
        "Каталог с файлами архивов; по умолчанию `<data>/sources/moon`",
    ),
    (
        "What would be downloaded and how large it is; nothing is downloaded",
        "Не жүктелетіні және оның көлемі; ештеңе жүктелмейді",
        "Что будет загружено и сколько это; ничего не загружается",
    ),
    (
        "Download maps and tables of the Moon from the archives of NASA, USGS and the IAU. After a break the same command goes on",
        "Ай карталары мен кестелерін NASA, USGS және IAU мұрағаттарынан жүктеу. Үзілген соң сол пәрмен жалғастырады",
        "Загрузить карты и таблицы Луны из архивов NASA, USGS и МАС. После обрыва та же команда продолжит",
    ),
    (
        "Take files of a product that were brought here by hand, after a check of their sums",
        "Қолмен әкелінген өнім файлдарын бақылау сомасын тексеріп қабылдау",
        "Принять файлы продукта, принесённые вручную, с проверкой контрольных сумм",
    ),
    (
        "Build heights, layers, names and search out of the sources and make the dataset the current one. After a break the same command goes on",
        "Дереккөздерден биіктіктерді, қабаттарды, атауларды және іздеуді жинап, жинақты ағымдағы ету. Үзілген соң сол пәрмен жалғастырады",
        "Собрать из источников высоты, слои, названия и поиск и сделать набор текущим. После обрыва та же команда продолжит",
    ),
    (
        "Check the sources and the built dataset, whichever is here: sums, heights, layers, search",
        "Бар дереккөздер мен жиналған жинақты тексеру: сомалар, биіктіктер, қабаттар, іздеу",
        "Проверить источники и собранный набор, что из этого есть: суммы, высоты, слои, поиск",
    ),
    (
        "List the layers of the current dataset: source, resolution, license",
        "Ағымдағы жинақтың қабаттары: дереккөзі, дәлдігі, лицензиясы",
        "Слои текущего набора: источник, разрешение, лицензия",
    ),
    (
        "How much: small is the whole Moon roughly, up to 600 MB; standard adds mosaics of about 100 m, full adds local pictures and heights",
        "Көлемі: small — бүкіл Ай шамамен, 600 МБ-қа дейін; standard шамамен 100 м мозаикаларды, full жергілікті суреттер мен биіктіктерді қосады",
        "Сколько: small — вся Луна грубо, до 600 МБ; standard добавляет мозаики около 100 м, full — местные снимки и высоты",
    ),
    (
        "Only for these layers",
        "Тек осы қабаттар үшін",
        "Только для этих слоёв",
    ),
    (
        "Product, as `jmaps moon plan` names it",
        "`jmaps moon plan` көрсететін өнім атауы",
        "Продукт, как его называет `jmaps moon plan`",
    ),
    (
        "This version of the dataset instead of the current one",
        "Жинақтың ағымдағысының орнына осы нұсқасы",
        "Эта версия набора вместо текущей",
    ),
    (
        "Version of the dataset; by default the date of today",
        "Жинақ нұсқасы; әдепкіде бүгінгі күн",
        "Версия набора; по умолчанию сегодняшняя дата",
    ),
    (
        "Directory for unfinished files, best on a fast disk",
        "Аяқталмаған файлдар каталогы, жылдам дискіде болғаны жақсы",
        "Каталог для незаконченных файлов, лучше на быстром диске",
    ),
    (
        "The deepest zoom of the heights; by default as deep as the sources go",
        "Биіктіктердің ең ірі масштабы; әдепкіде дереккөздер жеткен жерге дейін",
        "Самый крупный масштаб высот; по умолчанию — насколько хватает источников",
    ),
    (
        "`layers.json` as it is, for programs",
        "`layers.json` өзгеріссіз, бағдарламалар үшін",
        "`layers.json` как есть, для программ",
    ),
    (
        "The map of the Moon: download open data, build, check",
        "Ай картасы: ашық деректерді жүктеу, жинау, тексеру",
        "Карта Луны: загрузка открытых данных, сборка, проверка",
    ),
    (
        "Write tiles, numbers or relief of the dataset for other programs. The ending of the file says what: .pmtiles, .mbtiles, .tif, .zip (3D Tiles)",
        "Жинақтың тайлдарын, сандарын немесе бедерін басқа бағдарламаларға жазу. Түрін файл жалғауы айтады: .pmtiles, .mbtiles, .tif, .zip (3D Tiles)",
        "Записать тайлы, числа или рельеф набора для других программ. Вид задаёт окончание файла: .pmtiles, .mbtiles, .tif, .zip (3D Tiles)",
    ),
    (
        "Add a file of another program to the dataset: tiles (.pmtiles, .mbtiles), a GeoTIFF or 3D Tiles (.zip). It becomes a new version; the one before stays as it is",
        "Жинаққа басқа бағдарламаның файлын қосу: тайлдар (.pmtiles, .mbtiles), GeoTIFF немесе 3D Tiles (.zip). Жаңа нұсқа шығады, бұрынғысы өзгермейді",
        "Добавить в набор файл другой программы: тайлы (.pmtiles, .mbtiles), GeoTIFF или 3D Tiles (.zip). Получится новая версия, прежняя не меняется",
    ),
    (
        "Layer, as `jmaps moon layers` names it, or `terrain`",
        "`jmaps moon layers` көрсететін қабат немесе `terrain`",
        "Слой, как его называет `jmaps moon layers`, или `terrain`",
    ),
    (
        "Part of the body for tiles: main, north or south",
        "Тайлдар үшін дененің бөлігі: main, north немесе south",
        "Часть тела для тайлов: main, north или south",
    ),
    (
        "Columns of the GeoTIFF",
        "GeoTIFF файлындағы бағандар саны",
        "Число столбцов GeoTIFF",
    ),
    (
        "West, south, east and north in degrees, for 3D Tiles and GeoTIFF",
        "Батысы, оңтүстігі, шығысы, солтүстігі градуспен, 3D Tiles және GeoTIFF үшін",
        "Запад, юг, восток и север в градусах, для 3D Tiles и GeoTIFF",
    ),
    (
        "How many times 3D Tiles are halved at most",
        "3D Tiles ең көбі неше рет екіге бөлінеді",
        "Сколько раз 3D Tiles делятся пополам, не больше",
    ),
    (
        "One file; of tiles up to three, for main, north and south",
        "Бір файл; тайлдар үшеуге дейін: main, north және south",
        "Один файл; тайлов до трёх — для main, north и south",
    ),
    (
        "What the layer is: a file with one entry of `layers.json`. Needed for tiles and GeoTIFF",
        "Қабаттың сипаттамасы: `layers.json` бір жазбасы бар файл. Тайлдар мен GeoTIFF үшін керек",
        "Что это за слой: файл с одной записью `layers.json`. Нужен для тайлов и GeoTIFF",
    ),
    (
        "Name of a set of 3D Tiles",
        "3D Tiles жинағының атауы",
        "Имя набора 3D Tiles",
    ),
    (
        "Source of the set, as the registry of licenses names it",
        "Жинақтың дереккөзі, лицензиялар тізіліміндегі атауымен",
        "Источник набора, как он назван в реестре лицензий",
    ),
    (
        "Version of the new dataset",
        "Жаңа жинақтың нұсқасы",
        "Версия нового набора",
    ),
    (
        "Parts of the body in the order of the files: main, north, south",
        "Дененің бөліктері файлдар ретімен: main, north, south",
        "Части тела в порядке файлов: main, north, south",
    ),
    (
        "Do not make the new version the current one",
        "Жаңа нұсқаны ағымдағы етпеу",
        "Не делать новую версию текущей",
    ),
    ("File to write", "Жазылатын файл", "Файл, который записать"),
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
