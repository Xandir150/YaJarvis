#!/bin/sh
# Установка/обновление Джарвиса на Станции 1 по SSH через локальный установщик (HTTP API).
# Нужны: собранный пакет в build/release (build-android.sh) и `cd jarvis && cargo build -p jarvis-setup`.
set -eu
. "$(dirname "$0")/lib.sh"
. "$(dirname "$0")/guard.sh"
guard_check
guard_check_build "$REPO_ROOT/build/release"
cd "$REPO_ROOT"
PORT="${SETUP_PORT:-18765}"
pkill -f "target/debug/jarvis-setup" 2>/dev/null || true; sleep 1
JARVIS_SETUP_PAYLOAD="$REPO_ROOT/build/release" JARVIS_SETUP_NOBROWSER=1 JARVIS_SETUP_PORT="$PORT" \
  nohup jarvis/target/debug/jarvis-setup > /tmp/station1-setup.log 2>&1 &
sleep 3
api() { curl -s -m "${3:-60}" -H "Host: 127.0.0.1:$PORT" -H "X-Token: $TOKEN" -H 'Content-Type: application/json' ${2:+-d "$2"} "http://127.0.0.1:$PORT$1"; }
TOKEN=$(curl -s -H "Host: 127.0.0.1:$PORT" "http://127.0.0.1:$PORT/token.js" | sed 's/.*TOKEN="\([^"]*\)".*/\1/')
body="{\"ip\":\"$STATION_IP\"}"
echo "check:"; api /api/check "$body" | python3 -c "import json,sys; d=json.loads(sys.stdin.read(),strict=False); print(' ', {k:d.get(k) for k in ('model','arch','transport','installed','problems')})"
api /api/install "{\"ip\":\"$STATION_IP\",\"password\":\"\",\"timezone\":\"\",\"backup_id\":\"\"}" 30 >/dev/null
for i in $(seq 1 60); do sleep 6; R=$(api /api/job "" 10); echo "$R" | grep -q '"done":true' && break; done
echo "$R" | python3 -c "
import json,sys
d=json.loads(sys.stdin.read(),strict=False)
print('done=',d.get('done'),'error=',d.get('error') or '-','warning=',d.get('warning') or '-','reboot=',d.get('reboot_needed'))
print('\n'.join('  | '+l for l in d['lines'][-6:]))"
pkill -f "target/debug/jarvis-setup" 2>/dev/null || true
echo "$R" | grep -q '"error":"[^"]' || guard_record_deploy
