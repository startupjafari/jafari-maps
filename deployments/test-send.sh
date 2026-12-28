#!/usr/bin/env bash
# Проверка ./deploy.sh server install без сервера: ssh здесь подставной. Из
# архива до проверки подписи не должно запускаться ничего. Вызывает CI.
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")/.."
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
fail() { printf 'ПРОВАЛ: %s\n' "$*" >&2; exit 1; }

version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"$/\1/p' Cargo.toml)
name=jafari-maps-$version-linux-x86_64
state=$work/state
mkdir -p "$state/bundles" "$work/bin" "$work/remote" "$work/new/$name/bin"

make_key() { # файл — как у jmaps package keygen
  openssl genpkey -algorithm ed25519 -outform DER | base64 -w0 >"$1"
  printf 'test %s\n' "$(base64 -d <"$1" | openssl pkey -inform DER -pubout -outform DER | tail -c 32 | base64)" >"$1.pub"
}
make_key "$state/release.key"
make_key "$work/stranger.key"

# «Сервер»: команды исполняются здесь же, а каждая записывается.
cat >"$work/bin/ssh" <<'T'
#!/usr/bin/env bash
while [[ $1 != -- ]]; do shift; done
printf '%s\n' "$3" >>"$WORK/asked"
case $3 in
  uname*) echo x86_64 ;;
  id*) echo 0 ;;
  *) exec bash -c "$3" ;;
esac
T
chmod +x "$work/bin/ssh"

pack() { # ключ: поставка, сценарий которой оставляет след
  rm -rf "${work:?}/new/$name" "$work/ran" "$work/asked"
  mkdir -p "$work/new/$name/bin"
  # shellcheck disable=SC2016 # раскрывает сценарий
  printf '#!/bin/sh\necho "$1" >>"%s"\n' "$work/ran" >"$work/new/$name/install.sh"
  cp "$work/new/$name/install.sh" "$work/new/$name/bin/jmaps"
  deployments/sign-bundle.sh "$work/new/$name" "$1" >/dev/null
}
send() {
  tar -C "$work/new" -czf "$state/bundles/$name.tar.gz" "$name"
  WORK=$work PATH=$work/bin:$PATH DEPLOY_STATE_DIR=$state DEPLOY_SIGN_KEY=$state/release.key \
    DEPLOY_SSH_CONFIG='' ./deploy.sh server install --host user@test.invalid 2>&1
}
refuses() { # что в сообщении
  local out
  if out=$(send); then fail "отправлена негодная поставка: $1"; fi
  [[ $out = *"$1"* ]] || fail "другой отказ: $out"
  [[ ! -e $work/ran ]] || fail "сценарий из непроверенного архива запущен ($1)"
  if grep -qv -e '^id ' -e '^test -x ' -e '^uname ' "$work/asked"; then fail "на сервер ушло лишнее ($1): $(cat "$work/asked")"; fi
}

pack "$work/stranger.key"
refuses "подпись не сходится"
pack "$state/release.key"
echo "# x" >>"$work/new/$name/install.sh"
refuses "поставка повреждена"
pack "$state/release.key"
echo x >"$work/new/$name/more"
refuses "которых нет в списке"
pack "$state/release.key"
rm "$work/new/$name/SHA256SUMS.sig"
refuses "нет SHA256SUMS.sig"
pack "$state/release.key"
out=$(send) || fail "верная поставка не отправлена: $out"
[[ $(cat "$work/ran") = install ]] || fail "установка не та: $(cat "$work/ran")"
echo "Отправка поставки: всё проверено"
