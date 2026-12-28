#!/usr/bin/env bash
# Единая точка входа Jafari Maps: сборка, запуск, данные, проверки.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
ROOT=$PWD

# ---------------------------------------------------------------- настройки --
VARS=(DEPLOY_STATE_DIR DEPLOY_BIND DEPLOY_PORT_SERVER DEPLOY_PORT_WEB
  DEPLOY_PORT_HUB DEPLOY_REGION DEPLOY_PRIVATE DEPLOY_MODE DEPLOY_MANAGE
  DEPLOY_INTERNAL_NET DEPLOY_GATEWAY DEPLOY_CONTACT DEPLOY_UPDATES_URL DEPLOY_NANO_URL DEPLOY_NANO_MODEL
  DEPLOY_VOICE_LISTEN_URL DEPLOY_VOICE_SPEAK_URL
  DEPLOY_INTERNAL_CA DEPLOY_HUB_TLS_CERT DEPLOY_HUB_TLS_KEY
  DEPLOY_SKIP_BUILD DEPLOY_JOBS
  DEPLOY_SIGN_KEY DEPLOY_IMAGE_TAG DEPLOY_HOST DEPLOY_SSH_CONFIG)
load_settings() {
  local v line
  declare -A given=()
  for v in "${VARS[@]}"; do if [[ -v $v ]]; then given[$v]=${!v}; fi; done
  if [[ -f deploy.env ]]; then
    while IFS= read -r line || [[ -n $line ]]; do
      [[ $line =~ ^[[:space:]]*(#|$) ]] && continue
      [[ $line =~ ^(DEPLOY_[A-Z_]+)=(.*)$ ]] || die "deploy.env: непонятная строка: $line"
      printf -v "${BASH_REMATCH[1]}" '%s' "${BASH_REMATCH[2]}"
    done <deploy.env
  fi
  for v in "${!given[@]}"; do printf -v "$v" '%s' "${given[$v]}"; done
  : "${DEPLOY_STATE_DIR:=.deploy}" "${DEPLOY_BIND:=127.0.0.1}"
  : "${DEPLOY_PORT_SERVER:=9200}" "${DEPLOY_PORT_WEB:=9210}" "${DEPLOY_REGION:=kazakhstan}"
  : "${DEPLOY_MODE:=on-premise}" "${DEPLOY_PRIVATE:=0}" "${DEPLOY_SKIP_BUILD:=0}" "${DEPLOY_JOBS:=}"
  : "${DEPLOY_PORT_HUB:=9240}" "${DEPLOY_MANAGE:=0}" "${DEPLOY_INTERNAL_NET:=}"
  : "${DEPLOY_NANO_URL:=}" "${DEPLOY_NANO_MODEL:=}"
  : "${DEPLOY_VOICE_LISTEN_URL:=}" "${DEPLOY_VOICE_SPEAK_URL:=}"
  : "${DEPLOY_GATEWAY:=}" "${DEPLOY_CONTACT:=}" "${DEPLOY_UPDATES_URL:=}"
  : "${DEPLOY_HOST:=}" "${DEPLOY_SSH_CONFIG:=}"
  : "${DEPLOY_INTERNAL_CA:=}" "${DEPLOY_HUB_TLS_CERT:=}" "${DEPLOY_HUB_TLS_KEY:=}"
  [[ $DEPLOY_STATE_DIR = /* ]] || DEPLOY_STATE_DIR=$ROOT/$DEPLOY_STATE_DIR
  [[ $DEPLOY_STATE_DIR =~ ^/[^/]+/[^/]+ ]] || die "DEPLOY_STATE_DIR слишком близко к корню: $DEPLOY_STATE_DIR"
  [[ $DEPLOY_REGION =~ ^[a-z][a-z0-9-]*$ ]] || die "DEPLOY_REGION: недопустимое имя"
  [[ $DEPLOY_MODE =~ ^(online|on-premise|air-gapped)$ ]] || die "DEPLOY_MODE: online, on-premise или air-gapped"
  export JMAPS_MODE=$DEPLOY_MODE
  VERSION=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"$/\1/p' Cargo.toml)
  : "${DEPLOY_SIGN_KEY:=$DEPLOY_STATE_DIR/release.key}" "${DEPLOY_IMAGE_TAG:=$VERSION}"
  [[ $DEPLOY_IMAGE_TAG =~ ^[A-Za-z0-9_][A-Za-z0-9._-]*$ ]] || die "DEPLOY_IMAGE_TAG: недопустимое имя"
  PIDS=$DEPLOY_STATE_DIR/pids LOGS=$DEPLOY_STATE_DIR/logs DATA=$DEPLOY_STATE_DIR/data
  HUB=$DEPLOY_STATE_DIR/hub
  JMAPS=$ROOT/target/release/jmaps JMAPS_HUB=$ROOT/target/release/jmaps-hub
  if [[ -n $DEPLOY_JOBS ]]; then export CARGO_BUILD_JOBS=$DEPLOY_JOBS; fi
}

# -------------------------------------------------------------------- общее --
say() { printf '%s\n' "$*"; }
die() { printf 'Ошибка: %s\n' "$*" >&2; exit 1; }
usage_error() { printf '%s\n' "$*" >&2; exit 2; }
use_rust() {
  # shellcheck disable=SC1090
  if ! command -v cargo >/dev/null && [[ -f ~/.cargo/env ]]; then . ~/.cargo/env; fi
  command -v cargo >/dev/null || die "нет cargo: установите Rust через rustup"
}
use_node() {
  local want; want=$(<.nvmrc)
  if [[ $(node -v 2>/dev/null) != v$want.* ]]; then
    [[ -s ~/.nvm/nvm.sh ]] || die "нужен Node $want (nvm не найден)"
    set +u
    # shellcheck disable=SC1090
    . ~/.nvm/nvm.sh
    nvm use "$want" >/dev/null || die "нужен Node $want: nvm install $want"
    set -u
  fi
  command -v pnpm >/dev/null || die "нет pnpm: corepack enable pnpm"
}
component() {
  case ${1:-server} in
    server | web | hub) echo "${1:-server}" ;;
    *) usage_error "Неизвестный компонент: $1. Есть server, web и hub." ;;
  esac
}
port_of() { local v=DEPLOY_PORT_${1^^}; echo "${!v}"; }
url_of() {
  local host=$DEPLOY_BIND scheme=http
  if [[ $1 = hub && -n $DEPLOY_HUB_TLS_CERT ]]; then scheme=https; fi
  if [[ $host = 0.0.0.0 ]]; then host=127.0.0.1; fi
  echo "$scheme://$host:$(port_of "$1")"
}
# Только «жив ли свой процесс»: сертификат выписан на имя, а не на этот адрес.
alive() { curl -fsk -o /dev/null --max-time 2 "$1"; }
port_busy() { [[ -n $(ss -ltnH "sport = :$1" 2>/dev/null) ]]; }

# Файл хранит pid и время старта процесса: чужой процесс с тем же pid не тронем.
started_at() { awk '{sub(/^.*\) /, ""); print $20}' "/proc/$1/stat" 2>/dev/null || true; }
pid_of() {
  local pid start
  [[ -f $PIDS/$1 ]] || return 1
  read -r pid start <"$PIDS/$1" || return 1
  [[ -n $start && $(started_at "$pid") = "$start" ]] || return 1
  echo "$pid"
}
launch() { # имя команда...
  local name=$1 pid; shift
  mkdir -p "$PIDS" "$LOGS"
  # Отдельная сессия: Ctrl-C в терминале не остановит стенд.
  (umask 077; setsid nohup "$@" >"$LOGS/$name.log" 2>&1 </dev/null & echo $! >"$PIDS/$name")
  pid=$(<"$PIDS/$name")
  echo "$pid $(started_at "$pid")" >"$PIDS/$name"
}
stop_one() {
  local pid
  if ! pid=$(pid_of "$1"); then return 0; fi
  kill -TERM -- "-$pid" 2>/dev/null || kill "$pid" 2>/dev/null || true
  for _ in {1..75}; do [[ -d /proc/$pid ]] || break; sleep 0.2; done
  if [[ -d /proc/$pid ]]; then kill -KILL -- "-$pid" 2>/dev/null || true; fi
  rm -f -- "${PIDS:?}/${1:?}"
  say "$1 остановлен"
}

# ------------------------------------------------------------------ команды --
cmd_help() {
  cat <<'T'
Jafari Maps — ./deploy.sh <команда>

  doctor                  проверить окружение и порты
  up [компонент]          собрать и поднять (server по умолчанию)
  down [компонент]        остановить; данные остаются
  restart [компонент]
  status                  что работает и где
  logs [компонент]        хвост журнала
  build                   собрать сервер и Web
  test                    проверки проекта, как в CI
  data [list|fetch|import|build|verify]
                          данные карты региона DEPLOY_REGION; build — скачанное → карта
  moon [действие]         карта Луны, ставится рядом с земной и по желанию:
                            без действия — что установлено; get — скачать и собрать
                            (--tier small|standard|full), той же командой обновить;
                            install пакет.jmp — поставить готовую без интернета;
                            plan — сколько качать; fetch, import, build, check, layers,
                            export, add — как у jmaps moon (moon help)
  sources [действие]      источники открытых данных в Hub: list, check, add…
  hub <команда>...        Data Hub: sync, import, pack, pack-map, publish, run; hub --help
                          каталог — .deploy/hub, подпись — ключом DEPLOY_SIGN_KEY
  package <действие>      пакеты карты .jmp: keygen, trust, create, inspect, install
  bundle [--no-image] [--map пакет.jmp]...
                          собрать подписанную поставку для сервера без интернета
  reset [server|data|hub] [--yes]
                          server — учётные записи и места; data — собранные карты;
                          hub — данные, пакеты и репозиторий Data Hub
  server <действие> [--host user@сервер]
                          установка по ssh; без явного хоста (--host или DEPLOY_HOST) не работает
      install [версия] [--hub]   поставить собранную поставку (bundle); --hub — машина Data Hub
      update [версия]            обновить; не ответит — вернётся прежняя версия
      rollback [--restore-state] вернуть прежнюю версию, с ключом — и состояние до обновления
      status | logs | down       что работает, журнал, остановить службы
      backup                     копия состояния на самом сервере
  switch <ref> | -        сменить ветку или тег и поднять заново
  config                  действующие настройки

Компоненты: server — API и собранный Web; web — dev-сервер интерфейса с горячей заменой;
hub — раздача репозитория пакетов, который собрал Data Hub.
Настройки: deploy.env.example.
T
}
cmd_config() {
  local v x
  for v in "${VARS[@]}"; do
    x=${!v}
    if [[ $v = DEPLOY_GATEWAY && $x = *@* ]]; then x=${x%%://*}://…@${x##*@}; fi
    printf '%s=%s\n' "$v" "$x"
  done
}

cmd_doctor() {
  local bad=0 c p
  ok() { say "  ok   $1"; }
  no() { say "  НЕТ  $1 — $2"; bad=1; }
  if (use_rust) 2>/dev/null; then ok Rust; else no Rust "установите rustup"; fi
  if (use_node) 2>/dev/null; then ok "Node $(<.nvmrc) и pnpm"; else no "Node $(<.nvmrc) и pnpm" "nvm install $(<.nvmrc)"; fi
  for c in curl jq ss cc setsid; do if command -v "$c" >/dev/null; then ok "$c"; else no "$c" "не установлен"; fi; done
  for c in server web hub; do
    p=$(port_of "$c")
    if pid_of "$c" >/dev/null; then ok "порт $p ($c) — наш"
    elif port_busy "$p"; then no "порт $p ($c)" "занят: смените DEPLOY_PORT_${c^^}"
    else ok "порт $p ($c)"; fi
  done
  if [[ -f $DATA/datasets/$DEPLOY_REGION/current ]]; then ok "карта $DEPLOY_REGION"
  else no "карта $DEPLOY_REGION" "./deploy.sh data fetch (скажет, откуда взять файл), затем data build"; fi
  # По желанию: без неё Земля работает как обычно.
  if [[ -f $DATA/datasets/moon/current ]]; then ok "карта Луны $(<"$DATA/datasets/moon/current")"
  else say "  —    карты Луны нет (не обязательна): ./deploy.sh moon get"; fi
  return $bad
}

build_jmaps() { use_rust; cargo build --release --locked -p jmaps; }
build_hub() { use_rust; cargo build --release --locked -p datahub; }
build_sdk() { use_rust; use_node; pnpm install --frozen-lockfile; pnpm --filter @jafari/maps build; }
cmd_build() { build_jmaps; build_hub; build_sdk; pnpm --filter ./apps/web build; }

wait_url() { # имя адрес
  for _ in {1..120}; do
    if alive "$2"; then return; fi
    pid_of "$1" >/dev/null || { tail -20 "$LOGS/$1.log" >&2; die "$1 завершился при запуске"; }
    sleep 0.5
  done
  die "$1 не ответил за минуту: ./deploy.sh logs $1"
}
cmd_up() {
  local c; c=$(component "$@")
  if pid_of "$c" >/dev/null; then say "$c уже работает"; print_status || true; return; fi
  if port_busy "$(port_of "$c")"; then die "порт $(port_of "$c") занят другим процессом"; fi
  if [[ $c = web ]]; then
    use_node
    if [[ $DEPLOY_SKIP_BUILD != 1 ]]; then build_sdk; fi
    launch web env MAPS_API="$(url_of server)" pnpm --filter ./apps/web exec vite \
      --host "$DEPLOY_BIND" --port "$DEPLOY_PORT_WEB" --strictPort
    wait_url web "$(url_of web)/"
  elif [[ $c = hub ]]; then
    if [[ $DEPLOY_SKIP_BUILD != 1 ]]; then build_hub; fi
    [[ -x $JMAPS_HUB ]] || die "нет сборки: ./deploy.sh build"
    [[ -f $HUB/repo/catalog.json ]] ||
      die "репозитория ещё нет: ./deploy.sh hub sync, затем hub pack и hub publish (docs/INSTALL.md)"
    local open=()
    if [[ -n $DEPLOY_HUB_TLS_CERT$DEPLOY_HUB_TLS_KEY ]]; then
      if [[ -n $DEPLOY_HUB_TLS_CERT ]]; then open+=(--tls-cert "$DEPLOY_HUB_TLS_CERT"); fi
      if [[ -n $DEPLOY_HUB_TLS_KEY ]]; then open+=(--tls-key "$DEPLOY_HUB_TLS_KEY"); fi
    elif [[ $DEPLOY_BIND != 127.* ]]; then
      say "Внимание: репозиторий открыт на $DEPLOY_BIND без шифрования — задайте DEPLOY_HUB_TLS_CERT и DEPLOY_HUB_TLS_KEY"
      open=(--insecure)
    fi
    launch hub "$JMAPS_HUB" --dir "$HUB" serve --listen "$DEPLOY_BIND:$DEPLOY_PORT_HUB" "${open[@]}"
    wait_url hub "$(url_of hub)/healthz"
  else
    if [[ $DEPLOY_SKIP_BUILD != 1 ]]; then cmd_build; fi
    [[ -x $JMAPS && -f apps/web/dist/index.html ]] || die "нет сборки: ./deploy.sh build"
    [[ -f $DATA/datasets/$DEPLOY_REGION/current ]] ||
      say "Внимание: карта $DEPLOY_REGION не собрана — ./deploy.sh data fetch (скажет, откуда взять файл), затем data build"
    local args=(--listen "$DEPLOY_BIND:$DEPLOY_PORT_SERVER" --state-dir "$DATA/server"
      --web "$ROOT/apps/web/dist" --trusted-origin "$(url_of web)")
    if [[ $DEPLOY_PRIVATE = 1 ]]; then args+=(--private); fi
    if [[ $DEPLOY_MANAGE = 1 ]]; then args+=(--manage-data); fi
    if [[ -n $DEPLOY_INTERNAL_NET ]]; then args+=(--internal-net "$DEPLOY_INTERNAL_NET"); fi
    # Не аргументом: в адресе прокси бывает пароль, а аргументы видны всем.
    if [[ -n $DEPLOY_GATEWAY ]]; then export JMAPS_GATEWAY=$DEPLOY_GATEWAY; fi
    if [[ -n $DEPLOY_CONTACT ]]; then args+=(--contact "$DEPLOY_CONTACT"); fi
    if [[ -n $DEPLOY_UPDATES_URL ]]; then args+=(--updates-url "$DEPLOY_UPDATES_URL"); fi
    if [[ -n $DEPLOY_NANO_URL ]]; then args+=(--nano-url "$DEPLOY_NANO_URL"); fi
    if [[ -n $DEPLOY_VOICE_LISTEN_URL ]]; then args+=(--voice-listen-url "$DEPLOY_VOICE_LISTEN_URL"); fi
    if [[ -n $DEPLOY_VOICE_SPEAK_URL ]]; then args+=(--voice-speak-url "$DEPLOY_VOICE_SPEAK_URL"); fi
    if [[ -n $DEPLOY_NANO_MODEL ]]; then args+=(--nano-model "$DEPLOY_NANO_MODEL"); fi
    if [[ -n $DEPLOY_INTERNAL_CA ]]; then args+=(--internal-ca "$DEPLOY_INTERNAL_CA"); fi
    launch server "$JMAPS" --data "$DATA" serve "${args[@]}"
    wait_url server "$(url_of server)/readyz"
    # Одноразовый ключ первого входа сервер пишет только в свой журнал.
    grep -i -A2 'setup' "$LOGS/server.log" | head -4 || true
  fi
  print_status || true
}
cmd_down() {
  if [[ $# -gt 0 ]]; then local c; c=$(component "$1"); stop_one "$c"; else stop_one web; stop_one server; stop_one hub; fi
}
print_status() {
  local c path rc=0
  for c in server web hub; do
    case $c in server) path=/readyz ;; web) path=/ ;; hub) path=/healthz ;; esac
    if ! pid_of "$c" >/dev/null; then
      say "$c  остановлен"
      if [[ $c = server ]]; then rc=1; fi
    elif alive "$(url_of "$c")$path"; then say "$c  работает  $(url_of "$c")"
    else say "$c  не отвечает  $(url_of "$c")"; rc=1; fi
  done
  return $rc
}
cmd_status() {
  print_status || return 1
  curl -fs "$(url_of server)/api/v1/datasets" |
    jq -r '.[] | "карта  \(.id) \(.version)  \(.capabilities | join(", "))"'
}
cmd_logs() {
  local c; c=$(component "$@")
  [[ -f $LOGS/$c.log ]] || die "журнала $c нет"
  tail -n 100 -f "$LOGS/$c.log"
}
cmd_data() {
  local what=${1:-list}; shift || true
  case $what in list | fetch | import | build | verify) ;; *) usage_error "data: list, fetch, import, build или verify" ;; esac
  if [[ $DEPLOY_SKIP_BUILD != 1 || ! -x $JMAPS ]]; then build_jmaps; fi
  if [[ $what = list ]]; then "$JMAPS" --data "$DATA" list; else "$JMAPS" --data "$DATA" "$what" "$DEPLOY_REGION" "$@"; fi
}
cmd_moon() {
  local what=${1:-status} tier=small confirm=() named=() home=$DATA/datasets/moon
  if [[ $# -gt 0 ]]; then shift; fi
  if [[ $DEPLOY_SKIP_BUILD != 1 || ! -x $JMAPS ]]; then build_jmaps; fi
  case $what in
    status | check | layers | export | add)
      # Проверять можно и одни источники, остальному нужен собранный набор.
      [[ -f $home/current || ($what = check && -d $DATA/sources/moon) ]] || die "карта Луны не установлена. Поставить:
  ./deploy.sh moon get                  скачать открытые данные и собрать (moon plan — сколько качать)
  ./deploy.sh moon install пакет.jmp    готовый пакет, без интернета" ;;
  esac
  case $what in
    status) say "карта Луны $(<"$home/current")"; "$JMAPS" --data "$DATA" moon layers ;;
    get)
      while [[ $# -gt 0 ]]; do
        [[ -n ${2:-} ]] || usage_error "moon get [--tier small|standard|full] [--confirm-mb МБ] [--version имя]"
        case $1 in
          --tier) tier=$2 ;;
          --confirm-mb) confirm=(--confirm-mb "$2") ;;
          --version) named=(--version "$2") ;;
          *) usage_error "moon get: неизвестный ключ $1" ;;
        esac
        shift 2
      done
      # Согласие на большее даёт человек: без ключа программа назовёт размер и откажет.
      if [[ $tier = small && ${#confirm[@]} = 0 ]]; then confirm=(--confirm-mb 600); fi
      "$JMAPS" --data "$DATA" moon fetch --tier "$tier" "${confirm[@]}"
      "$JMAPS" --data "$DATA" moon build --tier "$tier" "${named[@]}"
      "$JMAPS" --data "$DATA" moon check
      say "Готово. Работающий сервер подхватит новую карту сам." ;;
    install)
      [[ $# = 1 ]] || usage_error "moon install пакет.jmp"
      [[ -f $1 ]] || die "нет файла $1"
      # До установки: чужой пакет не должен смениться как действующий.
      [[ $("$JMAPS" package inspect --json "$1" | jq -r .dataset) = moon ]] || die "$1 — не карта Луны; другие пакеты ставит ./deploy.sh package install"
      JMAPS_STATE=$DATA/server "$JMAPS" --data "$DATA" package install "$1" --activate
      say "Карта Луны $(<"$home/current"). Работающий сервер подхватит её сам." ;;
    plan | fetch | import | build | check | layers | export | add | help) "$JMAPS" --data "$DATA" moon "$what" "$@" ;;
    *) usage_error "moon: status, get, install, plan, fetch, import, build, check, layers, export или add" ;;
  esac
}
cmd_package() {
  if [[ $DEPLOY_SKIP_BUILD != 1 || ! -x $JMAPS ]]; then build_jmaps; fi
  JMAPS_STATE=$DATA/server "$JMAPS" --data "$DATA" package "$@"
}
cmd_hub() {
  local env=(JMAPS_DATA="$DATA")
  if [[ $DEPLOY_SKIP_BUILD != 1 || ! -x $JMAPS_HUB ]]; then build_hub; fi
  # Каталог закрытый: в нём ключи источников.
  (umask 077; mkdir -p "$HUB")
  # Ключ называем, только если он есть: иначе программа ответила бы про чужой файл.
  if [[ -f $DEPLOY_SIGN_KEY ]]; then env+=(JMAPS_PACKAGE_KEY="$DEPLOY_SIGN_KEY"); fi
  export JMAPS_GATEWAY=$DEPLOY_GATEWAY
  env+=(JMAPS_CONTACT="$DEPLOY_CONTACT" JMAPS_INTERNAL_NET="$DEPLOY_INTERNAL_NET"
    JMAPS_INTERNAL_CA="$DEPLOY_INTERNAL_CA")
  env "${env[@]}" "$JMAPS_HUB" --dir "$HUB" "$@"
}
cmd_sources() { cmd_hub sources "${@:-list}"; }

# ------------------------------------------------------------------ поставка --
IMAGE_CONTAINER='' BUNDLE_TMP=''
bundle_cleanup() {
  if [[ -n $IMAGE_CONTAINER ]]; then docker rm -f "$IMAGE_CONTAINER" >/dev/null 2>&1 || true; fi
  if [[ -n $BUNDLE_TMP ]]; then rm -rf -- "$BUNDLE_TMP"; fi
}
cmd_bundle() {
  local image=1 unsigned=0 maps=() m arch name file dir out debian=() tag=jafari-maps:$DEPLOY_IMAGE_TAG
  while [[ $# -gt 0 ]]; do
    case $1 in
      --no-image) image=0 ;;
      --unsigned) unsigned=1 ;;
      --map) [[ -f ${2:-} ]] || usage_error "--map: нужен файл пакета"; maps+=("$2"); shift ;;
      *) usage_error "bundle [--no-image] [--unsigned] [--map пакет.jmp]..." ;;
    esac
    shift
  done
  arch=$(uname -m)
  name=jafari-maps-$VERSION-linux-$arch
  file=$name.tar.gz
  if [[ $unsigned = 1 ]]; then file=$name.unsigned.tar.gz; fi
  out=$DEPLOY_STATE_DIR/bundles
  # Прежнюю могли уже отдать: её не заменяем.
  [[ ! -e $out/$name && ! -e $out/$file ]] || die "поставка $out/$name уже есть: уберите её"
  mkdir -p "$out"
  BUNDLE_TMP=$(mktemp -d "$out/.new-XXXXXX")
  trap bundle_cleanup EXIT
  dir=$BUNDLE_TMP/$name
  mkdir -p "$dir"/{bin,web,docs,licenses}
  # Время файлов — время коммита: одинаковое содержимое даёт одинаковый архив.
  SOURCE_DATE_EPOCH=$(git log -1 --format=%ct); export SOURCE_DATE_EPOCH

  if [[ $image = 1 ]]; then
    command -v docker >/dev/null || die "нет docker: поставка без образа — bundle --no-image"
    if [[ $DEPLOY_SKIP_BUILD != 1 ]]; then
      docker build -f deployments/docker/Dockerfile --build-arg "VERSION=$VERSION" \
        ${DEPLOY_JOBS:+--build-arg "CARGO_BUILD_JOBS=$DEPLOY_JOBS"} -t "$tag" .
    fi
    docker image inspect "$tag" >/dev/null 2>&1 || die "нет образа $tag"
    # Без них сервер не примет ни одного источника по https.
    [[ $(docker run --rm --network none --entrypoint cat "$tag" /etc/ssl/certs/ca-certificates.crt | grep -c 'BEGIN CERT') -ge 50 ]] ||
      die "в образе $tag нет корневых сертификатов"
    # Программа та же, что в образе: одна сборка, одна проверка.
    IMAGE_CONTAINER=$(docker create "$tag")
    docker cp -q "$IMAGE_CONTAINER:/usr/local/bin/jmaps" "$dir/bin/jmaps"
    docker cp -q "$IMAGE_CONTAINER:/usr/local/bin/jmaps-hub" "$dir/bin/jmaps-hub"
    docker cp -q "$IMAGE_CONTAINER:/usr/share/jafari-maps/web/." "$dir/web"
    docker rm "$IMAGE_CONTAINER" >/dev/null; IMAGE_CONTAINER=''
    debian=("$BUNDLE_TMP/debian")
    docker run --rm --network none --entrypoint dpkg-query "$tag" \
      -W -f '${Package}\t${Version}\t${Architecture}\n' >"${debian[0]}"
    mkdir "$dir/image"
    docker save "$tag" | gzip -n >"$dir/image/jafari-maps.tar.gz"
  else
    if [[ $DEPLOY_SKIP_BUILD != 1 ]]; then cmd_build; fi
    [[ -x $JMAPS && -x $JMAPS_HUB && -f apps/web/dist/index.html ]] || die "нет сборки: ./deploy.sh build"
    cp "$JMAPS" "$JMAPS_HUB" "$dir/bin"
    cp -R apps/web/dist/. "$dir/web"
  fi
  for m in jmaps jmaps-hub; do
    "$dir/bin/$m" --version | grep -qF " $VERSION" || die "$m не той версии, что исходники"
  done

  cp deployments/install.sh "$dir/install.sh"
  cp -R deployments/{systemd,kubernetes,monitoring} "$dir"
  mkdir "$dir/compose"
  cp deployments/docker/compose*.yml "$dir/compose"
  # На сервере образ загружают из поставки: ни сборки, ни обращений к реестру.
  sed -i -e '/^    build:$/,/^      dockerfile:/d' \
    -e 's/^\( *\)image: jafari-maps:.*/&\n\1pull_policy: never/' "$dir"/compose/compose{,.hub}.yml
  printf 'MAPS_VERSION=%s\n' "$DEPLOY_IMAGE_TAG" >"$dir/compose/.env"
  sed -i "s/^    newTag: .*/    newTag: \"$DEPLOY_IMAGE_TAG\"/" "$dir"/kubernetes/{server,install-map,hub}/kustomization.yaml
  cp README.md CHANGELOG.md docs/*.md docs/openapi.yaml "$dir/docs"
  cp LICENSE NOTICE packages/maps-sdk/Inter-OFL.txt "$dir/licenses"
  (use_rust; use_node; python3 deployments/sbom.py "$dir/licenses" "${debian[@]}")
  printf '%s\n' "$VERSION" >"$dir/VERSION"
  printf '%s\n' "$arch" >"$dir/ARCH"
  { git rev-parse HEAD; if [[ -n $(git status --porcelain) ]]; then echo "и незакоммиченные изменения"; fi; } >"$dir/COMMIT"
  if [[ ${#maps[@]} -gt 0 ]]; then mkdir "$dir/maps"; fi
  for m in "${maps[@]}"; do
    "$dir/bin/jmaps" package inspect "$m" >/dev/null || die "это не пакет карты: $m"
    cp "$m" "$dir/maps"
  done

  if [[ $unsigned = 1 ]]; then
    # Подпишут на другой машине: deployments/sign-bundle.sh. Каталог рядом не
    # оставляем, чтобы его не приняли за готовую поставку.
    tar -C "$BUNDLE_TMP" --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$SOURCE_DATE_EPOCH" \
      -cf - "$name" | gzip -n >"$BUNDLE_TMP/$file"
    mv "$BUNDLE_TMP/$file" "$out/$file"
    say "Поставка БЕЗ подписи: $out/$file"
    return
  fi
  if [[ ! -f $DEPLOY_SIGN_KEY ]]; then
    say "Ключа издателя нет, создаю: $DEPLOY_SIGN_KEY"
    "$dir/bin/jmaps" package keygen --name "jafari-maps-release" "$DEPLOY_SIGN_KEY"
  fi
  deployments/sign-bundle.sh "$dir" "$DEPLOY_SIGN_KEY"

  tar -C "$BUNDLE_TMP" --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$SOURCE_DATE_EPOCH" \
    -cf - "$name" | gzip -n >"$BUNDLE_TMP/$name.tar.gz"
  mv "$dir" "$out/$name"
  mv "$BUNDLE_TMP/$name.tar.gz" "$out/$name.tar.gz"
  say "Поставка: $out/$name.tar.gz ($(du -h "$out/$name.tar.gz" | cut -f1)), тот же каталог рядом"
  say "Отпечаток ключа издателя передайте на сервер другим путём:"
  "$out/$name/bin/jmaps" package trust --state-dir "$BUNDLE_TMP" "$DEPLOY_SIGN_KEY.pub"
}

# ------------------------------------------------------------- сервер по ssh --
SSH=() SUDO=() REMOTE_TMP='' LOCAL_TMP=''
# Аргументы доходят до той стороны такими, какие есть.
remote() { ssh "${SSH[@]}" -- "$DEPLOY_HOST" "$(printf '%q ' "$@")"; }
server_cleanup() {
  if [[ -n $LOCAL_TMP ]]; then rm -rf -- "$LOCAL_TMP"; fi
  if [[ -n $REMOTE_TMP ]]; then remote rm -rf -- "$REMOTE_TMP" </dev/null >/dev/null 2>&1 || true; fi
}
server_send() { # установка или обновление: версия, ключи install.sh...
  local version=${1#v} arch name archive sum rc=0 key=$DEPLOY_SIGN_KEY.pub; shift
  [[ $version =~ ^[0-9A-Za-z.+-]+$ ]] || usage_error "непонятная версия: $version"
  arch=$(remote uname -m)
  [[ $arch =~ ^[a-z0-9_]+$ ]] || die "непонятный ответ сервера: $arch"
  name=jafari-maps-$version-linux-$arch
  archive=$DEPLOY_STATE_DIR/bundles/$name.tar.gz
  [[ -f $archive ]] || die "нет поставки $archive: соберите её — ./deploy.sh bundle"
  [[ -f $key ]] || die "нет открытого ключа издателя $key"
  LOCAL_TMP=$(mktemp -d)
  trap server_cleanup EXIT
  say "Проверяю поставку $name"
  # Сумма — до распаковки: на сервере примут только тот файл, что проверен здесь.
  sum=$(sha256sum <"$archive") sum=${sum%% *}
  tar -C "$LOCAL_TMP" -xzf "$archive"
  # Своим сценарием: тот, что в архиве, до проверки — чужая программа.
  deployments/install.sh verify --bundle "$LOCAL_TMP/$name" --key "$key"
  rm -rf -- "${LOCAL_TMP:?}/$name"
  [[ $(sha256sum <"$archive") = "$sum  -" ]] || die "архив изменился во время проверки"

  REMOTE_TMP=$(remote mktemp -d /var/tmp/jafari-maps.XXXXXXXX)
  if [[ ! $REMOTE_TMP =~ ^/var/tmp/jafari-maps\.[A-Za-z0-9]+$ ]]; then
    REMOTE_TMP=''; die "сервер не создал временный каталог"
  fi
  say "Копирую на $DEPLOY_HOST ($(du -hL "$archive" | cut -f1))"
  # shellcheck disable=SC2016 # раскрывает та сторона
  remote sh -c 'umask 077; cat >"$1/bundle.tar.gz"' sh "$REMOTE_TMP" <"$archive" || die "копирование оборвалось"
  # shellcheck disable=SC2016
  remote sh -c 'cat >"$1/publisher.pub"' sh "$REMOTE_TMP" <"$key"
  if [[ ${1:-} = --publisher ]]; then set -- --key "$REMOTE_TMP/publisher.pub" "${@:2}"; fi
  # Дальше на сервере идёт install.sh из архива: он должен быть тем, что проверен здесь.
  # Обрыв связи не должен застать службу остановленной: вывод — в файл, сигналы — мимо.
  # shellcheck disable=SC2016
  remote bash -c '
    cd "$1" || exit 1
    [[ $(sha256sum <bundle.tar.gz) = "$2  -" ]] || { echo "Ошибка: архив повреждён в пути" >&2; exit 1; }
    tar -xzf bundle.tar.gz || exit 1
    name=$3; shift 3
    trap "" HUP PIPE INT
    "$@" >log 2>&1 </dev/null
    rc=$?
    cat log
    exit $rc' bash "$REMOTE_TMP" "$sum" "$name" \
    "${SUDO[@]}" bash "$REMOTE_TMP/$name/install.sh" install "$@" </dev/null || rc=$?
  if [[ $rc = 255 ]]; then
    local left=$REMOTE_TMP
    REMOTE_TMP=''
    die "связь прервалась, установка на сервере идёт сама. Проверьте: ./deploy.sh server status
Журнал и копия поставки остались там: $left"
  fi
  [[ $rc = 0 ]] || die "на $DEPLOY_HOST поставка не установлена"
}
cmd_server() {
  local action='' args=() restore=() hub=() installed current=/opt/jafari-maps/current
  while [[ $# -gt 0 ]]; do
    case $1 in
      --host) [[ -n ${2:-} ]] || usage_error "после --host нужен адрес"; DEPLOY_HOST=$2; shift ;;
      --hub) hub=(--hub) ;;
      --restore-state) restore=(--restore-state) ;;
      -*) usage_error "server: неизвестный ключ $1" ;;
      *) if [[ -z $action ]]; then action=$1; else args+=("$1"); fi ;;
    esac
    shift
  done
  case $action in
    install | update) [[ ${#args[@]} -le 1 ]] || usage_error "server $action [версия]" ;;
    rollback | status | logs | down | backup) [[ ${#args[@]} = 0 ]] || usage_error "server $action: лишнее: ${args[*]}" ;;
    *) usage_error "server install | update [версия] | rollback | status | logs | down | backup" ;;
  esac
  [[ ${#hub[@]} = 0 || $action = install ]] || usage_error "--hub указывают при установке"
  [[ ${#restore[@]} = 0 || $action = rollback ]] || usage_error "--restore-state — только для rollback"
  [[ -n $DEPLOY_HOST ]] || usage_error "server: не задан хост: --host user@сервер или DEPLOY_HOST"
  [[ $DEPLOY_HOST =~ ^[A-Za-z0-9_][A-Za-z0-9_.@:-]*$ ]] || usage_error "server: недопустимый хост: $DEPLOY_HOST"
  command -v ssh >/dev/null || die "нет ssh"
  # Без вопросов: ключ хоста и вход проверяют заранее, обычным ssh.
  SSH=(-T -o BatchMode=yes -o ConnectTimeout=15 -o ServerAliveInterval=15)
  if [[ -n $DEPLOY_SSH_CONFIG ]]; then SSH+=(-F "$DEPLOY_SSH_CONFIG"); fi

  local uid
  uid=$(remote id -u </dev/null) || die "нет входа на $DEPLOY_HOST: проверьте ssh $DEPLOY_HOST"
  if [[ $uid != 0 ]]; then
    SUDO=(sudo -n)
    remote sudo -n true </dev/null >/dev/null 2>&1 || die "на $DEPLOY_HOST нужен root или sudo без пароля"
  fi
  installed=0
  if remote test -x "$current/install.sh" </dev/null; then installed=1; fi
  if [[ $action != install && $installed = 0 ]]; then
    say "на $DEPLOY_HOST Jafari Maps не установлен"
    return 1
  fi
  case $action in
    install) server_send "${args[0]:-$VERSION}" --publisher "${hub[@]}" ;;
    # Ключ не передаём: сервер сверяет поставку с тем, которому поверил при установке.
    update) server_send "${args[0]:-$VERSION}" ;;
    logs) remote "${SUDO[@]}" journalctl -u 'jafari-maps*' -n 100 -f; return ;;
    down)
      remote "${SUDO[@]}" systemctl stop 'jafari-maps*' </dev/null
      say "остановлено; после перезагрузки сервера службы запустятся снова"
      return ;;
    *) remote "${SUDO[@]}" bash "$current/install.sh" "$action" "${restore[@]}" </dev/null; return ;;
  esac
  # Ответа уже дождался install.sh. У нового Data Hub расписание ещё стоит: нет ключа.
  remote "${SUDO[@]}" bash "$current/install.sh" status </dev/null || true
}
cmd_reset() {
  local what=server yes=0 a answer
  for a in "$@"; do
    case $a in --yes) yes=1 ;; server | data | hub) what=$a ;; *) usage_error "reset [server|data|hub] [--yes]" ;; esac
  done
  if [[ $what = data ]]; then say "Будут удалены собранные карты: $DATA/datasets (скачанные источники останутся)."
  elif [[ $what = hub ]]; then say "Будут удалены данные источников, их ключи, пакеты и репозиторий: $HUB"
  else say "Будут удалены учётные записи, ключи, места и слои: $DATA/server"; fi
  if [[ $yes = 0 ]]; then
    [[ -t 0 ]] || usage_error "Нужно подтверждение: добавьте --yes"
    read -rp "Продолжить? [y/N] " answer
    [[ $answer = [yYдД]* ]] || { say Отменено; return; }
  fi
  if [[ $what = hub ]]; then stop_one hub; rm -rf -- "${HUB:?}"; say Готово; return; fi
  stop_one server
  if [[ $what = data ]]; then rm -rf -- "${DATA:?}/datasets"; else rm -rf -- "${DATA:?}/server"; fi
  say Готово
}
cmd_switch() {
  local ref=${1:-} file=$DEPLOY_STATE_DIR/state now
  [[ -n $ref ]] || usage_error "switch <ветка|тег> или switch -"
  [[ -z $(git status --porcelain) ]] || die "есть незакоммиченные изменения"
  if [[ $ref = - ]]; then [[ -s $file ]] || die "предыдущей версии нет"; ref=$(<"$file"); fi
  git rev-parse --verify --quiet "$ref^{commit}" >/dev/null || die "нет такой ветки или тега: $ref"
  now=$(git symbolic-ref --short -q HEAD || git describe --tags --exact-match 2>/dev/null || git rev-parse HEAD)
  cmd_down
  if git show-ref --verify --quiet "refs/heads/$ref"; then git switch "$ref"; else git switch --detach "$ref"; fi
  mkdir -p "$DEPLOY_STATE_DIR"; echo "$now" >"$file"
  exec "$ROOT/deploy.sh" up
}
cmd_test() {
  use_rust; use_node
  cargo fmt --all --check
  cargo clippy --locked --workspace --all-targets -- -D warnings
  cargo test --locked --workspace
  build_sdk
  pnpm -r --if-present typecheck
  pnpm -r --if-present test
  cmd_sources check
  if command -v cargo-deny >/dev/null; then cargo deny --locked check; else say "cargo-deny не установлен — проверка пропущена"; fi
  deployments/release-check.sh
  if command -v shellcheck >/dev/null; then shellcheck deploy.sh deployments/*.sh; else say "shellcheck не установлен — проверка пропущена"; fi
}

load_settings
command=${1:-help}; shift || true
case $command in
  help | -h | --help) cmd_help ;;
  doctor | up | down | status | logs | build | test | data | moon | package | hub | sources | bundle | server | reset | switch | config) "cmd_$command" "$@" ;;
  restart) c=$(component "$@"); cmd_down "$c"; cmd_up "$c" ;;
  seed | unseed) usage_error "$command: демо-данных у Maps нет — карта строится из настоящих данных OSM." ;;
  *) cmd_help >&2; exit 2 ;;
esac
