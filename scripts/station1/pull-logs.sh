#!/bin/sh
# Забрать журнал колонки одной командой: сохранённый (переживает перезагрузку) и текущий, уже без ключей,
# паролей и адресов. Складывается в build/logs/ с правами 600. Перед тем как отдавать кому-то — просмотрите.
# Использование: STATION_IP=<адрес> [STATION_KEY=<ключ>] scripts/station1/pull-logs.sh [файл]
set -eu
. "$(dirname "$0")/lib.sh"
OUT="${1:-$REPO_ROOT/build/logs/station-$(date +%Y%m%d-%H%M%S).txt}"
D=/data/opt/jarvisd

# Старое ядро не знает этой команды и запустилось бы вторым Джарвисом: сначала убеждаемся, что знает.
# Метка — из заголовка выгрузки: имя самой команды компилятор может не оставить в бинарнике строкой.
if ! st "/system/bin/busybox-smp grep -q jarvis-logs-export-v1 $D/jarvisd && echo can-export" | grep -q can-export; then
  echo "не получилось: станция недоступна или на ней ядро без журнала (обновите: release.sh)"; exit 1
fi
umask 077
mkdir -p "$(dirname "$OUT")"
st "$D/jarvisd logs-export -data $D" > "$OUT.part" || { rm -f "$OUT.part"; echo "не удалось забрать журнал"; exit 1; }
[ -s "$OUT.part" ] || { rm -f "$OUT.part"; echo "журнал пуст или не передался"; exit 1; }
mv "$OUT.part" "$OUT"
echo "журнал: $OUT ($(wc -l < "$OUT" | tr -d ' ') строк)"
