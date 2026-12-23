#!/usr/bin/env bash
# Проверка установки поставки в контейнере без сети; вызывает CI.
#   test-install.sh <каталог поставки> <ключ издателя> [образ с glibc и openssl]
# Своё создаёт только во временном каталоге и в контейнере, который удаляется.
set -euo pipefail

if [[ ${1:-} != --inside ]]; then
  bundle=$(readlink -f "$1") key=$(readlink -f "$2") image=${3:-rust:1.100-trixie}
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
step "всё верно"
