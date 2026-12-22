#!/bin/sh
# Обновить Rust-плагин на станции одной командой: сборка → передача → замена → проверка → при неудаче откат.
# Настройки и данные плагина не трогаются. Плагин должен быть уже установлен (из панели).
# Использование: STATION_IP=<адрес> [STATION_KEY=<ключ>] scripts/station1/push-plugin.sh <id> [--no-build|--rollback]
set -eu
. "$(dirname "$0")/lib.sh"
SCRIPTS="$(cd "$(dirname "$0")" && pwd)"
ID="${1:?какой плагин: homeassistant или vpn}"
case "$ID" in *[!a-z0-9-]*) echo "неверный id"; exit 1;; esac
MODE="${2:-}"

remote() {
  _f=$(mktemp "${TMPDIR:-/tmp}/station1-plugin.XXXXXX")
  { printf 'set -- %s\n' "$*"; cat "$SCRIPTS/remote-lib.sh" "$SCRIPTS/remote-plugin.sh"; } > "$_f"
  st_run_file "$_f" || true
  rm -f "$_f"
}
finish() {
  printf '%s\n' "$1" | grep -v '^RESULT=' || true
  case "$(printf '%s\n' "$1" | sed -n 's/^RESULT=//p' | tail -1)" in
    ok|same) return 0 ;;
    rolled-back) [ "$MODE" = --rollback ] && return 0; echo "ОБНОВЛЕНИЕ НЕ УДАЛОСЬ: на станции прежняя версия (откат сделан)" ;;
    rollback-failed) echo "ОТКАТ НЕ УДАЛСЯ: проверьте станцию (status.sh) сейчас" ;;
    bad-sum|refused) ;;
    *) echo "связь со станцией прервалась: замену и откат она доделает сама, проверьте status.sh" ;;
  esac
  return 1
}

if [ "$MODE" = --rollback ]; then finish "$(remote rollback "$ID")"; exit; fi

. "$SCRIPTS/guard.sh"
guard_check
[ "$MODE" = --no-build ] || sh "$SCRIPTS/build-plugins.sh" "$ID"
OUT="$REPO_ROOT/build/release"
ZIP="$OUT/plugin-$ID-android-arm64.zip"
TMPD=$(mktemp -d); trap 'rm -rf "$TMPD"' EXIT
# пакет должен быть собран из этого же коммита
cp "$OUT/plugin-$ID.BUILD_COMMIT" "$TMPD/BUILD_COMMIT" 2>/dev/null || true
guard_check_build "$TMPD"
[ -f "$ZIP" ] || { echo "нет пакета $ZIP"; exit 1; }
unzip -q "$ZIP" plugin plugin.json -d "$TMPD"
SUM=$(shasum -a 256 "$TMPD/plugin" | cut -d' ' -f1)
echo "плагин $ID: $(wc -c < "$TMPD/plugin" | tr -d ' ') байт, sha256 $(echo "$SUM" | cut -c1-16)…"
st_put "$TMPD/plugin" "/data/opt/jarvisd/plugin-$ID.new" 700 && st_put "$TMPD/plugin.json" "/data/opt/jarvisd/plugin-$ID.json.new" 644 ||
  { echo "не удалось передать плагин на станцию, ничего не менял"; exit 1; }
finish "$(remote swap "$ID" "$SUM")"
