#!/bin/sh
# Сброс пароля панели: чистит хэш в settings.json (с бэкапом) и перезапускает ТОЛЬКО jarvisd.
# Новый пароль можно задать в течение 30 минут после запуска jarvisd.
set -eu
. "$(dirname "$0")/lib.sh"
cat > /tmp/station1-pw.$$.sh <<'REMOTE'
BB=/system/bin/busybox-smp
cd /data/opt/jarvisd
cp -p settings.json /data/quasar/settings.json.before-pwreset
$BB sed -i 's/"password_hash": *"[^"]*"/"password_hash": ""/' settings.json
sh /data/opt/jarvisd/jarvisd.sh restart 2>&1 | head -2
REMOTE
st_run_file /tmp/station1-pw.$$.sh; rm -f /tmp/station1-pw.$$.sh
