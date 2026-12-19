#!/bin/sh
# Сборка пакета для Станции 1: build/release/station-android-arm64.zip (+ jarvisd-android-arm64, SHA256SUMS).
# STATION_CORE_ONLY=1 по умолчанию (без Rust-плагинов, быстрее); для плагинов: STATION_CORE_ONLY=0.
set -eu
cd "$(dirname "$0")/../.."
. scripts/station1/env-android.sh
export VERSION="${VERSION:-0.10.39-android}" STATION_ARCHES=android-arm64 STATION_CORE_ONLY="${STATION_CORE_ONLY:-1}"
exec nice -n 15 sh build.sh
