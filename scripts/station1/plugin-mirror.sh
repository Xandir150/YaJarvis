#!/bin/sh
# Зеркало Rust-плагинов для разработки: раздаёт build/release/plugin-*-android-arm64.zip + SHA256SUMS по HTTP в LAN.
# Ядро для станции собрать с JARVIS_PLUGIN_ASSETS=http://<этот-хост>:<порт> (локальная сборка, в PR не идёт).
# Использование: MIRROR_HOST=192.168.x.y scripts/station1/plugin-mirror.sh   (остановить: Ctrl-C)
set -eu
cd "$(dirname "$0")/../.."
HOST="${MIRROR_HOST:?задайте MIRROR_HOST (LAN-адрес этого компьютера)}"; PORT="${MIRROR_PORT:-8099}"
DIR=$(mktemp -d); trap 'rm -rf "$DIR"' EXIT
cp build/release/plugin-*-android-arm64.zip "$DIR"/
(cd "$DIR" && shasum -a 256 plugin-*-android-arm64.zip > SHA256SUMS)
echo "раздаю $(ls "$DIR" | wc -l) файлов на http://$HOST:$PORT"
exec python3 -m http.server "$PORT" --bind "$HOST" --directory "$DIR"
