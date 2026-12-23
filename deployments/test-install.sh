#!/usr/bin/env bash
# Проверка установки поставки в контейнере без сети; вызывает CI.
#   test-install.sh <каталог поставки> <ключ издателя> [образ] [набор карты]
# Образ — с glibc, openssl, curl и python3. Набор — каталог версии,
# <данные>/datasets/<регион>/<версия>, только для чтения: с ним проверяется вся
# работа без сети — карта, поиск, маршрут, рельеф, слои, обновление и откат.
# Своё создаёт только во временном каталоге и в контейнере, который удаляется.
set -euo pipefail

if [[ ${1:-} != --inside ]]; then
  bundle=$(readlink -f "$1") key=$(readlink -f "$2") image=${3:-rust:1.100-trixie} map=${4:-}
  work=$(mktemp -d)
  trap 'rm -rf -- "$work"' EXIT
  sign() { # каталог ключ
    (cd "$1" && find . -type f ! -name 'SHA256SUMS*' -print0 | LC_ALL=C sort -z | xargs -0 sha256sum) >"$work/sums"
    cp "$work/sums" "$1/SHA256SUMS"
    "$bundle/bin/jmaps" package sign --key "$2" "$1/SHA256SUMS" >/dev/null
  }
  # Образ контейнера здесь не нужен, а места занимает больше всего.
  for v in one two altered foreign broken linked; do
    mkdir "$work/$v"
    tar -C "$bundle" --exclude=./image --exclude=./maps -cf - . | tar -C "$work/$v" -xf -
  done
  sign "$work/one" "$key"
  echo "следующая сборка" >>"$work/two/docs/README.md"
  sign "$work/two" "$key"
  cp -R "$work/one/." "$work/altered"
  echo "x" >>"$work/altered/web/index.html"
  "$bundle/bin/jmaps" package keygen --name 'Чужой издатель' "$work/stranger.key" >/dev/null
  cp "$work/stranger.key.pub" "$work/foreign/release.pub"
  sign "$work/foreign" "$work/stranger.key"
  # Сборка, которая подписана и ставится, но не запускается.
  printf '#!/bin/sh\ncase $* in --version) echo "jmaps 9.9.9" ;; *) exit 1 ;; esac\n' >"$work/broken/bin/jmaps"
  sign "$work/broken" "$key"
  # Ссылка на то же содержимое: суммы сходятся, а подменить его можно потом.
  cp -R "$work/one/." "$work/linked"
  cp "$work/one/bin/jmaps" "$work/elsewhere"
  ln -sf ../../elsewhere "$work/linked/bin/jmaps"
  cp "$key.pub" "$work/publisher.pub"
  if [[ -n $map ]]; then
    map=$(readlink -f "$map")
    version=${map##*/} region=$(basename "$(dirname "$map")")
    sets=$work/data/datasets/$region
    mkdir -p "$sets/$version" "$sets/$version-old" "$work/content"
    # Жёсткие ссылки: набор большой, а здесь его только читают.
    cp -Rl "$map/." "$sets/$version" 2>/dev/null || cp -R "$map/." "$sets/$version"
    cp -Rl "$sets/$version/." "$sets/$version-old" 2>/dev/null || cp -R "$sets/$version/." "$sets/$version-old"
    # «Прежняя» карта — та же без данных GeoNames: дополнение привезёт их.
    rm -f "$sets/$version-old"/{extra-geonames.jgf,search-geonames.jgf,manifest.json}
    python3 - "$sets/$version/manifest.json" "$sets/$version-old/manifest.json" <<'T'
import json, sys
m = json.load(open(sys.argv[1]))
m["version"] += "-old"
for f in ("extra-geonames.jgf", "search-geonames.jgf"):
    m["files"].pop(f, None)
json.dump(m, open(sys.argv[2], "w"), ensure_ascii=False, indent=1)
T
    make=("$bundle/bin/jmaps" --data "$work/data" package create "$region" --key "$key")
    "${make[@]}" --version "$version-old" --out "$work/content/base.jmp"
    "${make[@]}" --version "$version" --base "$version-old" --out "$work/content/update.jmp"
    rm -r "$work/data"
    printf '%s %s\n' "$region" "$version" >"$work/content/map"
  fi
  cp "$0" "$work/test.sh"
  chmod -R go+rX "$work"
  docker run --rm --network none --user 0:0 --entrypoint bash \
    -v "$work:/media:ro" "$image" /media/test.sh --inside
  exit
fi

# ------------------------------------------------------------- в контейнере --
SERVER=''
step() { printf -- '--- %s\n' "$*"; }
fail() { printf 'ПРОВАЛ: %s\n' "$*" >&2; exit 1; }
refuses() { # что должно быть в сообщении, команда...
  local text=$1 out; shift
  if out=$("$@" 2>&1); then fail "не отказал: $*"; fi
  [[ $out = *"$text"* ]] || fail "другой отказ: $out"
}
up() {
  /opt/jafari-maps/current/install.sh run >/tmp/server.log 2>&1 &
  SERVER=$!
  for _ in {1..60}; do
    if /opt/jafari-maps/current/install.sh status >/dev/null; then return; fi
    sleep 0.5
  done
  cat /tmp/server.log >&2
  fail "сервер не ответил"
}
down() { kill "$SERVER"; wait "$SERVER" || true; }
state() { runuser -u jafari-maps -- env JMAPS_STATE=/var/lib/jafari-maps/state /opt/jafari-maps/current/bin/jmaps state "$@"; }
pub=/media/publisher.pub

# ---------------------------------------------------------- работа без сети --
API=http://127.0.0.1:9200/api/v1
# Попытки выйти наружу. Маршрутов здесь нет, поэтому каждая оседает в
# счётчиках ядра, даже если программа об ошибке промолчала.
attempts() {
  awk '
    FILENAME ~ /snmp$/ && $1 ~ /^(Ip|Udp):$/ {
      if (!($1 in names)) { names[$1] = $0; next }
      split(names[$1], n); for (i in n) if (n[i] == "OutNoRoutes" || n[i] == "OutDatagrams") sum += $i }
    $1 == "Ip6OutNoRoutes" || $1 == "Udp6OutDatagrams" { sum += $2 }
    END { print sum + 0 }' /proc/net/snmp /proc/net/snmp6 2>/dev/null
}
api() { # метод путь [тело]
  curl -sS --fail-with-body --max-time 120 -b /tmp/jar -c /tmp/jar -X "$1" \
    -H 'Origin: http://127.0.0.1:9200' ${3:+-H 'Content-Type: application/json' -d "$3"} "$API$2"
}
holds() { # выражение Python над ответом d; ответ — со стандартного ввода
  python3 -c 'import json, sys
d = json.load(sys.stdin)
sys.exit(0 if eval(sys.argv[1]) else "не так: %s\n%.600s" % (sys.argv[1], json.dumps(d, ensure_ascii=False)))' "$1"
}
finishes() { # задание — до конца; печатает его
  local id job
  id=$(api POST /data/jobs "$1" | python3 -c 'import json,sys; print(json.load(sys.stdin)["id"])')
  for _ in {1..600}; do
    job=$(api GET /data/jobs | python3 -c 'import json,sys
print(json.dumps(next(j for j in json.load(sys.stdin) if j["id"] == sys.argv[1])))' "$id")
    if holds 'd["state"] not in ("queued","running")' <<<"$job" 2>/dev/null; then break; fi
    sleep 0.5
  done
  printf '%s\n' "$job"
}
installs() { # файл пакета
  install -o jafari-maps -g jafari-maps -m 0600 "$1" /var/lib/jafari-maps/data/packages/
  finishes "{\"kind\":\"install\",\"file\":\"${1##*/}\"}"
}
serves() { api GET /datasets | holds "d[0]['version'] == '$1'"; }
autonomy() {
  local region version before jmaps
  read -r region version </media/content/map
  jmaps=(runuser -u jafari-maps -- env JMAPS_DATA=/var/lib/jafari-maps/data
    JMAPS_STATE=/var/lib/jafari-maps/state JMAPS_MODE=air-gapped /opt/jafari-maps/current/bin/jmaps)

  step "air-gapped: установка и карта из подписанного пакета"
  before=$(attempts)
  /media/one/install.sh install --key "$pub" >/dev/null
  sed -i 's/^JMAPS_MODE=.*/JMAPS_MODE=air-gapped/' /etc/jafari-maps/maps.env
  echo "JMAPS_MANAGE_DATA=true" >>/etc/jafari-maps/maps.env
  refuses "air-gapped" "${jmaps[@]}" fetch "$region"
  refuses "unknown key" "${jmaps[@]}" package install /media/content/base.jmp
  "${jmaps[@]}" package trust "$pub"
  "${jmaps[@]}" package install /media/content/base.jmp --activate
  printf 'long enough password' | state create-org Office owner >/dev/null
  up
  api POST /auth/login '{"login":"owner","password":"long enough password"}' | holds 'd["user"]["role"] == "owner"'
  api GET /auth/status | holds 'd["mode"] == "air-gapped"'

  step "карта, поиск, маршрут, рельеф"
  works "$region" "$version-old"

  step "обновление карты дополнением и возврат прежней"
  installs /media/content/update.jmp | holds 'd["state"] == "done"'
  api POST "/data/datasets/$region/$version/activate"
  works "$region" "$version"
  api POST "/data/datasets/$region/$version-old/activate"
  works "$region" "$version-old"

  if [[ -x /opt/jafari-maps/current/bin/jmaps-hub ]]; then layers "$region"; fi

  step "наружу никто не обращался"
  down
  [[ $(attempts) = "$before" ]] || fail "попыток выйти наружу: $(($(attempts) - before))"
  # Счётчик и правда считает: одна попытка нарочно, адрес — из примеров (RFC 5737).
  if (exec 3<>/dev/tcp/192.0.2.1/443) 2>/dev/null; then fail "сеть есть"; fi
  [[ $(attempts) -gt $before ]] || fail "счётчик попыток не работает"
}
layers() { # регион: пакет слоёв от Data Hub, дополнение к нему, откат
  local region=$1 hub on
  # Hub здесь работает от службы, чтобы не готовить второго пользователя.
  hub=(runuser -u jafari-maps -- env JMAPS_HUB_DIR=/tmp/hub JMAPS_PACKAGE_KEY=/tmp/hub/sign.key
    /opt/jafari-maps/current/bin/jmaps-hub)
  on=(runuser -u jafari-maps --)
  "${on[@]}" mkdir -m 0700 /tmp/hub
  "${on[@]}" /opt/jafari-maps/current/bin/jmaps package keygen --name "Data Hub" /tmp/hub/sign.key >/dev/null
  cat >/tmp/points.toml <<'T'
id = "test-points"
names = { ru = "Пункты проверки", kk = "Тексеру нүктелері", en = "Test points" }
readiness = "ready"
group = "other"
theme = "test-points"
color = "#3366cc"
icon = "pin"
shape = "point"
kind = "reference"
bbox = [46.0, 40.0, 88.0, 56.0]
schedule = { every = "1d", fresh_for = "30d", at_least = "1h" }
license = { id = "CC0-1.0", attribution = "Проверка установки", url = "https://example.com/", store = true, redistribute = true, commercial = true }
[mapping]
id = "id"
name = { ru = "properties.name" }
T
  python3 - <<'T'
import json
def points(path, *rows):
    json.dump({"type": "FeatureCollection", "features": [
        {"type": "Feature", "id": i, "properties": {"name": n}, "geometry": {"type": "Point", "coordinates": [x, 43.2]}}
        for i, n, x in rows]}, open(path, "w"))
points("/tmp/v1.geojson", ("a", "Первый", 76.90), ("b", "Второй", 76.95), ("c", "Третий", 77.00))
points("/tmp/v2.geojson", ("a", "Первый", 76.90), ("b", "Второй, новый", 76.95), ("d", "Четвёртый", 77.05), ("e", "Пятый", 77.10))
points("/tmp/v3.geojson", ("a", "Первый", 76.90))
T
  chmod 0644 /tmp/points.toml /tmp/v?.geojson

  step "пакет слоёв: чужой ключ, порча, установка"
  "${hub[@]}" sources check >/dev/null
  "${hub[@]}" sources add /tmp/points.toml
  "${hub[@]}" import test-points /tmp/v1.geojson --format geojson
  "${hub[@]}" pack --layers test-points --id points --version 1
  installs /tmp/hub/packages/points-1.jmp | holds 'd["state"] == "failed" and d["error"] == "untrusted"'
  "${jmaps[@]}" package trust /tmp/hub/sign.key.pub >/dev/null
  python3 - <<'T'
d = bytearray(open("/tmp/hub/packages/points-1.jmp", "rb").read())
d[-20] ^= 1
open("/tmp/points-bad.jmp", "wb").write(d)
T
  installs /tmp/points-bad.jmp | holds 'd["state"] == "failed"'
  shows "$region" 0
  installs /tmp/hub/packages/points-1.jmp | holds 'd["state"] == "done"'
  shows "$region" 3

  step "дополнение слоёв и откат"
  "${hub[@]}" import test-points /tmp/v2.geojson --format geojson
  "${hub[@]}" pack --layers test-points --base 1 --id points --version 2
  api GET /data/packages/points-1.jmp/preview | holds 'd["layers"]'
  installs /tmp/hub/packages/points-2-from-1.jmp | holds 'd["state"] == "done"'
  shows "$region" 4
  installs /tmp/hub/packages/points-1.jmp | holds 'd["state"] == "failed" and d["error"] == "older"'
  shows "$region" 4
  local previous
  previous=$(api GET /sources/test-points/versions | python3 -c 'import json,sys
print(max(v["version"] for v in json.load(sys.stdin) if not v["current"]))')
  api POST /sources/test-points/rollback "{\"version\":$previous}" >/dev/null
  shows "$region" 3
  api GET /data/history | holds '{(h["action"], h["ok"]) for h in d if h["kind"] == "layers"} >= {("install", True), ("install", False), ("rollback", True)}'
  api GET /sources | holds 'all(s["status"] != "current" for s in d if s["definition"]["id"] != "test-points" and not s["definition"].get("internal"))'

  step "внутренний репозиторий: сервер сам находит и забирает новое"
  "${hub[@]}" import test-points /tmp/v3.geojson --format geojson >/dev/null
  "${hub[@]}" pack --layers test-points --id points --version 3 --base 2
  "${hub[@]}" pack --layers test-points --id points --version 3
  "${hub[@]}" publish
  "${hub[@]}" verify
  "${hub[@]}" serve >/tmp/hub.log 2>&1 &
  local repository=$! offer
  down
  printf 'JMAPS_UPDATES_URL=http://127.0.0.1:9240\nJMAPS_INTERNAL_NET=127.0.0.0/8\n' >>/etc/jafari-maps/maps.env
  up
  offer=$(api GET /data/updates | python3 -c 'import json,sys
d = json.load(sys.stdin)
print(next((p["file"] for p in d.get("packages", []) if p["state"] == "new"), "") or sys.exit("нет новых: %s" % d))')
  finishes "{\"kind\":\"download\",\"package\":\"$offer\"}" | holds 'd["state"] == "done"'
  finishes "{\"kind\":\"install\",\"file\":\"$offer\"}" | holds 'd["state"] == "done"'
  shows "$region" 1
  kill "$repository"
  wait "$repository" || true

  step "копия состояния со слоями"
  /opt/jafari-maps/current/install.sh backup >/dev/null
  [[ -n $(find /var/backups/jafari-maps -name engine.db) ]] || fail "в копии нет источников"
}
shows() { # регион число объектов в слое; 0 — слоя нет или он пуст
  api GET "/catalog?dataset=$1" | holds "sum(l['count'] or 0 for l in d['layers'] if (l.get('source') or {}).get('id') == 'test-points') == $2"
}
works() { # регион версия: всё, ради чего нужен сервер
  local head
  serves "$2"
  curl -fsS -o /tmp/index.html http://127.0.0.1:9200/
  ! grep -oE '(src|href)="(https?:)?//[^"]+' /tmp/index.html || fail "страница просит чужое"
  # Тайл с Алматы: 14/11694/6005 и рельеф под ним.
  head=$(curl -fsS -o /tmp/tile -w '%{http_code} %{size_download}' "$API/tiles/$1/$2/14/11694/6005")
  [[ $head = "200 "* && ${head#200 } -gt 100 ]] || fail "тайл: $head"
  head=$(curl -fsS -o /tmp/tile -w '%{http_code} %{size_download}' "$API/terrain/$1/$2/8/182/93")
  [[ $head = "200 "* && ${head#200 } -gt 100 ]] || fail "рельеф: $head"
  api POST /elevation '{"points":[[76.95,43.24]]}' | holds '600 < d["heights"][0] < 1200'
  curl -fsSG --data-urlencode 'q=Алматы' "$API/search" | holds 'd["hits"][0]["name"] == "Алматы"'
  if [[ -x /opt/jafari-maps/current/bin/jmaps-hub ]]; then
    # Указатель слоёв сервер строит сам, в фоне.
    for _ in {1..120}; do
      if api GET "/catalog?dataset=$1" | holds 'not d["preparing"]' 2>/dev/null; then break; fi
      sleep 0.5
    done
    api GET "/catalog?dataset=$1" | holds 'next(l for l in d["layers"] if l["id"] == "education")["count"] > 100'
    api GET "/catalog/objects?dataset=$1&layers=education&bbox=76.8,43.1,77.1,43.4&zoom=12" | holds 'd["layers"]["education"]["marks"]'
  fi
  api POST /route '{"points":[[76.95,43.24],[71.43,51.13]],"profile":"car"}' >/tmp/route
  holds '1.0e6 < (d.get("routes") or [d])[0]["distance"] < 1.5e6' </tmp/route
}

step "сети нет"
[[ $(ls /sys/class/net) = lo ]] || fail "сеть есть"

step "чужая, изменённая и неизвестно чья поставка"
refuses "укажите --key" /media/one/install.sh install
refuses "не сходится" /media/foreign/install.sh install --key "$pub"
refuses "другой" /media/foreign/install.sh install --fingerprint "$(printf '0000:%.0s' {1..7})0000"
refuses "повреждена" /media/altered/install.sh install --key "$pub"
refuses "не обычные файлы" /media/linked/install.sh install --key "$pub"
[[ ! -e /opt/jafari-maps && ! -e /etc/jafari-maps ]] || fail "отказ оставил следы"

step "установка и повтор"
/media/one/install.sh install --key "$pub"
first=$(readlink /opt/jafari-maps/current)
# Служба владеет своим каталогом и могла подложить ссылку: root по ней не ходит.
mkdir -m 0755 /tmp/victim
rmdir /var/lib/jafari-maps/data/packages
runuser -u jafari-maps -- ln -s /tmp/victim /var/lib/jafari-maps/data/packages
/media/one/install.sh install >/dev/null
[[ $(stat -c '%a %U' /tmp/victim) = "755 root" ]] || fail "каталог root отдан службе по ссылке"
rm /var/lib/jafari-maps/data/packages
/media/one/install.sh install >/dev/null
[[ $(stat -c %U /var/lib/jafari-maps/data/packages) = jafari-maps ]] || fail "владелец packages"
[[ $(stat -c '%a %U' /var/lib/jafari-maps/state) = "700 jafari-maps" ]] || fail "права состояния"
echo "JMAPS_LOG=warn" >>/etc/jafari-maps/maps.env
/media/one/install.sh install | grep -q "уже установлена" || fail "повтор"
grep -q JMAPS_LOG /etc/jafari-maps/maps.env || fail "настройки заменены"

step "запуск от своего пользователя"
up
[[ $(ps -o user= -p "$SERVER" 2>/dev/null || stat -c %U "/proc/$SERVER") = jafari* ]] || fail "не тот пользователь"
refuses "ещё работает" /media/two/install.sh install
down
printf 'long enough password' | state create-org Office owner >/dev/null

step "копии"
for _ in 1 2 3; do /opt/jafari-maps/current/install.sh backup --keep 2 >/dev/null; sleep 1.1; done
copies=(/var/backups/jafari-maps/*)
[[ ${#copies[@]} = 2 ]] || fail "хранится не 2 копии"

step "обновление, откат, откат с состоянием"
/media/two/install.sh install
[[ $(readlink /opt/jafari-maps/current) != "$first" ]] || fail "не обновилось"
copies=(/var/backups/jafari-maps/before-*)
[[ ${#copies[@]} = 1 && -f ${copies[0]}/maps.db ]] || fail "нет копии перед обновлением"
printf 'long enough password' | state create-org Second second >/dev/null
/opt/jafari-maps/current/install.sh rollback --restore-state
[[ $(readlink /opt/jafari-maps/current) = "$first" ]] || fail "не откатилось"
printf 'long enough password' | state create-org Second second >/dev/null || fail "состояние не вернулось"
/opt/jafari-maps/current/install.sh rollback
[[ $(readlink /opt/jafari-maps/current) != "$first" ]] || fail "не вернулось вперёд"
refuses "копии состояния" /opt/jafari-maps/current/install.sh rollback --restore-state
up; down

step "сборка, которая не запускается: автоматический возврат"
# Настоящего systemd в контейнере нет. Подставной запускает то, что написано в
# юните, и этого достаточно, чтобы пройти весь путь самого скрипта.
mkdir -p /run/systemd/system
cat >/usr/local/bin/systemctl <<'T'
#!/bin/bash
pid=/run/fake.pid
alive() { [[ -f $pid ]] && kill -0 "$(<$pid)" 2>/dev/null; }
case "$*" in
  *is-active*) alive ;;
  "stop jafari-maps") alive && { kill "$(<$pid)"; while alive; do sleep 0.1; done; }; exit 0 ;;
  "restart jafari-maps")
    alive && { kill "$(<$pid)"; while alive; do sleep 0.1; done; }
    set -a; . "$(sed -n 's/^EnvironmentFile=//p' /etc/systemd/system/jafari-maps.service)"
    read -ra run < <(sed -n 's/^ExecStart=//p' /etc/systemd/system/jafari-maps.service)
    setsid setpriv --reuid jafari-maps --regid jafari-maps --init-groups "${run[@]}" >>/tmp/service.log 2>&1 </dev/null &
    echo $! >$pid ;;
esac
T
chmod +x /usr/local/bin/systemctl
/media/one/install.sh install >/dev/null
good=$(readlink /opt/jafari-maps/current)
/opt/jafari-maps/current/install.sh status >/dev/null || { cat /tmp/service.log; fail "служба не запустилась"; }
refuses "работает прежняя версия" /media/broken/install.sh install
[[ $(readlink /opt/jafari-maps/current) = "$good" ]] || fail "не вернулась прежняя"
/opt/jafari-maps/current/install.sh status >/dev/null || fail "прежняя не запущена"
systemctl stop jafari-maps
rm -r /run/systemd /usr/local/bin/systemctl

step "удаление с сохранением данных и полное"
/opt/jafari-maps/current/install.sh uninstall
[[ ! -e /opt/jafari-maps && -f /var/lib/jafari-maps/state/maps.db ]] || fail "удаление"
/media/one/install.sh install
state verify-audit >/dev/null || fail "прежнее состояние не принято"
refuses "--yes" /opt/jafari-maps/current/install.sh uninstall --purge
/opt/jafari-maps/current/install.sh uninstall --purge --yes
[[ ! -e /var/lib/jafari-maps && ! -e /etc/jafari-maps && ! -e /var/backups/jafari-maps ]] || fail "осталось после --purge"

step "в свой каталог, без root"
install -d -o nobody /tmp/own
runuser -u nobody -- /media/one/install.sh install --root /tmp/own/maps --key "$pub"
runuser -u nobody -- /tmp/own/maps/opt/jafari-maps/current/install.sh run >/tmp/own.log 2>&1 &
SERVER=$!
for i in {1..60}; do
  if /tmp/own/maps/opt/jafari-maps/current/install.sh status; then break; fi
  [[ $i -lt 60 ]] || { cat /tmp/own.log; fail "не ответил"; }
  sleep 0.5
done >/dev/null
kill "$SERVER"
wait "$SERVER" || true

if [[ -x /media/one/bin/jmaps-hub ]]; then
  step "машина Data Hub"
  root=/tmp/own/hub at=/tmp/own/hub/opt/jafari-maps/current
  refuses "уже установлен сервер" runuser -u nobody -- /media/one/install.sh install --hub --root /tmp/own/maps --key "$pub"
  runuser -u nobody -- /media/one/install.sh install --hub --root "$root" --key "$pub" >/dev/null
  [[ -f $root/etc/systemd/system/jafari-maps-hub.service && ! -e $root/etc/systemd/system/jafari-maps.service ]] || fail "юниты Hub"
  [[ $(stat -c %a "$root/var/lib/jafari-maps/hub") = 700 ]] || fail "права каталога Hub"
  runuser -u nobody -- "$at/install.sh" run >/tmp/hub.log 2>&1 &
  SERVER=$!
  for i in {1..60}; do
    if runuser -u nobody -- "$at/install.sh" status; then break; fi
    [[ $i -lt 60 ]] || { cat /tmp/hub.log; fail "Hub не ответил"; }
    sleep 0.5
  done >/dev/null
  kill "$SERVER"
  wait "$SERVER" || true
fi

if [[ -d /media/content ]]; then autonomy; else step "набор карты не дан: работа без сети не проверена"; fi
step "всё верно"
