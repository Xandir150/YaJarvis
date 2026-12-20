#!/bin/sh
# Быстрое обновление: заменить на станции ТОЛЬКО файл ядра jarvisd (в нём же панель) и перезапустить только jarvisd.
# Для мелких несистемных правок (панель, ядро). Алису, тап микрофона, jarvisd.sh и автозапуск не трогает.
# Полная установка (deploy.sh) нужна, только если менялись vqe_tap, jarvisd.sh, mini1-pcm, модели или автозапуск.
# Использование: STATION_IP=<адрес> [STATION_KEY=<ключ>] scripts/station1/push-core.sh [путь к jarvisd-android-arm64]
# Откат: на станции  mv /data/opt/jarvisd/jarvisd.prev /data/opt/jarvisd/jarvisd && sh /data/opt/jarvisd/jarvisd.sh restart
set -eu
. "$(dirname "$0")/lib.sh"
. "$(dirname "$0")/guard.sh"
guard_check
BIN="${1:-$REPO_ROOT/build/release/jarvisd-android-arm64}"
guard_check_build "$(dirname "$BIN")"
[ -f "$BIN" ] || { echo "нет файла $BIN (сначала build-android.sh)"; exit 1; }
SUM=$(shasum -a 256 "$BIN" | cut -d' ' -f1)
echo "ядро: $BIN ($(wc -c < "$BIN" | tr -d ' ') байт, sha256 $(echo "$SUM" | cut -c1-16)…)"

st_put "$BIN" /data/opt/jarvisd/jarvisd.new 755
cat > /tmp/station1-push.$$.sh <<REMOTE
BB=/system/bin/busybox-smp
D=/data/opt/jarvisd
got=\$(\$BB sha256sum \$D/jarvisd.new | cut -d' ' -f1)
if [ "\$got" != "$SUM" ]; then echo "контрольная сумма не совпала, ничего не менял"; rm -f \$D/jarvisd.new; exit 1; fi
if \$BB cmp -s \$D/jarvisd.new \$D/jarvisd; then echo "на станции уже эта сборка"; rm -f \$D/jarvisd.new; exit 0; fi
cp -p \$D/jarvisd \$D/jarvisd.prev
mv \$D/jarvisd.new \$D/jarvisd
sh \$D/jarvisd.sh restart
echo "заменил и перезапустил jarvisd (прежний файл: jarvisd.prev)"
REMOTE
st_run_file /tmp/station1-push.$$.sh; rm -f /tmp/station1-push.$$.sh

i=0
while [ "$i" -lt 20 ]; do
  R=$(curl -s -m 3 "http://$STATION_IP:8080/healthz" || true)
  case "$R" in *'"ready":true'*) echo "готово: $R"; guard_record_deploy; exit 0;; esac
  i=$((i + 1)); sleep 2
done
echo "jarvisd не ответил за 40 с: проверьте status.sh, при необходимости откатите (см. шапку скрипта)"; exit 1
