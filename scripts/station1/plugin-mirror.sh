#!/bin/sh
# Зеркало Rust-плагинов для разработки: раздаёт build/release/plugin-*-android-arm64.zip по HTTP в LAN
# в том виде, в каком их ждёт ядро: index.json и по папке на плагин.
# Ядро для станции собрать с JARVIS_PLUGIN_ASSETS=http://<этот-хост>:<порт> (локальная сборка, в PR не идёт).
# Использование: MIRROR_HOST=<LAN-адрес> scripts/station1/plugin-mirror.sh   (остановить: Ctrl-C)
set -eu
cd "$(dirname "$0")/../.."
HOST="${MIRROR_HOST:?задайте MIRROR_HOST (LAN-адрес этого компьютера)}"; PORT="${MIRROR_PORT:-8099}"
DIR=$(mktemp -d); trap 'rm -rf "$DIR"' EXIT
cp build/release/plugin-*-android-arm64.zip "$DIR"/
python3 -I scripts/station1/plugin-index.py "$DIR"
for z in "$DIR"/plugin-*-android-arm64.zip; do
  id=$(basename "$z" -android-arm64.zip); id=${id#plugin-}
  mkdir "$DIR/$id"
  mv "$z" "$DIR/$id/jarvis-plugin-android-arm64.zip"
  (cd "$DIR/$id" && shasum -a 256 jarvis-plugin-android-arm64.zip > SHA256SUMS)
done
echo "раздаю на http://$HOST:$PORT"
python3 -m http.server "$PORT" --bind "$HOST" --directory "$DIR"
