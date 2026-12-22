#!/bin/sh
# Пакеты Rust-плагинов для релиза форка: сборка, index.json каталога и SHA256SUMS в build/release/plugins-release/.
# Ядро из build-android.sh берёт каталог и пакеты из этого релиза (JARVIS_PLUGIN_ASSETS).
# ВЫКЛАДКА ПУБЛИЧНАЯ и происходит только с --upload (нужно согласие владельца). Без него — только подготовка.
# Имя тега НЕ должно подходить под v[0-9]* (иначе на форке запустится release.yml и соберёт полный публичный релиз).
# В бинарники не попадают локальные пути сборки (домашний каталог): они переписываются --remap-path-prefix.
# Обновление плагина в каталоге панели видно, только если в его манифесте выросла версия.
# Использование: scripts/station1/publish-plugins.sh [--no-build] [--upload]
#   FORK_REPO=<владелец>/YaJarvis (по умолчанию — из remote «fork»), PLUGIN_TAG=station1-android-plugins
set -eu
cd "$(dirname "$0")/../.."
ROOT=$(pwd)
UPLOAD=0 BUILD=1
for a in "$@"; do
  case "$a" in
    --upload) UPLOAD=1 ;;
    --no-build) BUILD=0 ;;
    *) echo "неизвестный ключ $a"; exit 2 ;;
  esac
done
TAG="${PLUGIN_TAG:-station1-android-plugins}"
case "$TAG" in v[0-9]*) echo "тег $TAG запустит release.yml на форке, выберите другое имя"; exit 1;; esac

if [ "$BUILD" = 1 ]; then
  # RUSTFLAGS из окружения заменяет rustflags из jarvis/.cargo/config.toml, поэтому флаг упаковки релокаций повторён здесь.
  export RUSTFLAGS="-C link-arg=-Wl,--pack-dyn-relocs=android --remap-path-prefix=$HOME=/home --remap-path-prefix=$HOME/.cargo=/cargo --remap-path-prefix=$HOME/.rustup=/rustup --remap-path-prefix=$ROOT=/src"
  export CFLAGS_aarch64_linux_android="-ffile-prefix-map=$HOME=/home" CXXFLAGS_aarch64_linux_android="-ffile-prefix-map=$HOME=/home"
  sh scripts/station1/build-plugins.sh
fi

OUT="$ROOT/build/release"
STAGE="$OUT/plugins-release"
rm -rf "$STAGE"; mkdir -p "$STAGE"
cp "$OUT"/plugin-*-android-arm64.zip "$STAGE"/
python3 -I scripts/station1/plugin-index.py "$STAGE"
(cd "$STAGE" && shasum -a 256 plugin-*-android-arm64.zip > SHA256SUMS)

# Проверка: в пакетах не должно остаться домашнего каталога сборщика.
leak=0
for z in "$STAGE"/plugin-*.zip; do
  d=$(mktemp -d); unzip -q "$z" -d "$d"
  n=$(find "$d" -type f -exec strings -a {} + | grep -c "$HOME" || true)
  rm -rf "$d"
  [ "$n" = 0 ] || { echo "в $(basename "$z") осталось путей сборщика: $n"; leak=1; }
done
[ "$leak" = 0 ] || { echo "выкладывать нельзя: соберите без --no-build"; exit 1; }
echo "готово в $STAGE:"; ls "$STAGE"

[ "$UPLOAD" = 1 ] || { echo "ничего не выложено (выкладка в публичный релиз — только с --upload)"; exit 0; }
# Выкладывается только то, что собрано из проверенного коммита
. scripts/station1/guard.sh
guard_check
for z in "$STAGE"/plugin-*.zip; do
  id=$(basename "$z" -android-arm64.zip); id=${id#plugin-}
  d=$(mktemp -d); cp "$OUT/plugin-$id.BUILD_COMMIT" "$d/BUILD_COMMIT" 2>/dev/null || true
  guard_check_build "$d"; rm -rf "$d"
done
FORK_REPO="${FORK_REPO:-$(git remote get-url fork | sed -n 's#^.*github\.com[:/]\([^/]*/[^/]*\)$#\1#p' | sed 's/\.git$//')}"
[ -n "$FORK_REPO" ] || { echo "задайте FORK_REPO (<владелец>/YaJarvis)"; exit 1; }
set -- "$STAGE"/plugin-*.zip "$STAGE"/index.json "$STAGE"/SHA256SUMS
if gh release view "$TAG" -R "$FORK_REPO" >/dev/null 2>&1; then
  # В релизе могут лежать пакеты, которые здесь не собираются: их суммы из SHA256SUMS не теряем,
  # иначе панель перестанет их ставить.
  if gh release view "$TAG" -R "$FORK_REPO" --json assets -q '.assets[].name' | grep -qx SHA256SUMS; then
    old=$(mktemp -d)
    gh release download "$TAG" -R "$FORK_REPO" -p SHA256SUMS -D "$old" || { echo "не удалось прочитать SHA256SUMS релиза, ничего не выложено"; exit 1; }
    awk 'NR==FNR {new[$2]=1; print; next} !($2 in new)' "$STAGE/SHA256SUMS" "$old/SHA256SUMS" > "$old/merged"
    cp "$old/merged" "$STAGE/SHA256SUMS"
    rm -rf "$old"
  fi
  gh release upload "$TAG" -R "$FORK_REPO" --clobber "$@"
else
  gh release create "$TAG" -R "$FORK_REPO" --target station1-integration --prerelease \
    --title "Плагины для Станции 1 (Android), тестовая сборка" \
    --notes "Неофициальные тестовые пакеты Rust-плагинов YaJarvis для Яндекс.Станции 1 (android-arm64), собранные из ветки station1-integration. Нужны только сборке ядра из этой ветки; после выхода официального релиза с Android станут не нужны." \
    "$@"
fi
echo "выложено: https://github.com/$FORK_REPO/releases/tag/$TAG"
