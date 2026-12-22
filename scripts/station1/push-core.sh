#!/bin/sh
# Быстрое обновление: заменить на станции ТОЛЬКО файл ядра jarvisd (в нём же панель) и перезапустить только jarvisd.
# Для мелких несистемных правок (панель, ядро). Алису, тап микрофона, jarvisd.sh и автозапуск не трогает.
# Полная установка (deploy.sh) нужна, только если менялись vqe_tap, jarvisd.sh, mini1-pcm, модели или автозапуск.
# Если новая сборка не запустилась или панель не отвечает, прежнее ядро (jarvisd.prev) возвращается само.
# Вместе со сборкой: release.sh.
# Использование: STATION_IP=<адрес> [STATION_KEY=<ключ>] scripts/station1/push-core.sh [путь к jarvisd-android-arm64]
# Откат вручную: на станции  mv /data/opt/jarvisd/jarvisd.prev /data/opt/jarvisd/jarvisd && sh /data/opt/jarvisd/jarvisd.sh restart
set -eu
. "$(dirname "$0")/lib.sh"
. "$(dirname "$0")/guard.sh"
SCRIPTS="$(cd "$(dirname "$0")" && pwd)"
guard_check
BIN="${1:-$REPO_ROOT/build/release/jarvisd-android-arm64}"
guard_check_build "$(dirname "$BIN")"
[ -f "$BIN" ] || { echo "нет файла $BIN (сначала build-android.sh)"; exit 1; }
SUM=$(shasum -a 256 "$BIN" | cut -d' ' -f1)
echo "ядро: $BIN ($(wc -c < "$BIN" | tr -d ' ') байт, sha256 $(echo "$SUM" | cut -c1-16)…)"

# Дождаться ответа панели; печатает ответ /healthz
health() {
  i=0
  while [ "$i" -lt "${JARVIS_HTTP_TRIES:-20}" ]; do
    R=$(curl -s -m 3 "http://$STATION_IP:8080/healthz" || true)
    case "$R" in *'"ready":true'*) echo "$R"; return 0;; esac
    i=$((i + 1)); sleep 2
  done
  return 1
}

# Выполнить remote-swap.sh на станции; печатает его вывод
remote() {
  _f=$(mktemp "${TMPDIR:-/tmp}/station1-swap.XXXXXX")
  { printf 'set -- %s\n' "$*"; cat "$SCRIPTS/remote-lib.sh" "$SCRIPTS/remote-swap.sh"; } > "$_f"
  st_run_file "$_f" || true
  rm -f "$_f"
}
result() { printf '%s\n' "$1" | sed -n 's/^RESULT=//p' | tail -1; }

MIC_BEFORE=$(curl -s -m 3 "http://$STATION_IP:8080/healthz" || true)
st_put "$BIN" /data/opt/jarvisd/jarvisd.new 755 || { echo "не удалось передать ядро на станцию, ничего не менял"; exit 1; }
OUT=$(remote swap "$SUM")
printf '%s\n' "$OUT" | grep -v '^RESULT=' || true
case "$(result "$OUT")" in
  ok|same) ;;
  rolled-back) echo "ВЫКАТКА НЕ УДАЛАСЬ: на станции прежняя сборка (откат сделан). Журнал: pull-logs.sh"; exit 1 ;;
  rollback-failed) echo "ВЫКАТКА И ОТКАТ НЕ УДАЛИСЬ: проверьте станцию (status.sh) сейчас"; exit 1 ;;
  bad-sum|refused) exit 1 ;;
  *) echo "связь со станцией прервалась: замену и откат она доделает сама, проверьте status.sh"; exit 1 ;;
esac

if R=$(health); then
  echo "готово: $R"
  case "$MIC_BEFORE/$R" in *'"mic":true'*/*'"mic":false'*) echo "ВНИМАНИЕ: до выкатки микрофон был, сейчас его нет (проверьте status.sh)";; esac
  guard_record_deploy
  exit 0
fi
if [ "$(result "$OUT")" = ok ]; then
  echo "панель новой сборки не отвечает, откат"
  OUT=$(remote rollback)
  printf '%s\n' "$OUT" | grep -v '^RESULT=' || true
  if [ "$(result "$OUT")" = rolled-back ] && health >/dev/null; then
    echo "ВЫКАТКА НЕ УДАЛАСЬ: на станции прежняя сборка (откат сделан)"
  else
    echo "ВЫКАТКА И ОТКАТ НЕ УДАЛИСЬ: проверьте станцию (status.sh) сейчас"
  fi
else
  echo "jarvisd не отвечает на /healthz, ядро не менялось: проверьте status.sh"
fi
exit 1
