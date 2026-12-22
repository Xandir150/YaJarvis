# Выполняется НА СТАНЦИИ (push-core.sh кладёт и запускает): замена ядра, проверка запуска, откат.
#   sh remote-swap.sh swap <sha256>   — поставить уже переданный jarvisd.new; не запустился — вернуть jarvisd.prev
#   sh remote-swap.sh rollback        — вернуть jarvisd.prev
# Итог последней строкой: RESULT=ok|same|rolled-back|rollback-failed|bad-sum|refused
# Всё идёт на самой станции, поэтому обрыв связи с компьютером откату не мешает.
rollback() {
  [ -f "$D/jarvisd.prev" ] || { echo "нет jarvisd.prev, откатывать нечем"; echo "RESULT=rollback-failed"; return 1; }
  cp -p "$D/jarvisd.prev" "$D/jarvisd.rollback" && mv -f "$D/jarvisd.rollback" "$D/jarvisd" || { echo "RESULT=rollback-failed"; return 1; }
  sync
  restart
  if wait_healthy; then echo "откат: прежняя сборка запущена"; echo "RESULT=rolled-back"; else
    echo "откат сделан, но ядро не запустилось"; echo "RESULT=rollback-failed"; fi
}

case "$1" in
swap)
  got=$($BB sha256sum "$D/jarvisd.new" | { read -r s _; echo "$s"; })
  if [ "$got" != "$2" ]; then
    echo "контрольная сумма не совпала, ничего не менял"; rm -f "$D/jarvisd.new"; echo "RESULT=bad-sum"; exit 1
  fi
  if [ -f "$D/disabled" ]; then
    echo "Джарвис выключен (есть $D/disabled): проверить запуск нельзя"; rm -f "$D/jarvisd.new"; echo "RESULT=refused"; exit 1
  fi
  if [ -f "$D/update-rust.json" ]; then
    echo "не закончено другое обновление (update-rust.json)"; rm -f "$D/jarvisd.new"; echo "RESULT=refused"; exit 1
  fi
  if $BB cmp -s "$D/jarvisd.new" "$D/jarvisd"; then
    echo "на станции уже эта сборка"; rm -f "$D/jarvisd.new"; echo "RESULT=same"; exit 0
  fi
  cp -p "$D/jarvisd" "$D/jarvisd.prev" || { echo "не удалось сохранить прежнее ядро"; echo "RESULT=refused"; exit 1; }
  chmod 755 "$D/jarvisd.new"
  mv -f "$D/jarvisd.new" "$D/jarvisd"
  sync
  restart
  if wait_healthy; then echo "новое ядро запущено"; echo "RESULT=ok"; else
    echo "новая сборка не запустилась, откат"; rollback; fi
  ;;
rollback) rollback ;;
*) echo "usage: remote-swap.sh swap <sha256>|rollback"; exit 2 ;;
esac
