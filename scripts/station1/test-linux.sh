#!/bin/sh
# Тесты ядра на Linux в Docker (на macOS ядро не собирается). Кеш зависимостей и сборки хранится в томах Docker.
set -eu
cd "$(dirname "$0")/../.."
docker run --rm -v "$PWD":/src -v yajarvis-cargo:/usr/local/cargo/registry -v yajarvis-target:/target \
  -e CARGO_TARGET_DIR=/target -e CARGO_BUILD_JOBS=4 -e JARVIS_VERSION=0.10.39-test -e JARVIS_REPO=newfpv/YaJarvis \
  -w /src rust:1-bookworm sh -c 'apt-get update -qq >/dev/null 2>&1; apt-get install -y -qq cmake ninja-build libclang-dev pkg-config >/dev/null 2>&1; cargo test --manifest-path jarvis/Cargo.toml -p jarvis 2>&1 | tail -15'
