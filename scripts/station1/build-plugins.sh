#!/bin/sh
# Пакеты Rust-плагинов для Станции 1: build/release/plugin-<id>-android-arm64.zip (plugin.json + plugin).
# Апстрим выпускает плагины из отдельных репозиториев и без android-arm64, поэтому собираем из модулей здесь
# (jarvis/station-plugins). Та же защита, что у ядра (guard.sh).
# Использование: scripts/station1/build-plugins.sh [id…]   (без аргументов — все: homeassistant vpn)
set -eu
cd "$(dirname "$0")/../.."
. scripts/station1/guard.sh
guard_check
. scripts/station1/env-android.sh
[ $# -gt 0 ] || set -- homeassistant vpn
OUT="$PWD/build/release"; mkdir -p "$OUT"
TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/jarvis/target}"
for id in "$@"; do
  # манифест: из plugins/<id>, а если плагина там нет — из jarvis/station-plugins/manifests
  manifest="$PWD/plugins/$id/plugin.json"
  [ -f "$manifest" ] || manifest="$PWD/jarvis/station-plugins/manifests/$id.json"
  [ -f "$manifest" ] || { echo "плагин $id здесь не собирается (нет манифеста)"; exit 1; }
  rm -f "$OUT/plugin-$id-android-arm64.zip" "$OUT/plugin-$id.BUILD_COMMIT"
  grep -q "^$id = " jarvis/station-plugins/Cargo.toml || { echo "плагин $id здесь не собирается"; exit 1; }
  (cd jarvis && nice -n 15 cargo build --locked --release --target aarch64-linux-android -p jarvis-station-plugins --features "$id")
  stage=$(mktemp -d)
  cp "$TARGET_DIR/aarch64-linux-android/release/jarvis-station-plugin" "$stage/plugin"
  # "arch" ядро сверяет при установке
  sed '1s/{/{"arch": "android-arm64",/' "$manifest" > "$stage/plugin.json"
  (cd "$stage" && zip -q "$OUT/plugin-$id-android-arm64.zip" plugin.json plugin)
  rm -rf "$stage"
  printf '%s forced=%s\n' "$GUARD_COMMIT" "$GUARD_FORCED" > "$OUT/plugin-$id.BUILD_COMMIT"
  echo "собран: $OUT/plugin-$id-android-arm64.zip"
done
