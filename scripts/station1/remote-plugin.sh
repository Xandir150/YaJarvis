# Выполняется НА СТАНЦИИ (push-plugin.sh кладёт и запускает): замена файлов плагина, проверка, откат.
#   sh remote-plugin.sh swap <id> <sha256 файла plugin>  — поставить переданные plugin-<id>.new и plugin-<id>.json.new
#   sh remote-plugin.sh rollback <id>                    — вернуть прежние из plugin-prev/<id>
# Настройки и данные плагина не трогаются. Итог: RESULT=ok|same|rolled-back|rollback-failed|bad-sum|refused
PROC=${JARVIS_PROC:-/proc}
id=$2
P="$D/plugins/$id"
B="$D/plugin-prev/$id"
NEW="$D/plugin-$id.new"
JSON="$D/plugin-$id.json.new"

# Номер процесса плагина (и заменённого на диске тоже).
plugin_pid() {
  for x in "$PROC"/[0-9]*; do
    case "$($BB readlink "$x/exe" 2>/dev/null)" in
      */plugins/"$id"/plugin|*/plugins/"$id"/plugin\ \(deleted\)) echo "${x##*/}"; return 0 ;;
    esac
  done
  return 1
}

# Плагин поднялся и через STABLE секунд это всё ещё тот же процесс.
wait_plugin() {
  i=0
  until q=$(plugin_pid); do
    [ "$i" -lt "$WAIT" ] || return 1
    i=$((i + 1)); sleep 1
  done
  i=0
  while [ "$i" -lt "$STABLE" ]; do
    sleep 1
    [ "$(plugin_pid)" = "$q" ] || return 1
    i=$((i + 1))
  done
}

# $1 = был ли плагин запущен до замены
check() {
  restart
  wait_healthy || { echo "ядро не запустилось"; return 1; }
  [ "$1" = no ] && return 0
  wait_plugin || { echo "плагин $id не работает после перезапуска"; return 1; }
}

rollback() {
  [ -f "$B/plugin" ] && [ -f "$B/plugin.json" ] || { echo "нет прежней версии плагина $id"; echo "RESULT=rollback-failed"; return 1; }
  cp -p "$B/plugin" "$P/plugin.rollback" && mv -f "$P/plugin.rollback" "$P/plugin" && cp -p "$B/plugin.json" "$P/plugin.json" || { echo "RESULT=rollback-failed"; return 1; }
  sync
  if check "$1"; then echo "откат: прежняя версия плагина на месте"; echo "RESULT=rolled-back"; else echo "RESULT=rollback-failed"; fi
}

drop() { rm -f "$NEW" "$JSON"; echo "RESULT=$1"; exit 1; }

case "$1" in
swap)
  got=$($BB sha256sum "$NEW" | { read -r s _; echo "$s"; })
  [ "$got" = "$3" ] || { echo "контрольная сумма не совпала, ничего не менял"; drop bad-sum; }
  [ -f "$P/plugin.json" ] && [ -f "$P/plugin" ] || { echo "плагин $id на станции не установлен: сначала поставьте его из панели"; drop refused; }
  [ ! -f "$D/disabled" ] || { echo "Джарвис выключен: проверить запуск нельзя"; drop refused; }
  if $BB cmp -s "$NEW" "$P/plugin" && $BB cmp -s "$JSON" "$P/plugin.json"; then
    echo "на станции уже эта версия плагина"; rm -f "$NEW" "$JSON"; echo "RESULT=same"; exit 0
  fi
  if plugin_pid >/dev/null; then was=yes; else was=no; fi
  mkdir -p "$B" && cp -p "$P/plugin" "$B/plugin" && cp -p "$P/plugin.json" "$B/plugin.json" || { echo "не удалось сохранить прежнюю версию"; drop refused; }
  chmod 700 "$NEW"
  mv -f "$NEW" "$P/plugin" && mv -f "$JSON" "$P/plugin.json" || { echo "не удалось заменить файлы"; rm -f "$NEW" "$JSON"; rollback "$was"; exit 1; }
  sync
  if check "$was"; then
    [ "$was" = yes ] || echo "плагин не был запущен (выключен?): проверено только ядро"
    echo "плагин $id обновлён"; echo "RESULT=ok"
  else
    rollback "$was"
  fi
  ;;
rollback)
  if plugin_pid >/dev/null; then was=yes; else was=no; fi
  rollback "$was" ;;
*) echo "usage: remote-plugin.sh swap <id> <sha256>|rollback <id>"; exit 2 ;;
esac
