#!/bin/sh
# Состояние станции: jarvisd, голосовой процесс Алисы с тапом, микрофон, Wi-Fi, нагрузка.
set -eu
. "$(dirname "$0")/lib.sh"
cat > /tmp/station1-status.$$.sh <<'REMOTE'
BB=/system/bin/busybox-smp
sh /data/opt/jarvisd/jarvisd.sh status 2>&1 | head -6
for p in /proc/[0-9]*; do
  c=$(tr "\0" " " < $p/cmdline 2>/dev/null)
  case "$c" in */maind\ --platformd*|*real/maind*--platformd*)
    echo "platformd ${p#/proc/} ppid=$($BB awk '/PPid/{print $2}' $p/status) tap=$(grep -c vqe_tap $p/maps) deleted=$(grep -c 'vqe_tap.so (deleted)' $p/maps)";;
  esac
done 2>/dev/null
echo "mic: $(head -1 /proc/asound/card2/pcm0c/sub0/status)"
echo "wifi: $(/data/quasar/alicebridge-agent/agent status 2>/dev/null | grep -o '"wifi":{[^}]*}')"
echo "load: $(cat /proc/loadavg)"
grep -E "MemFree|^Cached" /proc/meminfo | tr -s ' ' | tr '\n' ' '; echo
ls -la /dev/jarvisd/alice-mic-restarted 2>/dev/null
REMOTE
st_run_file /tmp/station1-status.$$.sh; rm -f /tmp/station1-status.$$.sh
curl -s -m 5 "http://$STATION_IP:8080/healthz"; echo
