#!/usr/bin/env bash
# Writes latest.json, which tells installed copies of Ink about a release.
# Usage: INK_UPDATE_KEY="$(cat key.pem)" latest.sh VERSION INSTALLER > latest.json
set -euo pipefail

version="$1"
installer="$2"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

sha256="$(sha256sum < "$installer" | cut -d ' ' -f 1)"
size="$(wc -c < "$installer" | tr -d ' ')"
printf '{"version":"%s","size":%s,"sha256":"%s"}' "$version" "$size" "$sha256" > "$work/signed"
(umask 077 && printf '%s\n' "$INK_UPDATE_KEY" > "$work/key.pem")
openssl pkeyutl -sign -rawin -inkey "$work/key.pem" -in "$work/signed" -out "$work/signature"
jq -n --rawfile signed "$work/signed" --arg signature "$(openssl base64 -A -in "$work/signature")" \
  '{$signed, $signature}'
