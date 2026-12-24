#!/usr/bin/env bash
# Подпись готовой поставки; вызывают ./deploy.sh bundle и release.yml.
#   sign-bundle.sh <каталог поставки> <ключ издателя>
# Рядом с ключом лежит <ключ>.pub. Из поставки здесь ничего не запускается, и
# кроме openssl ничего не нужно: программа, собранная из чужого кода, ключа не видит.
set -euo pipefail
die() { printf 'Ошибка: %s\n' "$*" >&2; exit 1; }
[[ $# = 2 ]] || die "sign-bundle.sh <каталог поставки> <ключ издателя>"
bundle=$1 key=$2
[[ -d $bundle && ! -L $bundle ]] || die "нет каталога поставки $bundle"
[[ -f $key && -f $key.pub ]] || die "нет ключа $key или $key.pub"
command -v openssl >/dev/null || die "нужен openssl 3"
[[ ! -e $bundle/SHA256SUMS && ! -e $bundle/SHA256SUMS.sig ]] || die "поставка уже подписана"
odd=$(find "$bundle" -mindepth 1 ! -type d ! -type f)
[[ -z $odd ]] || die "в поставке не обычные файлы: $odd"

tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
chmod 0700 "$tmp"
cp "$key.pub" "$bundle/release.pub"
chmod -R u=rwX,go=rX "$bundle"
chmod 0755 "$bundle/install.sh" "$bundle"/bin/*
(cd "$bundle" && find . -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum) >"$tmp/sums"

# В файле — PKCS#8 второй версии с открытым ключом, которого openssl 3.0 не
# читает. Закрытый — 32 байта после шестнадцати постоянных (RFC 8410, RFC 5958).
(umask 077; base64 -d <"$key" >"$tmp/key" 2>/dev/null) || die "это не ключ издателя: $key"
start=$(head -c 16 "$tmp/key" | od -An -v -tx1 | tr -d ' \n')
[[ $start = 3051020101300506032b657004220420 || $start = 302e020100300506032b657004220420 ]] ||
  die "это не ключ издателя: $key"
(umask 077
  { printf '\x30\x2e\x02\x01\x00\x30\x05\x06\x03\x2b\x65\x70\x04\x22\x04\x20'
    head -c 48 "$tmp/key" | tail -c 32; } >"$tmp/der"
  openssl pkey -inform DER -in "$tmp/der" -out "$tmp/pem")
openssl pkeyutl -sign -inkey "$tmp/pem" -rawin -in "$tmp/sums" -out "$tmp/sig"

install -m 0644 "$tmp/sums" "$bundle/SHA256SUMS"
install -m 0644 "$tmp/sig" "$bundle/SHA256SUMS.sig"
# Своим сценарием и открытым ключом: другой закрытый здесь не пройдёт.
"$(dirname "$(readlink -f "$0")")/install.sh" verify --bundle "$bundle" --key "$key.pub"
