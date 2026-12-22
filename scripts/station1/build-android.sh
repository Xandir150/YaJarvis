#!/bin/sh
# Сборка пакета для Станции 1: build/release/station-android-arm64.zip (+ jarvisd-android-arm64, SHA256SUMS).
# Rust-плагины собираются отдельно: scripts/station1/build-plugins.sh.
set -eu
cd "$(dirname "$0")/../.."
. scripts/station1/guard.sh
guard_check
rm -f build/release/BUILD_COMMIT
. scripts/station1/env-android.sh
# Обновление ядра из релизов в нашей сборке выключено: оно бы затёрло правки форка
export JARVIS_CORE_PINNED=1
VERSION="${VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' jarvis/Cargo.toml | head -n1)-android}"
export VERSION STATION_ARCHES=android-arm64 STATION_CORE_ONLY="${STATION_CORE_ONLY:-1}"
# Каталог плагинов: пакеты android-arm64 из релиза форка (publish-plugins.sh). Отключить: JARVIS_PLUGIN_ASSETS=
if [ -z "${JARVIS_PLUGIN_ASSETS+x}" ]; then
  fork_repo=$(git remote get-url fork 2>/dev/null | sed -n 's#^.*github\.com[:/]\([^/]*/[^/]*\)$#\1#p' | sed 's/\.git$//')
  [ -z "$fork_repo" ] || JARVIS_PLUGIN_ASSETS="https://github.com/$fork_repo/releases/download/${PLUGIN_TAG:-station1-android-plugins}"
fi
if [ -n "${JARVIS_PLUGIN_ASSETS:-}" ]; then export JARVIS_PLUGIN_ASSETS; else unset JARVIS_PLUGIN_ASSETS; fi
nice -n 15 sh build.sh
# Какой коммит собран: push-core.sh откажется выкатывать сборку чужого коммита
mkdir -p build/release
printf '%s forced=%s\n' "$GUARD_COMMIT" "$GUARD_FORCED" > build/release/BUILD_COMMIT
