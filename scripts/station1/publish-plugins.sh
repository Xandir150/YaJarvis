#!/bin/sh
# Собрать ядро и Rust-плагины для Станции 1 и выложить пакеты плагинов в релиз форка (постоянный тег).
# Ядро собирается с JARVIS_PLUGIN_ASSETS=<адрес релиза>, поэтому каталог в панели ставит плагины оттуда, без зеркала на Mac.
# Имя тега НЕ должно подходить под v[0-9]* (иначе на форке запустится release.yml и соберёт полный публичный релиз).
# В бинарники не попадают локальные пути сборки (домашний каталог): они переписываются --remap-path-prefix.
# Использование: FORK_REPO=<владелец>/YaJarvis scripts/station1/publish-plugins.sh [--no-upload]
# После: scripts/station1/push-core.sh (ядро с новым адресом) — один раз; дальше при пересборке плагинов достаточно выкладки.
set -eu
cd "$(dirname "$0")/../.."
: "${FORK_REPO:?задайте FORK_REPO (например <владелец>/YaJarvis)}"
TAG="${PLUGIN_TAG:-station1-android-plugins}"
case "$TAG" in v[0-9]*) echo "тег $TAG запустит release.yml на форке, выберите другое имя"; exit 1;; esac
. scripts/station1/env-android.sh
ROOT=$(pwd)
VERSION="${VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' jarvis/Cargo.toml | head -n1)-android}"
export VERSION STATION_ARCHES=android-arm64 STATION_CORE_ONLY=0
export JARVIS_PLUGIN_ASSETS="https://github.com/$FORK_REPO/releases/download/$TAG"
# RUSTFLAGS из окружения заменяет rustflags из jarvis/.cargo/config.toml, поэтому флаг упаковки релокаций повторён здесь.
export RUSTFLAGS="-C link-arg=-Wl,--pack-dyn-relocs=android --remap-path-prefix=$HOME=/home --remap-path-prefix=$HOME/.cargo=/cargo --remap-path-prefix=$HOME/.rustup=/rustup --remap-path-prefix=$ROOT=/src"
export CFLAGS_aarch64_linux_android="-ffile-prefix-map=$HOME=/home" CXXFLAGS_aarch64_linux_android="-ffile-prefix-map=$HOME=/home"
nice -n 15 sh build.sh

OUT="$ROOT/build/release"
STAGE=$(mktemp -d); trap 'rm -rf "$STAGE"' EXIT
cp "$OUT"/plugin-*-android-arm64.zip "$STAGE"/
(cd "$STAGE" && shasum -a 256 plugin-*-android-arm64.zip > SHA256SUMS)

# Проверка: в пакетах не должно остаться домашнего каталога сборщика.
leak=0
for z in "$STAGE"/plugin-*.zip; do
  d=$(mktemp -d); unzip -q "$z" -d "$d"
  n=$(find "$d" -type f -exec strings -a {} + | grep -c "$HOME" || true)
  rm -rf "$d"
  [ "$n" = 0 ] || { echo "в $(basename "$z") осталось путей сборщика: $n"; leak=1; }
done
[ "$leak" = 0 ] || { echo "не выкладываю: сначала уберите пути"; exit 1; }
echo "пакеты чистые: $(ls "$STAGE" | wc -l | tr -d ' ') файлов"

[ "${1:-}" = "--no-upload" ] && { cp "$STAGE"/SHA256SUMS "$OUT/SHA256SUMS.plugins"; echo "выкладка пропущена"; exit 0; }
if gh release view "$TAG" -R "$FORK_REPO" >/dev/null 2>&1; then
  gh release upload "$TAG" -R "$FORK_REPO" --clobber "$STAGE"/plugin-*.zip "$STAGE"/SHA256SUMS
else
  gh release create "$TAG" -R "$FORK_REPO" --target station1-integration --prerelease \
    --title "Плагины для Станции 1 (Android), тестовая сборка" \
    --notes "Неофициальные тестовые пакеты Rust-плагинов YaJarvis для Яндекс.Станции 1 (android-arm64), собранные из ветки station1-integration. Нужны только сборке ядра из этой ветки; после выхода официального релиза с Android станут не нужны." \
    "$STAGE"/plugin-*.zip "$STAGE"/SHA256SUMS
fi
echo "выложено: https://github.com/$FORK_REPO/releases/tag/$TAG"
