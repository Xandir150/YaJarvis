#!/bin/sh
# Забрать ночные копии настроек с колонки на этот компьютер. В копиях есть токены и пароли, поэтому папка
# только для владельца (700/600) и лежит вне репозитория.
# Использование: STATION_IP=<адрес> [STATION_KEY=<ключ>] scripts/station1/pull-backup.sh [папка]
# KEEP=14 — сколько копий хранить здесь.
set -eu
. "$(dirname "$0")/lib.sh"
DEST="${1:-$REPO_ROOT/../backups/station}"
KEEP="${KEEP:-14}"
R=/data/opt/jarvisd/backups
umask 077
mkdir -p "$DEST"
chmod 700 "$DEST"

list=$(st "cd $R 2>/dev/null && for f in nightly-*.zip; do [ -f \"\$f\" ] && echo \"\$f \$(/system/bin/busybox-smp sha256sum \"\$f\" | cut -d' ' -f1)\"; done; echo END" || true)
case "$list" in *END) ;; *) echo "$(date '+%F %T') колонка недоступна"; exit 1 ;; esac

new=0
while read -r name sum; do
  case "$name" in nightly-*[!0-9-]*.zip) continue ;; nightly-*.zip) ;; *) continue ;; esac
  [ -f "$DEST/$name" ] && [ "$(shasum -a 256 "$DEST/$name" | cut -d' ' -f1)" = "$sum" ] && continue
  if ssh -n -o ConnectTimeout=8 -o BatchMode=yes -i "$STATION_KEY" "root@$STATION_IP" "cat '$R/$name'" > "$DEST/$name.part" 2>/dev/null &&
    [ "$(shasum -a 256 "$DEST/$name.part" | cut -d' ' -f1)" = "$sum" ]; then
    mv "$DEST/$name.part" "$DEST/$name"
    new=$((new + 1))
  else
    rm -f "$DEST/$name.part"
    echo "$(date '+%F %T') не передалась копия $name"
  fi
done <<EOF
$list
EOF

ls -1 "$DEST" | grep -E '^nightly-[0-9-]+\.zip$' | sort -r | tail -n +"$((KEEP + 1))" | while read -r old; do rm -f "$DEST/$old"; done
echo "$(date '+%F %T') новых копий: $new, всего: $(ls -1 "$DEST" | grep -cE '^nightly-[0-9-]+\.zip$' || true)"
