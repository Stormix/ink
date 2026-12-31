#!/usr/bin/env bash
# Writes the signed list that tells installed copies of Ink about a release: latest.json, or
# latest-windows.json without MAC_ZIP.
# Usage: INK_UPDATE_KEY="$(cat key.pem)" latest.sh VERSION WINDOWS_EXE [MAC_ZIP] > latest.json
set -euo pipefail

version="$1"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

asset() {
  local sha256 size
  sha256="$(sha256sum < "$1" | cut -d ' ' -f 1)"
  size="$(wc -c < "$1" | tr -d ' ')"
  printf '"size":%s,"sha256":"%s"' "$size" "$sha256"
}

# Existing Windows releases read their installer fields at the top level.
windows="$(asset "$2")"
mac=
if [[ -n "${3:-}" ]]; then mac=",\"macos_arm64\":{$(asset "$3")}"; fi
printf '{"version":"%s",%s%s}' "$version" "$windows" "$mac" > "$work/signed"
(umask 077 && printf '%s\n' "$INK_UPDATE_KEY" > "$work/key.pem")
openssl pkeyutl -sign -rawin -inkey "$work/key.pem" -in "$work/signed" -out "$work/signature"
jq -n --rawfile signed "$work/signed" --arg signature "$(openssl base64 -A -in "$work/signature")" \
  '{$signed, $signature}'
