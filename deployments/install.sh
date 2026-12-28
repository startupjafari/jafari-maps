#!/usr/bin/env bash
# Установка Jafari Maps из каталога поставки. Интернет не нужен и не используется.
# Каталог собирает ./deploy.sh bundle; описание — docs/INSTALL.md.
set -euo pipefail
HERE=$(cd "$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")" && pwd)

say() { printf '%s\n' "$*"; }
die() { printf 'Ошибка: %s\n' "$*" >&2; exit 1; }
usage() {
  cat <<'T'
Jafari Maps — ./install.sh <команда> [ключи]

  verify               проверить подпись и суммы поставки, ничего не меняя
       --bundle КАТАЛОГ   не этой, а другой: своим сценарием, ничего из неё не запуская
  install              установить или обновить; повторный запуск безопасен
  rollback             вернуть предыдущую версию программы
       --restore-state    и состояние из копии, сделанной перед обновлением
  status               что установлено и работает ли
  backup [--keep N]    копия состояния; хранить последние N (по умолчанию 14)
  run                  запустить сервер в этом окне (там, где нет systemd)
  uninstall            удалить программу; карты, состояние и настройки остаются
       --purge --yes      удалить и их — безвозвратно

Чья поставка — решаете вы, поэтому первая проверка требует одного из ключей:
  --key ФАЙЛ           открытый ключ издателя (.pub), полученный отдельно от поставки
  --fingerprint X      его отпечаток, сверенный с издателем по другому каналу
Дальше ключ хранится в установке, и обновления сверяются с ним.

  --hub                эта машина — Data Hub (готовит пакеты), а не сервер карт;
                       указывается при первой установке и дальше помнится
  --root КАТАЛОГ       установить целиком в этот каталог: без прав root и без systemd
  --no-start           не запускать службу
T
}

# ----------------------------------------------------------------- параметры --
command=${1:-help}; shift || true
ROOT='' KEY='' FINGERPRINT='' START=1 RESTORE=0 PURGE=0 YES=0 KEEP=14 HUB=0 BUNDLE=''
while [[ $# -gt 0 ]]; do
  case $1 in
    --root | --key | --fingerprint | --keep | --bundle) [[ $# -ge 2 ]] || die "после $1 нужно значение" ;;&
    --root) ROOT=$2; shift ;;
    --key) KEY=$2; shift ;;
    --fingerprint) FINGERPRINT=$2; shift ;;
    --keep) KEEP=$2; shift ;;
    --bundle) BUNDLE=$2; shift ;;
    --no-start) START=0 ;;
    --restore-state) RESTORE=1 ;;
    --purge) PURGE=1 ;;
    --yes) YES=1 ;;
    --hub) HUB=1 ;;
    *) usage >&2; exit 2 ;;
  esac
  shift
done
if [[ -n $BUNDLE ]]; then
  # Устанавливает поставку только её собственный сценарий, уже проверенный.
  [[ $command = verify ]] || die "--bundle — только для verify"
  [[ -d $BUNDLE && ! -L $BUNDLE ]] || die "нет каталога поставки $BUNDLE"
  HERE=$(cd "$BUNDLE" && pwd -P)
fi
[[ $KEEP =~ ^[1-9][0-9]{0,3}$ ]] || die "--keep: нужно число от 1"
if [[ -n $ROOT ]]; then
  mkdir -p "$ROOT"
  ROOT=$(cd "$ROOT" && pwd -P)
  # Пути попадают в файл настроек и в юнит, где пробелы имеют смысл.
  [[ $ROOT =~ ^/[A-Za-z0-9._/-]+$ ]] || die "--root: недопустимый путь: $ROOT"
elif [[ $HERE = */opt/jafari-maps/releases/* && $HERE != /opt/jafari-maps/releases/* ]]; then
  # Копия внутри установки с --root знает своё место сама.
  ROOT=${HERE%/opt/jafari-maps/releases/*}
fi
APP=$ROOT/opt/jafari-maps
ETC=$ROOT/etc/jafari-maps
VAR=$ROOT/var/lib/jafari-maps
BACKUPS=$ROOT/var/backups/jafari-maps
UNITS=$ROOT/etc/systemd/system
OWNER=jafari-maps
SETTINGS=$ETC/maps.env SERVICES=(jafari-maps) TIMERS=(jafari-maps-backup.timer)
if [[ -f $ETC/hub.env ]]; then HUB=1; fi
if [[ $HUB = 1 ]]; then
  [[ ! -f $ETC/maps.env ]] || die "здесь уже установлен сервер карт: Data Hub ставят на другую машину или в свой --root"
  SETTINGS=$ETC/hub.env SERVICES=(jafari-maps-hub jafari-maps-hub-serve) TIMERS=()
fi

need_root() {
  if [[ -z $ROOT && $EUID != 0 ]]; then die "нужны права root (или --root КАТАЛОГ для установки без них)"; fi
}
running() { # хоть одна из служб
  local s
  for s in "${SERVICES[@]}"; do if systemctl is-active --quiet "$s"; then return 0; fi; done
  return 1
}
managed() { [[ -z $ROOT && -d /run/systemd/system ]] && command -v systemctl >/dev/null; }
# Программа всегда работает от своего пользователя, даже когда скрипт — от root.
as_owner() {
  if [[ -z $ROOT && $EUID = 0 ]]; then runuser -u "$OWNER" -- "$@"; else "$@"; fi
}
own() { if [[ -z $ROOT && $EUID = 0 ]]; then chown "$OWNER:$OWNER" "$@"; fi; }
release_of() { if [[ -L $APP/$1 ]]; then readlink "$APP/$1"; fi; }
point() { # ссылка цель — одним переименованием
  ln -sfn "$2" "$APP/.$1.new"
  mv -T "$APP/.$1.new" "$APP/$1"
}
setting() { # значение из файла настроек, как его прочитает systemd
  sed -n "s/^$1=//p" "$SETTINGS" | tail -n 1
}

# ------------------------------------------------------------------ проверка --
fingerprint() { # как у jmaps package keygen
  base64 -d <<<"$1" | sha256sum | cut -c1-32 | sed 's/..../&:/g; s/:$//'
}
trusted_key() { # печатает открытый ключ, которому велел верить администратор
  local line='' name key
  if [[ -n $KEY ]]; then
    read -r line <"$KEY" || true
  elif [[ -n $FINGERPRINT ]]; then
    read -r line <"$HERE/release.pub" || true
    key=${line%$'\r'} key=${key##* }
    [[ ${key:-} =~ ^[A-Za-z0-9+/]{43}=$ && $(fingerprint "$key") = "${FINGERPRINT,,}" ]] ||
      die "отпечаток ключа в поставке другой: поставка не от вашего издателя"
  elif [[ -f $ETC/release.pub ]]; then
    read -r line <"$ETC/release.pub" || true
  else
    die "укажите --key или --fingerprint: без них нельзя узнать, чья это поставка.
Получите отпечаток у издателя другим путём (по телефону, на бумаге), а не из самой поставки."
  fi
  # Имя может быть с пробелами: ключ — то, что после последнего.
  line=${line%$'\r'} key=${line##* } name=${line% *}
  name=${name//[[:cntrl:]]/}
  [[ $key =~ ^[A-Za-z0-9+/]{43}=$ && -n $name && $name != "$key" ]] || die "это не открытый ключ Jafari Maps"
  printf '%s %s\n' "$name" "$key"
}
VERIFIED='' # проверенный список сумм: сам файл на носителе потом могут заменить
cmd_verify() {
  local key tmp ok=0 extra f
  [[ $HERE != "$APP"/releases/* ]] || die "запустите install.sh из каталога поставки, а не из установленной программы"
  for f in SHA256SUMS SHA256SUMS.sig; do [[ -f $HERE/$f ]] || die "в поставке нет $f"; done
  key=$(trusted_key)
  tmp=$(mktemp -d)
  cp "$HERE/SHA256SUMS" "$HERE/SHA256SUMS.sig" "$tmp"
  # Ed25519 в SubjectPublicKeyInfo: постоянное начало и 32 байта ключа (RFC 8410).
  printf -- '-----BEGIN PUBLIC KEY-----\nMCowBQYDK2VwAyEA%s\n-----END PUBLIC KEY-----\n' "${key##* }" >"$tmp/key.pem"
  if command -v openssl >/dev/null; then
    if openssl pkeyutl -verify -pubin -inkey "$tmp/key.pem" -rawin \
      -in "$tmp/SHA256SUMS" -sigfile "$tmp/SHA256SUMS.sig" >/dev/null 2>&1; then ok=1; fi
  elif [[ -x $APP/current/bin/jmaps && $HERE != "$(readlink -f "$APP/current")" ]]; then
    # Прежняя, уже проверенная программа, а не та, что в поставке.
    printf '%s\n' "$key" >"$tmp/key.pub"
    if "$APP/current/bin/jmaps" package verify-signature --key "$tmp/key.pub" \
      "$tmp/SHA256SUMS" >/dev/null 2>&1; then ok=1; fi
  else
    rm -rf -- "$tmp"
    die "нужен openssl 3: проверить подпись нечем"
  fi
  VERIFIED=$(<"$tmp/SHA256SUMS")
  rm -rf -- "$tmp"
  [[ $ok = 1 ]] || die "подпись не сходится: поставка изменена или подписана другим ключом"
  # По ссылке сойдётся и сумма чужого файла, а подменить его можно уже после проверки.
  extra=$(find "$HERE" -mindepth 1 ! -type d ! -type f)
  [[ -z $extra ]] || die "в поставке не обычные файлы: $extra"
  (cd "$HERE" && sha256sum --check --strict --quiet <<<"$VERIFIED") || die "поставка повреждена"
  extra=$(cd "$HERE" && comm -13 \
    <(cut -c67- <<<"$VERIFIED" | LC_ALL=C sort) \
    <(find . ! -type d ! -path ./SHA256SUMS ! -path ./SHA256SUMS.sig | LC_ALL=C sort))
  [[ -z $extra ]] || die "в поставке есть файлы, которых нет в списке: $extra"
  say "Подпись верна (${key% *}, $(fingerprint "${key##* }")), файлы целы"
}

# ----------------------------------------------------------------- состояние --
in_use() { # держит ли каталог состояния работающий сервер
  local lock
  if [[ $HUB = 1 ]]; then return 1; fi
  lock=$(setting JMAPS_STATE)/server.lock
  [[ -f $lock ]] && ! flock -n "$lock" true
}
stop() {
  if managed && running; then systemctl stop "${SERVICES[@]}"; fi
  if in_use; then die "сервер ещё работает: остановите его и повторите"; fi
}
ready() {
  local listen host port line path=/readyz
  local cert
  listen=$(setting JMAPS_LISTEN) cert=$(setting JMAPS_TLS_CERT)
  if [[ $HUB = 1 ]]; then
    listen=$(setting JMAPS_HUB_LISTEN) path=/healthz cert=$(setting JMAPS_HUB_TLS_CERT)
  fi
  port=${listen##*:} host=${listen%:*}
  case $host in 0.0.0.0) host=127.0.0.1 ;; '[::]') host=::1 ;; '['*) host=${host:1:-1} ;; esac
  if [[ -n $cert ]]; then
    # Без curl TLS не проверить; тогда довольствуемся открытым портом.
    if ! command -v curl >/dev/null; then (exec 3<>"/dev/tcp/$host/$port") 2>/dev/null; return; fi
    curl -fsk -o /dev/null --max-time 3 "https://$listen$path"
    return
  fi
  line=$( (exec 3<>"/dev/tcp/$host/$port" && printf 'GET %s HTTP/1.0\r\n\r\n' "$path" >&3 &&
    timeout 3 head -n 1 <&3) 2>/dev/null) || return 1
  [[ $line = *' 200'* ]]
}
start() { # 0 — отвечает или запускать нечем
  if [[ $START = 0 ]]; then return; fi
  if ! managed; then say "systemd здесь нет, запуск: $APP/current/install.sh run"; return; fi
  systemctl enable --quiet "${SERVICES[@]}" "${TIMERS[@]}"
  systemctl restart "${SERVICES[@]}"
  if [[ ${#TIMERS[@]} -gt 0 ]]; then systemctl start "${TIMERS[@]}"; fi
  # Сервер сверяет суммы всей карты, прежде чем ответить.
  for _ in {1..240}; do
    if ready; then say "Работает: $(setting JMAPS_LISTEN)$(setting JMAPS_HUB_LISTEN)"; return; fi
    running || break
    sleep 0.5
  done
  return 1
}
copy_state() { # куда — программой, которая сейчас установлена
  JMAPS_STATE=$(setting JMAPS_STATE) as_owner "$APP/current/bin/jmaps" state backup "$1" >/dev/null
}

# ------------------------------------------------------------------- команды --
units() {
  local f
  mkdir -p "$UNITS"
  for f in "$1"/systemd/jafari-maps*.{service,timer}; do
    # Юниты Hub — только на его машине, и наоборот.
    if [[ $f = */jafari-maps-hub* ]]; then [[ $HUB = 1 ]] || continue; else [[ $HUB = 0 ]] || continue; fi
    sed "s#/opt/jafari-maps#$APP#g; s#/etc/jafari-maps#$ETC#g
      s#/var/lib/jafari-maps#$VAR#g; s#/var/backups/jafari-maps#$BACKUPS#g" "$f" >"$UNITS/.new"
    chmod 0644 "$UNITS/.new"
    mv "$UNITS/.new" "$UNITS/${f##*/}"
  done
  if managed; then systemctl daemon-reload; fi
}
cmd_install() {
  local version release key old tmp f backup=''
  need_root
  cmd_verify
  key=$(trusted_key)
  version=$(<"$HERE/VERSION")
  [[ $version =~ ^[0-9A-Za-z.+-]+$ ]] || die "непонятная версия: $version"
  # Две сборки одной версии — разные выпуски.
  release=$version-$(sha256sum <<<"$VERIFIED" | cut -c1-8)
  old=$(release_of current)

  if [[ -z $ROOT ]] && ! id "$OWNER" >/dev/null 2>&1; then
    groupadd --system "$OWNER"
    useradd --system --gid "$OWNER" --home-dir "$VAR" --no-create-home --shell /usr/sbin/nologin "$OWNER"
  fi
  mkdir -p "$APP/releases" "$ETC" "$VAR" "$BACKUPS"
  chmod 0755 "$APP" "$APP/releases" "$VAR"
  chmod 0750 "$ETC"
  chmod 0700 "$BACKUPS"
  own "$VAR" "$BACKUPS"
  # Внутри $VAR хозяин — служба: взломанная, она подложила бы ссылку на чужой каталог.
  # Поэтому root здесь ничего не создаёт и по ссылкам не ходит.
  local dirs=(data data/datasets data/packages state) private=state
  if [[ $HUB = 1 ]]; then dirs=(hub data data/datasets) private=hub; fi
  for f in "${dirs[@]}"; do
    as_owner mkdir -p "$VAR/$f" 2>/dev/null || true
    [[ -d $VAR/$f ]] || die "нет каталога $VAR/$f, и служба не может его создать"
    if [[ -z $ROOT && $EUID = 0 && $(realpath "$VAR/$f") = "$VAR/$f" ]]; then
      chown -h "$OWNER:$OWNER" "$VAR/$f"
    fi
  done
  as_owner chmod 0700 "$VAR/$private"

  if [[ ! -d $APP/releases/$release ]]; then
    tmp=$(mktemp -d "$APP/releases/.new-XXXXXX")
    # shellcheck disable=SC2064
    trap "rm -rf -- '$tmp'" EXIT
    cp -R "$HERE/bin" "$HERE/web" "$HERE/systemd" "$HERE/docs" "$HERE/licenses" \
      "$HERE/install.sh" "$HERE/VERSION" "$HERE/SHA256SUMS" "$HERE/SHA256SUMS.sig" "$tmp"
    # Носитель мог измениться после проверки: дальше доверяем только этой копии.
    (cd "$tmp" && sha256sum --check --strict --quiet --ignore-missing <<<"$VERIFIED") ||
      die "файлы изменились во время установки"
    chmod -R u=rwX,go=rX "$tmp"
    chmod 0755 "$tmp"/bin/* "$tmp/install.sh"
    "$tmp/bin/jmaps" --version >/dev/null ||
      die "программа не запускается на этой системе: нужны Linux $(<"$HERE/ARCH") и glibc не старше сборки, см. docs/INSTALL.md"
    mv -T "$tmp" "$APP/releases/$release"
    trap - EXIT
  fi
  printf '%s\n' "$key" >"$ETC/release.pub"
  if [[ ! -f $SETTINGS ]]; then
    sed "s#/opt/jafari-maps#$APP#g; s#/etc/jafari-maps#$ETC#g; s#/var/lib/jafari-maps#$VAR#g" \
      "$HERE/systemd/${SETTINGS##*/}" >"$SETTINGS"
    # В настройках может появиться токен.
    chmod 0640 "$SETTINGS"
  fi
  if [[ -z $ROOT ]]; then chgrp -R "$OWNER" "$ETC"; fi

  if [[ $old = "releases/$release" ]]; then
    units "$APP/current"
    say "Версия $release уже установлена"
    if [[ $START = 1 ]] && managed && ! running; then
      start || die "не отвечает: journalctl -u ${SERVICES[0]}"
    fi
    return
  fi

  if [[ -n $old && $HUB = 1 ]]; then
    # Программа с такими настройками не запустится: лучше сказать до остановки прежней.
    case $(setting JMAPS_HUB_LISTEN) in
      '' | 127.* | '[::1]:'*) ;;
      *) [[ -n $(setting JMAPS_HUB_TLS_CERT) || $(setting JMAPS_HUB_INSECURE) = true ]] ||
        die "репозиторий открыт в сеть без шифрования: задайте в $SETTINGS JMAPS_HUB_TLS_CERT и JMAPS_HUB_TLS_KEY
или, понимая это, JMAPS_HUB_INSECURE=true. Работает прежняя версия" ;;
    esac
    stop
  fi
  if [[ -n $old && $HUB = 0 && -f $(setting JMAPS_STATE)/maps.db ]]; then
    stop
    backup=$BACKUPS/before-$release-$(date -u +%Y%m%dT%H%M%SZ)
    copy_state "$backup" || die "копия состояния не сделана, обновление отменено"
    say "Копия состояния: $backup"
  fi
  if [[ -n $old ]]; then
    point previous "$old"
    printf '%s\n' "$backup" >"$APP/previous.backup"
  fi
  point current "releases/$release"
  units "$APP/current"
  if ! start; then
    if managed; then journalctl -u "${SERVICES[-1]}" -n 20 --no-pager >&2 || true; fi
    [[ -n $old ]] || die "не отвечает: journalctl -u ${SERVICES[-1]}"
    say "Новая версия не отвечает — возвращаю прежнюю"
    # Новой ещё никто не пользовался: вернуть состояние из копии безопасно.
    if [[ -n $backup ]]; then RESTORE=1; fi
    cmd_rollback
    die "обновление отменено, работает прежняя версия"
  fi
  say "Установлено: $release"
  if [[ -z $old && $HUB = 1 ]]; then
    say "Настройки — $SETTINGS; ключ подписи и расписание — $APP/current/docs/INSTALL.md"
  elif [[ -z $old ]]; then
    say "Карты устанавливаются отдельно: jmaps package install, см. $APP/current/docs/INSTALL.md"
  fi
}
cmd_rollback() {
  local now to backup='' state
  need_root
  now=$(release_of current) to=$(release_of previous)
  [[ -n $to && -d $APP/$to ]] || die "предыдущей версии нет"
  if [[ -f $APP/previous.backup ]]; then backup=$(<"$APP/previous.backup"); fi
  if [[ $HUB = 1 ]]; then
    [[ $RESTORE = 0 ]] || die "у Data Hub копии состояния нет: данные источников он получает заново"
    [[ -x $APP/$to/bin/jmaps-hub ]] || die "в предыдущей версии нет Data Hub"
    # Молча открыть закрытый репозиторий нельзя.
    if [[ -e $VAR/hub/access/tokens ]] && ! "$APP/$to/bin/jmaps-hub" token --help >/dev/null 2>&1; then
      die "прежняя версия не знает токенов: репозиторий прочтёт любой, кто достанет до порта.
Закройте порт сетевым экраном, уберите $VAR/hub/access/tokens и повторите"
    fi
  fi
  state=$(setting JMAPS_STATE)
  stop
  if [[ $RESTORE = 1 ]]; then
    [[ -n $backup && -d $backup ]] || die "копии состояния для этой версии нет"
    as_owner env JMAPS_STATE="$state" "$APP/$to/bin/jmaps" state restore "$backup"
  elif [[ $HUB = 0 && -f $state/maps.db ]] &&
    ! as_owner env JMAPS_STATE="$state" "$APP/$to/bin/jmaps" state verify-audit >/dev/null; then
    start || true
    die "прежняя версия не читает нынешнее состояние. Вернуть и его: rollback --restore-state
(копия $backup; сделанное после обновления останется в $state рядом с базой)"
  fi
  point previous "$now"
  : >"$APP/previous.backup"
  point current "$to"
  units "$APP/current"
  start || die "не отвечает: journalctl -u ${SERVICES[-1]}"
  say "Действует ${to#releases/}"
}
cmd_status() {
  local now; now=$(release_of current)
  [[ -n $now ]] || { say "не установлено"; return 1; }
  say "версия      ${now#releases/}"
  say "предыдущая  $(release_of previous | sed 's#^releases/##')"
  local what='сервер    ' rc=0 f
  if [[ $HUB = 1 ]]; then what='раздача   '; fi
  if ready; then say "$what  работает  $(setting JMAPS_LISTEN)$(setting JMAPS_HUB_LISTEN)"; else say "$what  не отвечает"; rc=1; fi
  if [[ $HUB = 1 ]] && managed; then
    if systemctl is-active --quiet jafari-maps-hub; then say "расписание  работает"
    else say "расписание  остановлено: journalctl -u jafari-maps-hub"; rc=1; fi
  fi
  return $rc
}
cmd_backup() {
  [[ -n $(release_of current) ]] || die "не установлено"
  [[ $HUB = 0 ]] || die "для Data Hub храните ключ подписи и $VAR/hub/hub.key, остальное он получит заново"
  local out; out=$BACKUPS/$(date -u +%Y%m%dT%H%M%SZ)
  copy_state "$out"
  say "$out"
  # Только ежедневные копии: сделанные перед обновлением удаляют вручную.
  find "$BACKUPS" -mindepth 1 -maxdepth 1 -type d -name '2???????T??????Z' | LC_ALL=C sort |
    head -n "-$KEEP" | xargs -r rm -rf --
}
cmd_run() {
  [[ -n $(release_of current) ]] || die "не установлено"
  set -a
  # shellcheck disable=SC1090
  . "$SETTINGS"
  set +a
  local program=jmaps
  if [[ $HUB = 1 ]]; then program=jmaps-hub; fi # раздача; расписание — jmaps-hub run
  if [[ -z $ROOT && $EUID = 0 ]]; then
    exec setpriv --reuid "$OWNER" --regid "$OWNER" --init-groups "$APP/current/bin/$program" serve
  fi
  exec "$APP/current/bin/$program" serve
}
cmd_uninstall() {
  need_root
  if [[ $PURGE = 1 && $YES = 0 ]]; then
    die "--purge удалит карты, учётные записи, ключи и копии: $VAR, $BACKUPS, $ETC. Подтвердите: --yes"
  fi
  if [[ -f $SETTINGS ]]; then stop; fi
  if managed; then systemctl disable --quiet --now "${TIMERS[@]}" "${SERVICES[@]}" 2>/dev/null || true; fi
  rm -f -- "$UNITS"/jafari-maps.service "$UNITS"/jafari-maps-backup.{service,timer} \
    "$UNITS"/jafari-maps-hub{,-serve}.service
  if managed; then systemctl daemon-reload; fi
  rm -rf -- "${APP:?}"
  if [[ $PURGE = 1 ]]; then
    rm -rf -- "${VAR:?}" "${BACKUPS:?}" "${ETC:?}"
    say "Удалено всё"
  else
    say "Программа удалена. Остались: $VAR, $BACKUPS, $ETC"
  fi
}

case $command in
  help | -h | --help) usage ;;
  verify | install | rollback | status | backup | run | uninstall) "cmd_$command" ;;
  *) usage >&2; exit 2 ;;
esac
