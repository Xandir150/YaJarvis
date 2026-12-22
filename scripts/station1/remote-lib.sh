# Общая часть скриптов, выполняемых на станции (remote-swap.sh, remote-plugin.sh): приклеивается перед ними.
trap '' HUP PIPE
BB=${BB-/system/bin/busybox-smp}
D=${JARVIS_DIR:-/data/opt/jarvisd}
R=${JARVIS_RUN:-/dev/jarvisd}
WAIT=${JARVIS_WAIT:-60}
STABLE=${JARVIS_STABLE:-20}

# Ядро запущено и дошло до конца запуска (rust.ready пишется перед открытием панели).
healthy() {
  p=$(cat "$R/jarvisd.pid" 2>/dev/null)
  [ -n "$p" ] && kill -0 "$p" 2>/dev/null || return 1
  [ -x "$D/jarvis-supervisor" ] || return 0
  r=$(cat "$R/rust.ready" 2>/dev/null)
  [ "${r%% *}" = "$p" ]
}

# Дождаться запуска и убедиться, что это тот же процесс и через STABLE секунд.
wait_healthy() {
  i=0
  until healthy; do
    [ "$i" -lt "$WAIT" ] || return 1
    i=$((i + 1)); sleep 1
  done
  first=$p; i=0
  while [ "$i" -lt "$STABLE" ]; do
    sleep 1
    healthy && [ "$p" = "$first" ] || return 1
    i=$((i + 1))
  done
}

restart() { sh "$D/jarvisd.sh" restart; }
