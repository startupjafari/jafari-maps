# Установка и эксплуатация

Программа и карты поставляются отдельно: **поставка** (каталог или архив из `./deploy.sh bundle`) ставит сервер, **пакеты
карты** (`.jmp`, [PACKAGES.md](PACKAGES.md)) привозят данные. Обе вещи подписаны, обеим интернет не нужен.

## Какой режим выбрать

| | Online | On-Premise | Air-Gapped |
|---|---|---|---|
| `JMAPS_MODE` | `online` | `on-premise` (по умолчанию) | `air-gapped` |
| Где стоит | сервер с доступом в интернет | внутренняя сеть, интернет есть у администратора | сеть без интернета |
| Откуда карта | `jmaps fetch` и `build` на месте или пакет | пакет или сборка на месте | только пакет |
| `jmaps fetch` | да | да | отказ до открытия соединения |
| LDAP | любой адрес | любой адрес | только частные адреса |

Код один. Сервер не обращается в интернет **ни в одном** режиме: веб-приложение, шрифты и карта раздаются с него самого.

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
| `bin/jmaps`, `web/` | программа и веб-приложение (те же, что в образе) |
| `image/` | образ контейнера для `docker load` |
| `install.sh`, `systemd/` | установка на Linux |
| `compose/`, `kubernetes/`, `monitoring/` | Docker Compose, Kubernetes, правила Prometheus |
| `licenses/` | лицензии зависимостей и SBOM — `sbom.cdx.json` (CycloneDX 1.6: Rust, npm, пакеты Debian образа) |
| `SHA256SUMS`, `SHA256SUMS.sig` | суммы всех файлов и их подпись Ed25519 |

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
одной файловой системе: не выносите их на разные диски ни ссылками, ни монтированием. Скачать выгруженный пакет через API нельзя:
заберите его на самом сервере из `/var/lib/jafari-maps/data/packages`. Доверенные ключи тоже добавляет только администратор узла
(`package trust`), после этого установка доступна из браузера.

**Сборка на месте** (Online, On-Premise): `maps fetch kazakhstan`, затем `maps build kazakhstan`; см. [DATASETS.md](DATASETS.md).

## 4. Обновить, откатить, удалить программу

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

`rollback` без ключа проверяет, читает ли прежняя программа нынешнюю базу. Если новая версия её изменила, потребуется
`--restore-state`: вернётся копия, сделанная перед обновлением, а учётные записи, места и слои, появившиеся после него, останутся
только в отложенной базе рядом (`state/`).

## 5. Копии и ключи

- Копия состояния: таймер `jafari-maps-backup.timer` каждую ночь, хранятся 14; вручную — `install.sh backup --keep N`. Копии перед
  обновлениями не удаляются сами. Держите копии и на другом узле: диск у сервера один.
- **`master.key` в копию не входит.** Сохраните его один раз отдельно: без него места и слои из копии не прочесть. После смены
  ключа (`jmaps state rotate-keys`) сохраните новый.
- Восстановление: остановить службу, `maps state restore /var/backups/jafari-maps/<копия>`, запустить.
- Карты копировать незачем: храните пакеты `.jmp`.
- Ключ подписи пакетов (`package.key`) и ключ издателя — тайна. Утёк — создайте новый, раздайте `.pub`, а прежний уберите на каждом
  сервере: `maps package trust --remove <имя>`. Отзыва по сети нет.

| Ключ | Где | Потеря | Утечка |
|---|---|---|---|
| издателя, `release.key` | у того, кто собирает | серверам придётся задать новый: `install --key` | чужая программа под вашим именем |
| пакетов, `*.key` | там же или на сервере Data Center | раздать новый `.pub` | чужая карта под вашим именем |
| состояния, `master.key` | на сервере | места и слои не прочитать | вместе с базой — чтение мест и слоёв |

## 6. TLS с внутренним центром сертификации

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

## 7. Вход через LDAP или Active Directory

Файл настроек и его поля описаны в [SECURITY.md](SECURITY.md). Положите его, сертификат центра и файл пароля в `/etc/jafari-maps`
(`root:jafari-maps`, 0640) и укажите `JMAPS_LDAP_CONFIG=/etc/jafari-maps/ldap.toml`. Это единственное исходящее соединение сервера; в
режиме `air-gapped` каталог обязан иметь частный адрес. Сетевому экрану узла достаточно одного правила — до порта каталога.

## 8. Docker Compose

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
| `-f compose.yml -f compose.ldap.yml` | вход через LDAP; `MAPS_LDAP` — каталог с `ldap.toml` |
| `--profile backup run --rm backup` | копия состояния в том `backups`; хранятся 14 (`MAPS_BACKUPS_KEEP`) |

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
  -v /media/kz:/in:ro jafari-maps:0.2.0 package trust /in/office.key.pub
docker run --rm --network none -v /srv/maps:/var/lib/jafari-maps/data -v jafari-maps_state:/var/lib/jafari-maps/state \
  -v /media/kz:/in:ro jafari-maps:0.2.0 package install --activate /in/kz.jmp
```

Копия по расписанию — `cron` на узле: `20 3 * * * cd /opt/maps/compose && docker compose --profile backup run --rm backup`.

## 9. Kubernetes

**В кластере не запускалось.** Манифесты сверены с опубликованными схемами Kubernetes 1.34 и собираются `kubectl kustomize`.

```sh
docker load -i image/jafari-maps.tar.gz && docker tag jafari-maps:0.2.0 registry.local/jafari-maps:0.2.0
docker push registry.local/jafari-maps:0.2.0
# kubernetes/server/kustomization.yaml и install-map/kustomization.yaml: images → newName: registry.local/jafari-maps
kubectl apply -k kubernetes/server           # или kubernetes/manage-data — с управлением картами из браузера
```

- Один экземпляр (`StatefulSet`, `replicas: 1`): состояние — база SQLite с одним владельцем.
- `NetworkPolicy` запрещает все исходящие соединения, включая DNS. Действует только при сетевом модуле, который их исполняет
  (Calico, Cilium). Для LDAP в `server/network.yaml` есть готовое исключение на один адрес: раскомментируйте. Входящие сузьте до своего Ingress.
- Пространство имён — уровня `restricted`: без root, без прав, корневая файловая система только для чтения, без доступа к API кластера.
- Карта: положите пакет в том `jafari-maps-data` как `packages/map.jmp`, открытый ключ — в `install-map/trusted.pub`, затем
  `kubectl apply -k kubernetes/install-map`. Том `ReadWriteOnce`: задание должно попасть на тот же узел, что и сервер.
- `datasets`, `packages` и `staging` лежат в одном томе; не делите его на несколько.
- Токен метрик — необязательный секрет `jafari-maps`, ключ `metrics-token`.

## 10. Наблюдение

- `/healthz` — процесс жив, `/readyz` — карта открыта и сервер отвечает.
- `/metrics` — Prometheus. С того же узла — без токена, с другого — `JMAPS_METRICS_TOKEN`. Пример опроса и правила — `monitoring/`: сервер
  не отвечает, нет карты, доля ошибок, перегрузка, медленные ответы, предел соединений, ошибки каталога LDAP, подбор пароля.
- Свободное место сервер в метрики не отдаёт: следите за томом карт средствами узла.
- Журнал — `journalctl -u jafari-maps`, в контейнере — JSON. Адресов, запросов и координат в нём нет.
- Раз в месяц: `maps verify kazakhstan` (файлы карты), `maps state verify-audit` (журнал аудита), пробное восстановление копии.

## Если что-то не так

| | |
|---|---|
| «укажите --key или --fingerprint» | первая установка: ключ издателя получают отдельно |
| «подпись не сходится» | поставка изменена при переносе или издатель другой; не устанавливайте |
| `signed with an unknown key` | пакет карты от издателя, которому сервер не доверяет: `package trust` |
| `this is an update for version …` | дополнение к версии, которой нет: нужен полный пакет |
| `air-gapped … nothing is downloaded here` | `fetch` в этом режиме запрещён: привезите пакет |
| программа не запускается, `GLIBC_… not found` | система старше сборки: используйте контейнер |
