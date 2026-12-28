#!/usr/bin/env bash
# Одна версия во всех файлах, где она записана; вызывают CI и выпуск.
#   release-check.sh           версии совпадают между собой
#   release-check.sh v1.0.0    …и с меткой, а в CHANGELOG.md у версии стоит дата
set -euo pipefail
cd "$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")/.."
bad=0
no() { printf 'НЕ ТАК: %s\n' "$*" >&2; bad=1; }
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"$/\1/p' Cargo.toml)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || no "версия в Cargo.toml: «$version»"

# файл, выражение sed, которое печатает все версии в нём
same() {
  local found
  found=$(sed -nE "$2" "$1" | sort -u)
  [[ $found = "$version" ]] || no "$1: ${found:-версии нет}, а в Cargo.toml $version"
}
for f in package.json apps/web/package.json packages/*/package.json; do
  same "$f" 's/^  "version": "(.*)",$/\1/p'
done
same docs/openapi.yaml 's/^  version: (.*)$/\1/p'
same docs/API.md 's/.*"version": "([0-9]+\.[0-9]+\.[0-9]+)".*/\1/p'
same README.md 's/^Версия ([0-9.]+), .*/\1/p'
same deployments/docker/Dockerfile 's/.*(ARG VERSION=|jafari-maps:)([0-9.]+).*/\2/p'
for f in deployments/docker/compose{,.hub}.yml; do
  same "$f" 's/.*MAPS_VERSION:-([0-9.]+)\}.*/\1/p'
done
for f in deployments/kubernetes/*/kustomization.yaml; do
  if grep -q newTag "$f"; then same "$f" 's/^ *newTag: "?([^"]*)"?$/\1/p'; fi
done
same docs/INSTALL.md 's/.*jafari-maps:([0-9]+\.[0-9]+\.[0-9]+).*/\1/p'

if [[ $# -gt 0 ]]; then
  [[ $1 = "v$version" ]] || no "метка $1, а версия $version"
  grep -qE "^## ${version//./\\.} — [0-9]{4}-[0-9]{2}-[0-9]{2}$|^## ${version//./\\.} — [0-9]{2}\.[0-9]{2}\.[0-9]{4}$" CHANGELOG.md ||
    no "CHANGELOG.md: нет строки «## $version — дата»"
fi
[[ $bad = 0 ]] || exit 1
echo "версия $version везде одна"
