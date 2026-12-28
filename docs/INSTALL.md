# Установка и эксплуатация

Программа и карты поставляются отдельно: **поставка** (каталог или архив из `./deploy.sh bundle`) ставит сервер, **пакеты
карты и слоёв** (`.jmp`, [PACKAGES.md](PACKAGES.md)) привозят данные. Обе вещи подписаны, обеим интернет не нужен. Пакеты готовит
отдельная программа — **Data Hub** (`jmaps-hub`, [DATA_HUB.md](DATA_HUB.md)); она есть в той же поставке.

## Какой режим выбрать

| | Online | On-Premise | Air-Gapped |
|---|---|---|---|
| `JMAPS_MODE` | `online` | `on-premise` (по умолчанию) | `air-gapped` |
| Где стоит | сервер с доступом в интернет | внутренняя сеть, интернет есть у администратора | сеть без интернета |
| Откуда карта | файл OSM через `jmaps import`, `build` на месте или пакет | пакет или сборка на месте | только пакет |
| Открытые источники (землетрясения, погода…) | сервер берёт сам: встроенные без ключа включены | выключены; администратор включает, выход — через шлюз | только пакетами слоёв |
| Внутренние источники организации | из сетей `JMAPS_INTERNAL_NET` | то же | то же |
| Репозиторий обновлений `JMAPS_UPDATES_URL` | любой | любой | только адрес из `JMAPS_INTERNAL_NET` |
| Шлюз `JMAPS_GATEWAY` | можно | можно | сервер не запустится |
| `jmaps fetch` | да | да | отказ до открытия соединения |
| LDAP | любой адрес | любой адрес | только частные адреса |

Код один. Веб-приложение, шрифты и карта во всех режимах раздаются с самого сервера. Наружу он обращается только за данными
источников, по расписанию и без сведений о пользователях; `JMAPS_NO_SOURCES=true` отключает и это. В `air-gapped` исходящих
соединений нет, кроме внутренних адресов, которые вы назвали сами, и каталога LDAP.

### Online

```
JMAPS_MODE=online
JMAPS_MANAGE_DATA=true                    # Центр обновлений и управление источниками в браузере
JMAPS_CONTACT=maps@example.kz             # без контакта источники, которые его требуют, не работают; адрес уходит им
```

### On-premise: шлюз и внутренний репозиторий

Интернет есть у одной машины — Data Hub (раздел 4), сервер видит только её. Если нужны источники прямо из интернета, выход
даёт прокси организации — на нём же и список разрешённых узлов:

```
JMAPS_MODE=on-premise
JMAPS_MANAGE_DATA=true
JMAPS_INTERNAL_NET=10.20.0.7/32,10.20.8.0/24   # репозиторий; камеры, датчики, свои API
JMAPS_UPDATES_URL=https://10.20.0.7:9240  # Data Hub
JMAPS_INTERNAL_CA=/etc/jafari-maps/ca.crt # свой центр сертификации, раздел 8
JMAPS_GATEWAY=http://10.20.0.5:3128       # необязательно
```

- `JMAPS_INTERNAL_NET` — самая узкая сеть, лучше отдельные узлы (`10.20.0.7/32`): только этот список отделяет источники от
  остальных внутренних служб.
- Через шлюз сервер не видит, куда на самом деле ушло соединение, поэтому частные сети и адреса метаданных облака обязан закрыть
  сам шлюз.
- `JMAPS_INTERNAL_CA` действует только для адресов из `JMAPS_INTERNAL_NET` и вдобавок к центрам системы. Прочесть репозиторий может любой,
  кто достанет до порта Data Hub, и по HTTPS тоже, пока вы не завели токены (раздел 4).

### Air-gapped

```
JMAPS_MODE=air-gapped
JMAPS_MANAGE_DATA=true
#JMAPS_INTERNAL_NET=10.20.0.0/16          # только если внутри есть свои источники или репозиторий
```

**DNS.** Если в `JMAPS_INTERNAL_NET` что-то есть, имя внутреннего источника или репозитория спрашивают у системного DNS, а само
имя — это уже сведения. DNS-сервер изолированной сети не должен пересылать запросы наружу; надёжнее указывать адреса или `/etc/hosts`.

Пакеты приезжают на носителе (раздел 5). Запрет выхода поставьте и снаружи программы — правилом экрана или systemd. Второе
разрешает службе только названные адреса, в обе стороны, поэтому перечислите сети пользователей:

```ini
# systemctl edit jafari-maps
[Service]
IPAddressDeny=any
IPAddressAllow=localhost 10.0.0.0/8
```

## Требования

- Linux x86_64 с glibc 2.35 или новее (Ubuntu 22.04, Debian 12 и новее; установка проверена на Debian 13), либо Docker Engine с Compose 2.24+. Поставка для
  другой архитектуры собирается на ней же.
- Для проверки подписи — `openssl` 3.
- Место, память, время — измерено на карте Казахстана с рельефом (набор 2,09 ГБ), 4 ядра:

| | Измерено 23.12.2026 |
|---|---|
| Поставка | архив 59 МБ; программа и веб-приложение на диске — 34 МБ |
| Полный пакет карты | 1,70 ГБ; установленный набор — 2,09 ГБ; на время установки нужны оба |
| Установка карты из пакета | 12 с |
| Запуск до готовности (со сверкой сумм всей карты) | 6 с |
| Память процесса после запуска | 161 МБ, из них 62 МБ своих, остальное — файлы карты |
| После поиска и маршрута Алматы — Астана | 391 МБ, из них 153 МБ своих |

Для других стран и под нагрузкой не измерялось. Файлы карты отображаются в память: свободная память ускоряет ответы, но занята
она кэшем системы и освобождается по первому требованию.

## 1. Собрать поставку (где есть интернет)

```sh
./deploy.sh bundle                       # с образом контейнера; без Docker — bundle --no-image
./deploy.sh package create kazakhstan --key .deploy/release.key --out kz.jmp
```

Результат — `.deploy/bundles/jafari-maps-<версия>-linux-<архитектура>.tar.gz` и такой же каталог:

| | |
|---|---|
| `bin/jmaps`, `bin/jmaps-hub`, `web/` | сервер и утилита, Data Hub, веб-приложение (те же, что в образе) |
| `image/` | образ контейнера для `docker load` |
| `install.sh`, `systemd/` | установка на Linux |
| `compose/`, `kubernetes/`, `monitoring/` | Docker Compose, Kubernetes, правила Prometheus |
| `licenses/` | лицензии зависимостей и SBOM — `sbom.cdx.json` (CycloneDX 1.6: Rust, npm, пакеты Debian образа) |
| `SHA256SUMS`, `SHA256SUMS.sig` | суммы всех файлов и их подпись Ed25519 |

`bundle --unsigned` собирает архив без подписи: подписать его можно на другой машине, где есть только ключ и openssl, — `deployments/sign-bundle.sh <каталог> <ключ>`.

Ключ издателя создаётся при первой сборке: `.deploy/release.key` (0600). **Сделайте его копию и храните отдельно**: без него
обновление не примет ни один уже установленный сервер. Рядом `.pub` — открытый ключ; его или его отпечаток
передайте на серверы **не вместе с поставкой**: кто может подменить поставку, подменит и ключ в ней.

Пакет карты можно вложить в поставку (`bundle --map kz.jmp`) или везти отдельно.

## 2. Установить на сервере

Сценарий, который проверяет сам себя, ничего не доказывает, поэтому первый раз подпись проверьте до его запуска — `openssl`
и ключом, полученным отдельно:

```sh
tar -xzf jafari-maps-*.tar.gz && cd jafari-maps-*/
{ echo '-----BEGIN PUBLIC KEY-----'; echo "MCowBQYDK2VwAyEA$(awk '{print $NF}' ~/release.key.pub)"; echo '-----END PUBLIC KEY-----'; } >/tmp/k.pem
openssl pkeyutl -verify -pubin -inkey /tmp/k.pem -rawin -in SHA256SUMS -sigfile SHA256SUMS.sig &&
  sha256sum --check --quiet SHA256SUMS &&
  sudo ./install.sh install --key ~/release.key.pub     # или --fingerprint xxxx:xxxx:…
```

Установка создаёт пользователя `jafari-maps`, службу `jafari-maps` и ежедневную копию состояния. Интернет не используется.

| | |
|---|---|
| `/opt/jafari-maps/current` | действующая версия программы; рядом `previous` |
| `/etc/jafari-maps/maps.env` | настройки; обновления их не трогают |
| `/var/lib/jafari-maps/data` | карты |
| `/var/lib/jafari-maps/state` | учётные записи, места, слои, **ключ шифрования `master.key`** (0700) |
| `/var/backups/jafari-maps` | копии состояния |

Без прав root всё то же ставится в один каталог: `./install.sh install --root ~/maps --key …`, запуск — `…/install.sh run`.

**Настройки** — в `maps.env`: режим, адрес, TLS, закрытый доступ. После правки — `systemctl restart jafari-maps`. По умолчанию сервер
слушает только `127.0.0.1`.

**Первый вход.** Ключ для создания владельца сервер печатает при запуске: `journalctl -u jafari-maps`.

### По ssh с машины, где собрана поставка

```sh
./deploy.sh server install --host admin@maps.example.kz          # --hub — машина Data Hub
./deploy.sh server update                                        # хост — из DEPLOY_HOST
./deploy.sh server status                                        # и logs, down, backup
./deploy.sh server rollback [--restore-state]
```

Берётся готовая поставка `.deploy/bundles` нынешней версии (другая — `install 0.3.0`). Скрипт сверяет её подпись, копирует архив, сверяет его сумму на той стороне и
запускает тот же `install.sh`, поэтому всё сказанное в разделах 2 и 6 действует и здесь: копия состояния, ожидание ответа, возврат прежней версии, если
новая не ответила. При установке передаётся ваш `release.key.pub`; при обновлении сервер сверяет поставку с ключом, которому уже
поверил. Обрыв связи посреди установки её не прерывает — потом посмотрите `server status`.

Нужны вход по ключу без вопросов (`BatchMode`; ключ узла примите заранее обычным `ssh`) и root или `sudo` без пароля. Паролей скрипт не спрашивает и настроек
сервера не меняет: `maps.env`, сертификаты и карты — как в разделах ниже.

## 3. Установить карту

```sh
alias maps='sudo -u jafari-maps JMAPS_DATA=/var/lib/jafari-maps/data JMAPS_STATE=/var/lib/jafari-maps/state JMAPS_MODE=air-gapped /opt/jafari-maps/current/bin/jmaps'
maps package trust /tmp/office.key.pub        # напечатает отпечаток: сверьте с издателем
maps package install /tmp/kz.jmp --activate   # файл должен быть доступен пользователю jafari-maps
```

Доверие к издателю карт задаётся отдельно от доверия к издателю программы: это могут быть разные люди. Работающий сервер замечает новую
версию за несколько секунд, перезапуск не нужен. Прерванную установку продолжает та же команда.

Обновление карты — пакет-дополнение (`package create --base <версия на сервере>`). Откат карты — `maps use kazakhstan <прежняя версия>`:
прежние версии остаются, пока их не удалят.

**Из браузера** (Map Data Center): `JMAPS_MANAGE_DATA=true` в `maps.env`. Управляют только администраторы первой организации. Для
выгрузки пакетов с этого сервера нужен его ключ: `maps package keygen --name server /var/lib/jafari-maps/state/package.key`.

Каталог карт при этом должен быть доступен на запись, иначе сервер не запустится, а `datasets`, `packages` и `staging` — лежать на
одной файловой системе: не выносите их на разные диски ни ссылками, ни монтированием. Исключение — отдельные готовые
версии, которые вынесла `maps world run --store`: службе нужен доступ к тому каталогу. Скачать выгруженный пакет через API нельзя:
заберите его на самом сервере из `/var/lib/jafari-maps/data/packages`. Доверенные ключи тоже добавляет только администратор узла
(`package trust`), после этого установка доступна из браузера.

**Сборка на месте** (Online, On-Premise): `maps fetch kazakhstan` принесёт обзор мира и скажет, какой файл скачать; затем
`maps import kazakhstan --source osm --version <ГГММДД> <файл>` и `maps build kazakhstan`; см. [DATASETS.md](DATASETS.md).

**Луна** (по желанию) — такой же набор рядом с земными, Земле она не нужна. Без интернета — пакетом: `maps package install /tmp/moon.jmp --activate`.
На месте: `maps moon plan` скажет, сколько качать, затем `maps moon fetch --confirm-mb 600`, `maps moon build` и `maps moon check`. Из исходников всё делает
`./deploy.sh moon get`, обновляет та же команда; готовый пакет ставит `./deploy.sh moon install moon.jmp`. Состав и ступени — [MOON_SOURCES.md](MOON_SOURCES.md).

## 4. Data Hub на отдельной машине

Data Hub получает открытые данные, собирает подписанные пакеты и раздаёт их репозиторием. Ему нужны интернет и ключ подписи, поэтому
он живёт отдельно от сервера карт: установщик откажет поставить их рядом.

```sh
sudo ./install.sh install --hub --key ~/release.key.pub
sudo -u jafari-maps /opt/jafari-maps/current/bin/jmaps package keygen --name "Data Hub" /var/lib/jafari-maps/package.key
sudo install -o jafari-maps -g jafari-maps -m 0600 /var/lib/jafari-maps/package.key /etc/jafari-maps/package.key
sudo rm /var/lib/jafari-maps/package.key      # .pub рядом — раздать серверам
sudo systemctl restart jafari-maps-hub jafari-maps-hub-serve
```

| | |
|---|---|
| `jafari-maps-hub` | расписание: получить → упаковать → опубликовать; что именно — `HUB_ARGS` в `hub.env`. Без `/etc/jafari-maps/package.key` не запускается |
| `jafari-maps-hub-serve` | раздача репозитория, `JMAPS_HUB_LISTEN` (127.0.0.1:9240), для сети — HTTPS. Ключа подписи и ключей источников не видит |
| `/etc/jafari-maps/hub.env` | шлюз, контакт, адрес, сертификат, внутренние сети и их центр |
| `/var/lib/jafari-maps/hub` | `engine/` — данные, `packages/` — готовые пакеты, `repo/` — репозиторий, `hub.key` — шифрует ключи источников |

Каталог репозитория подписан, поэтому `repo/` можно раздавать любым веб-сервером или скопировать на внутренний узел без Data Hub.
Подмену покажет подпись, но читать репозиторий может любой, кто достанет до порта, пока нет токенов. Закройте порт сетевым экраном от всех, кроме
серверов карт, и заведите токены.

**HTTPS.** Сертификат — на то имя или адрес, которое стоит в `JMAPS_UPDATES_URL` серверов (раздел 8). На машине Data Hub, `hub.env`:

```
JMAPS_HUB_LISTEN=10.20.0.7:9240
JMAPS_HUB_TLS_CERT=/etc/jafari-maps/tls.crt
JMAPS_HUB_TLS_KEY=/etc/jafari-maps/tls.key
```

Затем `sudo systemctl restart jafari-maps-hub-serve`; обновлённые потом файлы подхватываются без перезапуска. На серверах карт, `maps.env`:

```
JMAPS_INTERNAL_NET=10.20.0.7/32
JMAPS_UPDATES_URL=https://10.20.0.7:9240
JMAPS_INTERNAL_CA=/etc/jafari-maps/ca.crt
```

Без сертификата раздача на адресе сети не запустится: открытый http разрешает только `JMAPS_HUB_INSECURE=true`.

**Токены** (нужен HTTPS). Первый закрывает репозиторий для всех остальных; подробно — [DATA_HUB.md](DATA_HUB.md#вход-по-токену):

```sh
sudo -u jafari-maps /opt/jafari-maps/current/bin/jmaps-hub --dir /var/lib/jafari-maps/hub token create almaty
```

Действует сразу, без перезапуска. Напечатанный токен администратор вводит на сервере карт: «Управление» → «Обновления» → «Ввести токен». Отзыв — `token revoke almaty`. Чтобы репозиторий остался
закрытым, даже если файл токенов потеряется, раскомментируйте `JMAPS_HUB_TOKENS` в `hub.env`. В Compose — `-f compose.hub-tokens.yml`,
в Kubernetes — `kubernetes/hub-tokens`; команды — в начале этих файлов.

В контейнере — свой файл Compose, от сервера не зависит:

```sh
install -d -o 10001 -g 10001 -m 0700 /srv/hub /srv/hub/repo
HUB_DIR=/srv/hub HUB_KEY=/etc/jafari-maps/package.key HUB_BIND=10.20.0.7 HUB_TLS=/srv/hub-tls \
  docker compose -f compose.hub.yml -f compose.hub-tls.yml up -d
```

Ключ принадлежит пользователю 10001, режим 0600: доступный другим программа не примет. `HUB_TLS` — каталог с `tls.crt` и `tls.key`, которые этот
пользователь может прочесть. Без `compose.hub-tls.yml` — открытый http: порт виден только с этой машины, а `HUB_BIND` с другим адресом
отдаст данные в сеть без шифрования. Образ сам по себе, без Compose, слушает все адреса контейнера и потому просит сертификат или
`JMAPS_HUB_INSECURE=true`. Из исходников то же делает `deploy.sh`:
`./deploy.sh hub …` (каталог `.deploy/hub`), раздача — `./deploy.sh up hub`.

## 5. Полный цикл: от источника до сервера без сети и обратно

На машине Data Hub:

```sh
alias hub='sudo -u jafari-maps env JMAPS_HUB_DIR=/var/lib/jafari-maps/hub JMAPS_DATA=/var/lib/jafari-maps/data JMAPS_PACKAGE_KEY=/etc/jafari-maps/package.key /opt/jafari-maps/current/bin/jmaps-hub'
hub sources list                                            # что есть и что готово к работе
hub sync --source usgs-earthquakes                          # 1. получить (без ключей — все включённые)
hub pack --layers usgs-earthquakes --id quakes --version 1  # 2. упаковать и подписать; id — серия, по ней находят обновления
hub pack --layers usgs-earthquakes --id quakes --version 2 --base 1   # позже: только отличия от версии 1
hub pack-map kazakhstan                                     # карта, собранная jmaps build в JMAPS_DATA
hub publish                                                 # 3. положить в репозиторий repo/
hub verify                                                  # подписи, суммы и содержимое репозитория
```

С каталогом Data Hub работает один процесс: на время ручных `sync`, `import` и `pack` остановите расписание —
`sudo systemctl stop jafari-maps-hub`. Раздаче это не мешает.

Из внутренних файлов — без интернета и на Data Hub: `hub sources add my.toml`, `hub import <источник> <файл> --format geojson`.

**Перенести** (только air-gapped). Носитель — недоверенный: всё, что на нём, проверяется подписью.

```sh
sudo cp /var/lib/jafari-maps/hub/packages/quakes-1.jmp /media/usb/ && sync
```

**Проверить и установить** на сервере. Ключ Data Hub один раз заносит администратор узла, отпечаток сверяют по другому каналу:

```sh
maps package trust /media/usb/hub.key.pub
maps package inspect /media/usb/quakes-1.jmp                # чей, что внутри, за какую дату; ничего не меняет
```

Дальше в браузере: «Управление» → «Обновления» → загрузить файл → предварительный просмотр → установить. Вместо загрузки файл можно положить в
`/var/lib/jafari-maps/data/packages`. Установленный пакет слоёв виден сразу; карта — после включения версии.

On-premise вместо носителя — `JMAPS_UPDATES_URL`: Центр обновлений сам показывает, что новее установленного, и загружает по кнопке.

**Обновлять карту закрытой сети** по дневным изменениям OpenStreetMap, без новой выгрузки. На машине с интернетом, где карта собрана `jmaps build`:

```sh
jmaps osm update kazakhstan --confirm-mb 1500 --package kazakhstan-update.jmp   # изменения → выгрузка → набор → подписанное дополнение
```

- Скачиваются дневные файлы **всей планеты**, 100–145 МБ за сутки; больше 100 МБ — только с `--confirm-mb`. Берутся все дни подряд с даты выгрузки. Нет одного
  дня или номера идут не подряд — команда останавливается, прежний набор остаётся. После обрыва повторите ту же команду: скачанное не качается снова.
- Дополнение ставится только на сервер, где есть версия, которая была действующей до команды. **Сначала упакуйте и отвезите полный пакет, потом дополнения**:
  пакет, упакованный раньше установленного, сервер отклонит как `older`.
- Дальше как обычно: носитель, «Обновления» или `maps package install`. Для сервера с `JMAPS_UPDATES_URL` вместо `--package` — `hub pack-map kazakhstan --base <прежняя версия>` и
  `hub publish`; в Data Hub на сервере появится «обновление», несколько пропущенных дополнений он поставит сам, по порядку.
- Если карту собирают внутри закрытой сети, на носителе везут сами изменения: `jmaps osm update kazakhstan --from /media/usb/days --mode air-gapped`. В каталоге — файлы
  с именами источника: `000/005/217.osc.gz` и `000/005/217.state.txt`. Эти файлы **не подписаны**: берите их только со своей машины.
- Раз в несколько месяцев берите свежую выгрузку: в изменениях нет старых объектов из-за границы региона, на которые начали ссылаться новые. Сколько их
  не хватило, команда говорит.

**Откатить.** Слои — в карточке источника, вернуть прежнюю версию; карта — включить прежнюю версию набора (`maps use kazakhstan <версия>`).
Более старый пакет поверх нового сервер не поставит, пока администратор не разрешит это явно; и то и другое попадает в журнал
аудита. Ошибка на любом шаге оставляет прежние данные.

Весь этот цикл в контейнере без сети повторяет `deployments/test-install.sh <поставка> .deploy/release.key rust:1.100-trixie
.deploy/data/datasets/<регион>/<версия>`: он же проверяет по счётчикам ядра, что никто не пытался выйти наружу.

## 6. Обновить, откатить, удалить программу

```sh
sudo ./install.sh install                                    # из каталога новой поставки; ключ уже известен
sudo /opt/jafari-maps/current/install.sh status
sudo /opt/jafari-maps/current/install.sh rollback            # только программа
sudo /opt/jafari-maps/current/install.sh rollback --restore-state
sudo /opt/jafari-maps/current/install.sh uninstall           # карты, состояние, настройки и копии остаются
sudo /opt/jafari-maps/current/install.sh uninstall --purge --yes   # удалить и их
```

Обновление останавливает сервер, делает копию состояния **прежней** программой, переключает версию и ждёт ответа. Не ответила
— возвращает прежнюю версию вместе с состоянием. Повторный запуск ничего не меняет.

**С 0.2.0.** Команда та же. Настройки остаются, новые переменные — в `/opt/jafari-maps/current/systemd/maps.env`, перенесите нужные.
Карты и пакеты формата 1 работают без переделки. Проверьте три вещи:

- `JMAPS_MODE=online` теперь включает встроенные источники без ключа, то есть исходящие запросы. Не нужны — `JMAPS_NO_SOURCES=true`.
- Kubernetes: `imagePullPolicy` в `server` и `install-map` стал `Never` — образ загружают на узлы из поставки. Со своим реестром
  берите `kubernetes/on-premise` или верните `IfNotPresent`.
- Новая версия меняет базу, поэтому откат на 0.2.0 — только `rollback --restore-state`: простой `rollback` откажет.

### С 0.2.0 или 0.3.0 на 1.0.0

1. **До начала.** Прочтите [CHANGELOG.md](../CHANGELOG.md). Проверьте копию: `install.sh backup`, и что `master.key` сохранён отдельно. Место — на
   поставку и копию состояния; карты не копируются. Перерыв в работе — секунды: остановка, копия, запуск со сверкой сумм карты.
2. **Обновите** — `sudo ./install.sh install` из новой поставки или `./deploy.sh server update`. С 0.2.0 — сразу, 0.3.0 посередине не нужна; с ней
   прочтите ещё «С 0.2.0» выше.
3. **Проверьте**: `install.sh status`; в браузере — вход, карта, поиск, маршрут, свои места и слои; `maps state verify-audit`.
4. **Data Hub** обновляют так же, до серверов или после: пакеты и каталог читаются в обе стороны. Токены заводите, когда обновлены **все** серверы карт:
   0.3.0 посылать токен не умеет и получит отказ `http_401`.
5. **Что изменится само**: `jmaps` и `jmaps-hub` заговорят на языке локали (`JMAPS_LANG=en` вернёт прежний). Если вы разбираете их текст сценариями,
   задайте язык или берите `--json` и коды.
6. **Откат.** На 0.3.0 — `rollback`; если он ответит, что прежняя программа не читает базу, — `rollback --restore-state`. На 0.2.0 — только
   `--restore-state`. Токен репозитория 0.3.0 не видит, но и не мешает ей. Data Hub с заведёнными токенами на 0.3.0 не вернётся, пока вы не уберёте файл токенов:
   прежняя версия раздавала бы репозиторий всем.

Docker Compose: сделайте копию (`--profile backup run --rm backup`), загрузите новый образ, замените каталог `compose/` и выполните `docker compose up -d` с теми же
переменными. Откат — прежний каталог `compose/`; если прежняя программа не читает базу, сначала верните копию:

```sh
docker compose down
docker run --rm --network none -v jafari-maps_state:/var/lib/jafari-maps/state -v jafari-maps_backups:/backups:ro \
  jafari-maps:<прежняя версия> state restore /backups/<копия>
```

Именно **прежним** образом: новый сразу переведёт восстановленную базу на свою схему.

`rollback` без ключа проверяет, читает ли прежняя программа нынешнюю базу. Если новая версия её изменила, потребуется
`--restore-state`: вернётся копия, сделанная перед обновлением, а учётные записи, места и слои, появившиеся после него, останутся
только в отложенной базе рядом (`state/`).

## 7. Копии и ключи

- Копия состояния: таймер `jafari-maps-backup.timer` каждую ночь, хранятся 14; вручную — `install.sh backup --keep N`. Копии перед
  обновлениями не удаляются сами. Держите копии и на другом узле: диск у сервера один.
- В копии: база (учётные записи, места, слои, темы, журнал аудита) и `engine/` — источники, их настройки и данные установленных
  слоёв. Не входят: `master.key`, `package.key`, доверенные ключи `trust/`, карты, пакеты, `/etc/jafari-maps`.
- **`master.key` в копию не входит.** Сохраните его один раз отдельно: без него места и слои из копии не прочесть. После смены
  ключа (`jmaps state rotate-keys`) сохраните новый.
- Восстановление: остановить службу, `maps state restore /var/backups/jafari-maps/<копия>`, запустить.
- Карты копировать незачем: храните пакеты `.jmp`.
- На машине Data Hub сохраните `package.key` и `hub/hub.key`; остальное он получит заново. Только номера версий начнутся сначала, и
  следующий пакет слоёв должен быть полным.
- Ключ подписи пакетов (`package.key`) и ключ издателя — тайна. Утёк — создайте новый, раздайте `.pub`, а прежний уберите на каждом
  сервере: `maps package trust --remove <имя>`. Отзыва по сети нет.

| Ключ | Где | Потеря | Утечка |
|---|---|---|---|
| издателя, `release.key` | у того, кто собирает | серверам придётся задать новый: `install --key` | чужая программа под вашим именем |
| пакетов, `*.key` | там же или на сервере Data Center | раздать новый `.pub` | чужая карта под вашим именем |
| состояния, `master.key` | на сервере | места и слои не прочитать | вместе с базой — чтение мест и слоёв |

## 8. TLS с внутренним центром сертификации

Публичный центр (Let's Encrypt) без интернета недоступен. Если у организации есть свой — возьмите сертификат у него. Если нет:

```sh
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 3650 \
  -subj "/CN=Внутренний центр" -keyout ca.key -out ca.crt
openssl req -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -subj "/CN=maps.example.kz" -keyout tls.key -out tls.csr
printf 'subjectAltName=DNS:maps.example.kz\nextendedKeyUsage=serverAuth\nbasicConstraints=CA:FALSE\n' >san.ext
openssl x509 -req -in tls.csr -CA ca.crt -CAkey ca.key -CAcreateserial -days 397 -extfile san.ext -out tls.crt
```

`ca.crt` установите на компьютеры пользователей, `ca.key` уберите с сервера. `tls.crt` и `tls.key` положите в `/etc/jafari-maps`
(владелец `root:jafari-maps`, 0640), в `maps.env`:

```
JMAPS_LISTEN=0.0.0.0:9200
JMAPS_TLS_CERT=/etc/jafari-maps/tls.crt
JMAPS_TLS_KEY=/etc/jafari-maps/tls.key
```

Обновлённые файлы сертификата сервер подхватывает без перезапуска. Срок действия (`-days 397`) никто не продлит за вас.

За обратным прокси с TLS вместо этого задайте `JMAPS_PUBLIC_URL=https://maps.example.kz` и `JMAPS_TRUSTED_PROXIES` — адрес прокси.
Прокси обязан передавать `Host` и `X-Forwarded-For`; подробности — в [SECURITY.md](SECURITY.md).

Тем же центром подписывают сертификат Data Hub: в `san.ext` — его имя или адрес, например `subjectAltName=IP:10.20.0.7`. Серверам карт `ca.crt`
дают через `JMAPS_INTERNAL_CA` (раздел 4).

## 9. Вход через LDAP или Active Directory

Файл настроек и его поля описаны в [SECURITY.md](SECURITY.md). Положите его, сертификат центра и файл пароля в `/etc/jafari-maps`
(`root:jafari-maps`, 0640) и укажите `JMAPS_LDAP_CONFIG=/etc/jafari-maps/ldap.toml`. В
режиме `air-gapped` каталог обязан иметь частный адрес. Сетевому экрану узла для этого достаточно одного правила — до порта каталога.

## 10. Docker Compose

```sh
./install.sh verify --key ~/release.key.pub
docker load -i image/jafari-maps.tar.gz
cd compose
MAPS_DATA=/srv/maps docker compose up -d
```

`MAPS_DATA` — каталог с `datasets/`, доступный пользователю 10001. Другие варианты добавляются файлами:

| | |
|---|---|
| `-f compose.yml -f compose.airgap.yml` | сеть без выхода наружу (`internal`) |
| `-f compose.yml -f compose.manage.yml` | каталог карт изменяемый, управление из браузера; `MAPS_DATA` принадлежит пользователю 10001 |
| `-f compose.hub.yml` (отдельно) | Data Hub, раздел 4; с `-f compose.hub-tls.yml` — по HTTPS, ещё с `-f compose.hub-tokens.yml` — по токенам |
| `-f compose.yml -f compose.ca.yml` | свой центр сертификации для источников и Data Hub; `MAPS_CA` — его файл |
| `-f compose.yml -f compose.ldap.yml` | вход через LDAP; `MAPS_LDAP` — каталог с `ldap.toml` |
| `--profile backup run --rm backup` | копия состояния в том `backups`; хранятся 14 (`MAPS_BACKUPS_KEEP`) |

Образы — только из поставки: `pull_policy: never`, к реестрам Compose не обращается. Источники и обновления — переменные
`MAPS_INTERNAL_NET`, `MAPS_PROXY`, `MAPS_CONTACT`, `MAPS_UPDATES_URL`; их смысл — в начале документа.

**Air-gapped.** Docker не публикует порты сети `internal`. С самого узла сервер доступен по адресу `172.31.92.2:9200`
(`MAPS_ADDRESS`), люди приходят через обратный прокси на узле. `docker compose` передаёт `MAPS_PUBLIC_URL` — задайте адрес прокси.

LDAP в такой сети недоступен напрямую — и это правильно: соединение передаёт узел, и только с каталогом. Добавьте
`-f compose.ldap.yml -f compose.airgap-ldap.yml` и `MAPS_LDAP_HOST=dc.example.kz`, а на узле включите пересылку (входит в systemd):

```ini
# /etc/systemd/system/jafari-maps-ldap.socket
[Socket]
ListenStream=172.31.92.1:636
FreeBind=true
[Install]
WantedBy=sockets.target

# /etc/systemd/system/jafari-maps-ldap.service
[Service]
ExecStart=/usr/lib/systemd/systemd-socket-proxyd 10.0.0.10:636
DynamicUser=true
```

TLS остаётся сквозным: имя и сертификат каталога проверяет сам сервер карт.

Карту из пакета ставит тот же образ (каталог на это время изменяемый, сеть не нужна):

```sh
docker run --rm --network none -v /srv/maps:/var/lib/jafari-maps/data -v jafari-maps_state:/var/lib/jafari-maps/state \
  -v /media/kz:/in:ro jafari-maps:1.0.0 package trust /in/office.key.pub
docker run --rm --network none -v /srv/maps:/var/lib/jafari-maps/data -v jafari-maps_state:/var/lib/jafari-maps/state \
  -v /media/kz:/in:ro jafari-maps:1.0.0 package install --activate /in/kz.jmp
```

Копия по расписанию — `cron` на узле: `20 3 * * * cd /opt/maps/compose && docker compose --profile backup run --rm backup`.

## 11. Kubernetes

**В кластере не запускалось.** Манифесты сверены с опубликованными схемами Kubernetes 1.34 и собираются `kubectl kustomize`.

| `kubectl apply -k` | |
|---|---|
| `kubernetes/server` | air-gapped: исходящее закрыто целиком, образ — только загруженный на узел |
| `kubernetes/manage-data` | то же и Центр обновлений |
| `kubernetes/on-premise` | Центр обновлений, свой реестр; исходящее — только частные адреса (443, 3128, 9240) и DNS кластера |
| `kubernetes/hub` | Data Hub в кластере с интернетом: расписание и раздача в одном поде, ключ подписи виден только первому |
| `kubernetes/hub-tls` | то же по HTTPS; сертификат — секрет `jafari-maps-hub-tls` |
| `kubernetes/hub-tokens` | то же и вход по токенам; файл хешей — секрет `jafari-maps-hub-tokens` |
| `kubernetes/install-map` | задание: установить карту из пакета |

Air-gapped без реестра — загрузите образ на каждый узел: `gunzip -c image/jafari-maps.tar.gz | ctr -n k8s.io images import -`.
Со своим реестром (`on-premise`, `hub`):

```sh
docker load -i image/jafari-maps.tar.gz && docker tag jafari-maps:1.0.0 registry.local/jafari-maps:1.0.0
docker push registry.local/jafari-maps:1.0.0
# kubernetes/server/kustomization.yaml и install-map/kustomization.yaml: images → newName: registry.local/jafari-maps
kubectl apply -k kubernetes/on-premise       # адреса репозитория и шлюза — в его kustomization.yaml и network.yaml
```

- Один экземпляр (`StatefulSet`, `replicas: 1`): состояние — база SQLite с одним владельцем.
- В `server` и `manage-data` `NetworkPolicy` запрещает все исходящие соединения, включая DNS. Действует только при сетевом модуле, который их исполняет
  (Calico, Cilium). Для LDAP в `server/network.yaml` есть готовое исключение на один адрес: раскомментируйте; внутренние
  источники открываются так же. Входящие сузьте до своего Ingress.
- Пространство имён — уровня `restricted`: без root, без прав, корневая файловая система только для чтения, без доступа к API кластера.
- Карта: положите пакет в том `jafari-maps-data` как `packages/map.jmp`, открытый ключ — в `install-map/trusted.pub`, затем
  `kubectl apply -k kubernetes/install-map`. Том `ReadWriteOnce`: задание должно попасть на тот же узел, что и сервер.
- `datasets`, `packages` и `staging` лежат в одном томе; не делите его на несколько.
- Токен метрик — необязательный секрет `jafari-maps`, ключ `metrics-token`.

## 12. Наблюдение

- `/healthz` — процесс жив, `/readyz` — карта открыта и сервер отвечает.
- `/metrics` — Prometheus. С того же узла — без токена, с другого — `JMAPS_METRICS_TOKEN`. Пример опроса и правила — `monitoring/`: сервер
  не отвечает, нет карты, доля ошибок, перегрузка, медленные ответы, предел соединений, ошибки каталога LDAP, подбор пароля.
- Свободное место сервер в метрики не отдаёт: следите за томом карт средствами узла.
- Журнал — `journalctl -u jafari-maps`, в контейнере — JSON. Адресов, запросов и координат в нём нет.
- Раз в месяц: `maps verify kazakhstan` (файлы карты), `maps state verify-audit` (журнал аудита), пробное восстановление копии.

## 13. Выпуск версии (для того, кто собирает)

Выпускает человек; скрипты готовят и проверяют. Для 1.0.0:

1. Все ветки слиты, `git status` чист, известные недостатки в [ROADMAP.md](ROADMAP.md) просмотрены.
2. Версия — во всех файлах одна: поменяйте и проверьте `deployments/release-check.sh`; `cargo update --workspace` обновит `Cargo.lock`. Наименьшая версия
   программы в `crates/mappackage` (`PLATFORM…`) — о формате пакетов, её не трогают, пока формат прежний.
3. `CHANGELOG.md`: «## 1.0.0 — ГГГГ-ММ-ДД».
4. `./deploy.sh test` и CI — зелёные; `cargo deny check` — свежая база уязвимостей (нужен интернет).
5. Ключ издателя — прежний: другой серверы не примут. Его копия лежит отдельно, отпечаток известен получателям.
6. `./deploy.sh bundle`, затем `deployments/test-install.sh <поставка> <ключ> rust:1.100-trixie <набор карты>` — полный цикл без сети с настоящей картой.
7. Обновление с прошлой версии и откат `--restore-state` — на копии настоящего состояния.
8. Веб: вход, карта, поиск, маршрут, обновления, свои слои — в браузере, на трёх языках, на телефоне.
9. Метка `v1.0.0` на `main`. `release.yml` повторит CI, соберёт поставку, подпишет её в отдельном задании без чужого кода, проверит установку и создаст **черновик** выпуска; секреты — в начале файла.
10. Скачайте черновик, сверьте `sha256sum -c SHA256SUMS`, `install.sh verify --key` своим `release.key.pub`, поставьте на чистую машину — и только тогда публикуйте.
11. Передайте получателям архив и — другим путём — отпечаток ключа.

После публикации метку и файлы не меняют: ошибку исправляет следующая версия.

## Если что-то не так

| | |
|---|---|
| «укажите --key или --fingerprint» | первая установка: ключ издателя получают отдельно |
| «подпись не сходится» | поставка изменена при переносе или издатель другой; не устанавливайте |
| `signed with an unknown key` / «подписано неизвестным ключом» | пакет карты от издателя, которому сервер не доверяет: `package trust` |
| `this is an update for version …` / «это дополнение к версии …» | дополнение к версии, которой нет: нужен полный пакет |
| `air-gapped …` в ответ на `fetch` | `fetch` в этом режиме запрещён: привезите пакет |
| «здесь уже установлен сервер карт» | Data Hub ставят на другую машину или в свой `--root` |
| сервер не запускается: `air-gapped` и шлюз или репозиторий | уберите `JMAPS_GATEWAY`; адрес репозитория впишите в `JMAPS_INTERNAL_NET` |
| `jafari-maps-hub` не запускается, `ConditionPathExists` | нет `/etc/jafari-maps/package.key` |
| `jafari-maps-hub-serve` не запускается: адрес открыт в сеть | адрес сети без сертификата: `JMAPS_HUB_TLS_CERT` и `JMAPS_HUB_TLS_KEY`, раздел 4 |
| Центр обновлений: сертификат выдан центром, которому сервер не доверяет (`certificate_untrusted`) | укажите центр: `JMAPS_INTERNAL_CA`, а адрес Data Hub — в `JMAPS_INTERNAL_NET` |
| там же: чужое имя (`certificate_name`), срок (`certificate_expired`) | в сертификате нет имени или адреса из `JMAPS_UPDATES_URL`; срок истёк или часы неверны |
| там же: `token_needed`, `token_refused` | репозиторий закрыт: введите токен; прежний отозван или введён с ошибкой |
| там же: `token_needs_https` | адрес репозитория — http: токен не отправлен, задайте https |
| `deploy.sh server`: нет входа | сначала зайдите тем же `ssh` руками: примите ключ узла, проверьте вход без пароля |
| `ErrImageNeverPull` | образ не загружен на этот узел Kubernetes |
| программа не запускается, `GLIBC_… not found` | система старше сборки: используйте контейнер |
