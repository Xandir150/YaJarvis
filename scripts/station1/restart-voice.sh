#!/bin/sh
# Безопасный перезапуск голосового процесса Алисы (platformd). Правило: kill -9, не чаще раза в 10 минут.
set -eu
. "$(dirname "$0")/lib.sh"
cat > /tmp/station1-rv.$$.sh <<'REMOTE'
BB=/system/bin/busybox-smp
M=/dev/jarvisd/voice-restart-ts
now=$($BB awk '{print int($1)}' /proc/uptime)
if [ -f $M ] && [ $((now - $(cat $M))) -lt 600 ]; then echo "слишком рано: перезапуск был менее 10 минут назад"; exit 1; fi
for p in /proc/[0-9]*; do
  c=$(tr "\0" " " < $p/cmdline 2>/dev/null)
  case "$c" in */maind\ --platformd*|*real/maind*--platformd*) echo $now > $M; kill -9 ${p#/proc/}; echo "убит ${p#/proc/}";; esac
done 2>/dev/null
REMOTE
st_run_file /tmp/station1-rv.$$.sh; rm -f /tmp/station1-rv.$$.sh
echo "Launcher вернёт процесс сам (иногда через 1–3 минуты); проверьте status.sh."
