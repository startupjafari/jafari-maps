#!/usr/bin/env bash
# Единая точка входа Jafari Maps: сборка, запуск, данные, проверки.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
ROOT=$PWD

# ---------------------------------------------------------------- настройки --
VARS=(DEPLOY_STATE_DIR DEPLOY_BIND DEPLOY_PORT_SERVER DEPLOY_PORT_WEB
  DEPLOY_REGION DEPLOY_PRIVATE DEPLOY_SKIP_BUILD DEPLOY_JOBS)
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
  : "${DEPLOY_PRIVATE:=0}" "${DEPLOY_SKIP_BUILD:=0}" "${DEPLOY_JOBS:=}"
  [[ $DEPLOY_STATE_DIR = /* ]] || DEPLOY_STATE_DIR=$ROOT/$DEPLOY_STATE_DIR
  [[ $DEPLOY_STATE_DIR =~ ^/[^/]+/[^/]+ ]] || die "DEPLOY_STATE_DIR слишком близко к корню: $DEPLOY_STATE_DIR"
  [[ $DEPLOY_REGION =~ ^[a-z][a-z0-9-]*$ ]] || die "DEPLOY_REGION: недопустимое имя"
  PIDS=$DEPLOY_STATE_DIR/pids LOGS=$DEPLOY_STATE_DIR/logs DATA=$DEPLOY_STATE_DIR/data
  JMAPS=$ROOT/target/release/jmaps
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
    server | web) echo "${1:-server}" ;;
    *) usage_error "Неизвестный компонент: $1. Есть server и web." ;;
  esac
}
port_of() { if [[ $1 = server ]]; then echo "$DEPLOY_PORT_SERVER"; else echo "$DEPLOY_PORT_WEB"; fi; }
url_of() {
  local host=$DEPLOY_BIND
  if [[ $host = 0.0.0.0 ]]; then host=127.0.0.1; fi
  echo "http://$host:$(port_of "$1")"
}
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
  data [list|fetch|build|verify]
                          данные карты региона DEPLOY_REGION; build — скачанное → карта
  reset [server|data] [--yes]
                          server — учётные записи и места; data — собранные карты
  switch <ref> | -        сменить ветку или тег и поднять заново
  config                  действующие настройки

Компоненты: server — API и собранный Web; web — dev-сервер интерфейса с горячей заменой.
Настройки: deploy.env.example.
T
}
cmd_config() { local v; for v in "${VARS[@]}"; do printf '%s=%s\n' "$v" "${!v}"; done; }

cmd_doctor() {
  local bad=0 c p
  ok() { say "  ok   $1"; }
  no() { say "  НЕТ  $1 — $2"; bad=1; }
  if (use_rust) 2>/dev/null; then ok Rust; else no Rust "установите rustup"; fi
  if (use_node) 2>/dev/null; then ok "Node $(<.nvmrc) и pnpm"; else no "Node $(<.nvmrc) и pnpm" "nvm install $(<.nvmrc)"; fi
  for c in curl jq ss cc setsid; do if command -v "$c" >/dev/null; then ok "$c"; else no "$c" "не установлен"; fi; done
  for c in server web; do
    p=$(port_of "$c")
    if pid_of "$c" >/dev/null; then ok "порт $p ($c) — наш"
    elif port_busy "$p"; then no "порт $p ($c)" "занят: смените DEPLOY_PORT_${c^^}"
    else ok "порт $p ($c)"; fi
  done
  if [[ -f $DATA/datasets/$DEPLOY_REGION/current ]]; then ok "карта $DEPLOY_REGION"
  else no "карта $DEPLOY_REGION" "./deploy.sh data fetch, затем ./deploy.sh data build"; fi
  return $bad
}

build_jmaps() { use_rust; cargo build --release --locked -p jmaps; }
build_sdk() { use_rust; use_node; pnpm install --frozen-lockfile; pnpm --filter @jafari/maps build; }
cmd_build() { build_jmaps; build_sdk; pnpm --filter ./apps/web build; }

wait_url() { # имя адрес
  for _ in {1..120}; do
    if curl -fs -o /dev/null --max-time 2 "$2"; then return; fi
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
  else
    if [[ $DEPLOY_SKIP_BUILD != 1 ]]; then cmd_build; fi
    [[ -x $JMAPS && -f apps/web/dist/index.html ]] || die "нет сборки: ./deploy.sh build"
    [[ -f $DATA/datasets/$DEPLOY_REGION/current ]] ||
      say "Внимание: карта $DEPLOY_REGION не собрана — ./deploy.sh data fetch, затем data build"
    local args=(--listen "$DEPLOY_BIND:$DEPLOY_PORT_SERVER" --state-dir "$DATA/server"
      --web "$ROOT/apps/web/dist" --trusted-origin "$(url_of web)")
    if [[ $DEPLOY_PRIVATE = 1 ]]; then args+=(--private); fi
    launch server "$JMAPS" --data "$DATA" serve "${args[@]}"
    wait_url server "$(url_of server)/readyz"
    # Одноразовый ключ первого входа сервер пишет только в свой журнал.
    grep -i -A2 'setup' "$LOGS/server.log" | head -4 || true
  fi
  print_status || true
}
cmd_down() {
  if [[ $# -gt 0 ]]; then local c; c=$(component "$1"); stop_one "$c"; else stop_one web; stop_one server; fi
}
print_status() {
  local c path rc=0
  for c in server web; do
    path=/; if [[ $c = server ]]; then path=/readyz; fi
    if ! pid_of "$c" >/dev/null; then
      say "$c  остановлен"
      if [[ $c = server ]]; then rc=1; fi
    elif curl -fs -o /dev/null --max-time 2 "$(url_of "$c")$path"; then say "$c  работает  $(url_of "$c")"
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
  case $what in list | fetch | build | verify) ;; *) usage_error "data: list, fetch, build или verify" ;; esac
  if [[ $DEPLOY_SKIP_BUILD != 1 || ! -x $JMAPS ]]; then build_jmaps; fi
  if [[ $what = list ]]; then "$JMAPS" --data "$DATA" list; else "$JMAPS" --data "$DATA" "$what" "$DEPLOY_REGION" "$@"; fi
}
cmd_reset() {
  local what=server yes=0 a answer
  for a in "$@"; do
    case $a in --yes) yes=1 ;; server | data) what=$a ;; *) usage_error "reset [server|data] [--yes]" ;; esac
  done
  if [[ $what = data ]]; then say "Будут удалены собранные карты: $DATA/datasets (скачанные источники останутся)."
  else say "Будут удалены учётные записи, ключи, места и слои: $DATA/server"; fi
  if [[ $yes = 0 ]]; then
    [[ -t 0 ]] || usage_error "Нужно подтверждение: добавьте --yes"
    read -rp "Продолжить? [y/N] " answer
    [[ $answer = [yYдД]* ]] || { say Отменено; return; }
  fi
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
  if command -v shellcheck >/dev/null; then shellcheck deploy.sh; else say "shellcheck не установлен — проверка пропущена"; fi
}

load_settings
command=${1:-help}; shift || true
case $command in
  help | -h | --help) cmd_help ;;
  doctor | up | down | status | logs | build | test | data | reset | switch | config) "cmd_$command" "$@" ;;
  restart) c=$(component "$@"); cmd_down "$c"; cmd_up "$c" ;;
  seed | unseed) usage_error "$command: демо-данных у Maps нет — карта строится из настоящих данных OSM." ;;
  server) usage_error "server: установка на удалённый сервер ещё не сделана, см. docs/ROADMAP.md." ;;
  *) cmd_help >&2; exit 2 ;;
esac
