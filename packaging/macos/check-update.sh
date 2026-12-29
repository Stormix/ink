#!/usr/bin/env bash
# Run the packaged supervisor without needing a display on the build machine.
set -euo pipefail

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
export HOME="$(cd "$work" && pwd -P)"
export RUNE_DIRS_ROOT="$HOME/rune" INK_DATA_DIR="$HOME/library"
digest="$(shasum -a 256 "$1" | cut -d ' ' -f 1)"

for result in rollback install; do
  stage="$HOME/Applications/.ink-update-$(uuidgen)"
  live="$HOME/Applications/Ink.app"
  mkdir -p "$stage"
  ditto -x -k "$1" "$stage"
  codesign --verify --deep --strict "$stage/Ink.app"
  bin="$stage/Ink.app/Contents/MacOS"

  if [[ "$result" == rollback ]]; then
    mkdir -p "$live/Contents/MacOS"
    cp "$stage/Ink.app/Contents/Info.plist" "$live/Contents/"
    plutil -replace CFBundleShortVersionString -string 0.0.0 "$live/Contents/Info.plist"
    printf '#!/bin/sh\nexit 0\n' > "$live/Contents/MacOS/ink"
    chmod +x "$live/Contents/MacOS/ink"
  fi

  # Stand in for the editor's two Rune signals. A process that enters main
  # but exits before drawing its first frame must restore the previous app.
  mv "$bin/ink" "$bin/supervisor"
  cat > "$bin/ink" <<'SH'
#!/bin/bash
set -eu
touch "$RUNE_DIRS_ROOT/started"
printf M >&"$RUNE_UPDATE_READY_FD"
if [[ -f "$RUNE_DIRS_ROOT/succeed" ]]; then
  printf R >&"$RUNE_UPDATE_READY_FD"
fi
SH
  chmod +x "$bin/ink"
  mkdir -p "$RUNE_DIRS_ROOT"
  if [[ "$result" == install ]]; then touch "$RUNE_DIRS_ROOT/succeed"; fi
  status=0
  "$bin/supervisor" --apply-ink-update 0 "$digest" || status=$?
  test -f "$RUNE_DIRS_ROOT/started"
  rm "$RUNE_DIRS_ROOT/started"
  version="$(plutil -extract CFBundleShortVersionString raw "$live/Contents/Info.plist")"
  if [[ "$result" == rollback ]]; then
    test "$status" = 1
    test "$version" = 0.0.0
  else
    test "$status" = 0
    test "$version" = "$INK_VERSION"
    test -x "$live/Contents/MacOS/ink-image-worker"
    test ! -e "$stage"
  fi
done
