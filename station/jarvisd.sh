#!/bin/sh
# Джарвис на колонке: запуск, остановка, удаление. Всё лежит в /data/opt/jarvisd,
# системные файлы не меняются (профиль запуска Алисы подкладывается bind-mount'ом).
#   jarvisd.sh boot       — из /etc/init.d/S98jarvisd при загрузке (до старта Алисы)
#   jarvisd.sh start|stop — запустить/остановить сам jarvisd
#   jarvisd.sh status
#   jarvisd.sh uninstall  — убрать всё и перезагрузить колонку
D=/data/opt/jarvisd
RUN=/tmp/jarvisd
LAUNCH=/system/vendor/quasar/launch.json
MAIND=/system/vendor/quasar/maind
RC_LOCAL=/system/etc/rc.local
# Станция 1 (tulip) на Android: нет /tmp, /etc/init.d, aplay; mount/start-stop-daemon берём из busybox.
# launcher Алисы там нельзя перезапускать (колонка уходит в перезагрузку), поэтому хук ставится
# подменой самого maind обёрткой, а перезапускается только голосовой процесс (platformd).
ANDROID=0
if [ -x /system/bin/linker64 ] && [ -x /system/bin/busybox-smp ]; then
    ANDROID=1
    RUN=/dev/jarvisd
    mount() { /system/bin/busybox-smp mount "$@"; }
    umount() { /system/bin/busybox-smp umount "$@"; }
    start-stop-daemon() { /system/bin/busybox-smp start-stop-daemon "$@"; }
    awk() { /system/bin/busybox-smp awk "$@"; }
fi
NO_ALICE=$D/no-alice
PID=$RUN/jarvisd.pid
LOOP=$RUN/loop.pid
VQE_PID=$RUN/vqe.pid
RAW_SOCK=$RUN/raw_mic.sock
CTL_SOCK=$RUN/vqe.ctl
EMPTY_LAUNCH=$RUN/empty-launch.json
LOG=$RUN/jarvisd.log
INIT=/etc/init.d/S98jarvisd

mounted() { grep -q " $1 " /proc/mounts; }
running() { [ -f "$1" ] && kill -0 "$(cat "$1")" 2>/dev/null; }

no_alice_on() {
    [ "$ANDROID" = 1 ] && return 0
    echo 1 > /proc/sys/vm/overcommit_memory 2>/dev/null || true
    [ -x /system/vendor/quasar/activate_adb.sh ] && /system/vendor/quasar/activate_adb.sh check || true
    if [ -f "$LAUNCH" ] && ! mounted "$LAUNCH"; then
        printf '{}\n' > "$EMPTY_LAUNCH"
        mount --bind "$EMPTY_LAUNCH" "$LAUNCH"
    fi
    if ! running "$VQE_PID" && [ -x "$D/jarvis-vqe" ]; then
        LD_LIBRARY_PATH="/system/vendor/quasar/libs${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" \
        start-stop-daemon -S -b -m -p "$VQE_PID" -x "$D/jarvis-vqe" -- \
            --mic-sock "$RUN/mic.sock" --raw-sock "$RAW_SOCK" --ctl-sock "$CTL_SOCK" \
            >>"$LOG" 2>&1
    fi
}

android_hook_on() {
    [ -f "$D/no-mic" ] && return 0
    [ -x "$D/vqe_tap.so" ] || return 0
    mkdir -p "$D/real"
    # Настоящий maind копируем файлом ДО подмены: иначе обёртка запустила бы сама себя. Второй bind-mount
    # не подходит: новое монтирование поверх maind распространяется на «пир» и зацикливает запуск.
    if ! mounted "$MAIND"; then
        if [ ! -x "$D/real/maind" ] || [ "$(wc -c < "$MAIND")" != "$(wc -c < "$D/real/maind")" ]; then
            cp "$MAIND" "$D/real/maind.new" && chmod 755 "$D/real/maind.new" && mv -f "$D/real/maind.new" "$D/real/maind" || return 0
        fi
    fi
    [ -x "$D/real/maind" ] || return 0
    cat > "$RUN/maind-wrapper" <<EOF
#!/system/bin/sh
export LD_PRELOAD=$D/vqe_tap.so
export LD_LIBRARY_PATH=/system/vendor/quasar/libs
export JARVIS_MIC_SOCKET=$RUN/mic.sock
exec $D/real/maind "\$@"
EOF
    chmod 755 "$RUN/maind-wrapper"
    mounted "$MAIND" || mount --bind "$RUN/maind-wrapper" "$MAIND" || return 0
    # Алиса могла стартовать раньше нас: перезапускаем только голосовой процесс, launcher вернёт его сам
    for p in /proc/[0-9]*; do
        [ -r "$p/cmdline" ] || continue
        if tr '\0' '\n' <"$p/cmdline" 2>/dev/null | awk -F/ '
            NR == 1 { maind = ($NF == "maind"); next }
            maind && /^--(platformd|cucumber)$/ { found = 1 }
            END { exit !found }
        '; then
            grep -q 'vqe_tap\.so' "$p/maps" 2>/dev/null || kill -9 "${p#/proc/}" 2>/dev/null
        fi
    done
}

android_hook_off() {
    while mounted "$MAIND"; do umount "$MAIND" || break; done
}

mic_on() {
    if [ "$ANDROID" = 1 ]; then
        android_hook_on
        return 0
    fi
    # В автономном режиме (no-alice) микрофон ведёт jarvis-vqe без Алисы.
    # Без jarvis-vqe Алису не выключаем: иначе колонка остаётся совсем без микрофона.
    if [ -f "$NO_ALICE" ]; then
        if [ -x "$D/jarvis-vqe" ]; then
            no_alice_on
            return 0
        fi
        echo "no-alice: нет jarvis-vqe, оставляю микрофон через Алису" >>"$LOG"
    fi
    # профиль запуска Алисы с нашим vqe_tap.so; если не получилось — Джарвис работает без микрофона
    [ -f "$D/no-mic" ] && return 0
    mounted "$LAUNCH" && return 0
    core="$D/jarvisd"
    [ -x "$core" ] || core="$D/jarvisd.next-rust"
    if "$core" patch-launch "$LAUNCH" "$RUN/launch.json" "$D/vqe_tap.so" "$RUN/mic.sock" 2>>"$LOG"; then
        mount --bind "$RUN/launch.json" "$LAUNCH"
    fi
}

# Старые установки (до 0.10.16) обновляются из панели без jarvis-supervisor: ядро кладёт
# новую версию в $RUN/jarvisd.next и выходит, а цикл ниже подменяет файл. Этот скрипт
# приходит на такие колонки обновлением, поэтому без supervisor он обязан работать по-старому,
# иначе после перезагрузки Джарвис не запускается (issue #101).
apply_update() {
    [ -f "$RUN/jarvisd.next" ] || return 0
    echo "$(date) обновление: ставлю новую версию" >>"$LOG"
    rm -f "$D/jarvisd"
    if cp "$RUN/jarvisd.next" "$D/jarvisd" && chmod 755 "$D/jarvisd"; then
        rm -f "$RUN/jarvisd.next"
    else
        echo "$(date) обновление: не удалось скопировать — пробую ещё раз" >>"$LOG"
        sleep 2
        rm -f "$D/jarvisd"
        cp "$RUN/jarvisd.next" "$D/jarvisd" && chmod 755 "$D/jarvisd" && rm -f "$RUN/jarvisd.next"
    fi
    sync
}

legacy_loop() {
    while [ ! -f "$D/disabled" ]; do
        [ -f "$LOG" ] && [ "$(wc -c < "$LOG")" -gt 1048576 ] && mv -f "$LOG" "$LOG.1"
        apply_update
        "$D/jarvisd" -data "$D" -mic "$RUN/mic.sock" >>"$LOG" 2>&1 &
        echo $! > "$PID"
        wait $!
        sleep 3
    done
}

loop() {
    if [ -x "$D/jarvis-supervisor" ]; then
        exec "$D/jarvis-supervisor" "$D" "$RUN" >>"$RUN/supervisor.log" 2>&1
    fi
    echo "$(date) запуск без jarvis-supervisor (старая установка)" >>"$LOG"
    legacy_loop
}

start() {
    mkdir -p "$RUN"
    [ -f "$NO_ALICE" ] && [ -x "$D/jarvis-vqe" ] && ! pidof maind >/dev/null 2>&1 && no_alice_on
    running "$LOOP" && return 0
    [ -x "$D/jarvis-supervisor" ] || [ -x "$D/jarvisd" ] || return 1
    # отдельный сеанс: не умирает вместе с adb/ssh, из которых запущен
    start-stop-daemon -S -b -m -p "$LOOP" -x /bin/sh -- "$D/jarvisd.sh" loop
}

stop() {
    pids=""
    for f in "$LOOP" "$PID" "$VQE_PID"; do
        if [ -f "$f" ]; then
            p=$(cat "$f" 2>/dev/null)
            if [ -n "$p" ] && kill -0 "$p" 2>/dev/null; then
                kill "$p" 2>/dev/null
                pids="$pids $p"
            fi
        fi
    done
    if [ -n "$pids" ]; then
        i=0
        while [ "$i" -lt 5 ]; do
            alive=0
            for p in $pids; do
                if kill -0 "$p" 2>/dev/null; then
                    alive=1
                    break
                fi
            done
            [ "$alive" -eq 0 ] && break
            sleep 1
            i=$((i + 1))
        done
        killed=0
        for p in $pids; do
            if kill -0 "$p" 2>/dev/null; then
                kill -9 "$p" 2>/dev/null
                killed=1
            fi
        done
        [ "$killed" -eq 1 ] && sleep 1
    fi
    rm -f "$LOOP" "$PID" "$VQE_PID" "$RUN/port" "$RUN/rust.ready"
}

mic_state() {
    if [ "$ANDROID" = 1 ]; then
        mounted "$MAIND" || { echo "хук не настроен"; return; }
        for p in /proc/[0-9]*; do
            [ -r "$p/cmdline" ] || continue
            if tr '\0' '\n' <"$p/cmdline" 2>/dev/null | awk -F/ '
                NR == 1 { maind = ($NF == "maind"); next }
                maind && /^--(platformd|cucumber)$/ { found = 1 }
                END { exit !found }
            '; then
                if grep -q 'vqe_tap\.so' "$p/maps" 2>/dev/null; then
                    [ -s "$RUN/mic.sock.seen" ] && echo "подключён" || echo "хук загружен, но звук не поступает"
                else
                    echo "не загружен (перезапустите голосовой процесс)"
                fi
                return
            fi
        done
        echo "голосовой процесс не найден"
        return
    fi
    if [ -f "$NO_ALICE" ]; then
        if running "$VQE_PID"; then
            if [ -s "$RUN/mic.sock.seen" ]; then
                echo "подключён (jarvis-vqe)"
            else
                echo "jarvis-vqe запущен, звук не поступает"
            fi
        else
            echo "остановлен (jarvis-vqe)"
        fi
        return
    fi
    mounted "$LAUNCH" || { echo "хук не настроен"; return; }
    state="не загружен (нужна перезагрузка)"
    for p in /proc/[0-9]*; do
        [ -r "$p/cmdline" ] || continue
        if tr '\0' '\n' <"$p/cmdline" 2>/dev/null | awk -F/ '
            NR == 1 { maind = ($NF == "maind"); next }
            maind && /^--(platformd|cucumber)$/ { found = 1 }
            END { exit !found }
        '; then
            if grep -q 'vqe_tap\.so (deleted)' "$p/maps" 2>/dev/null; then
                echo "устарел (нужна перезагрузка)"
                return
            fi
            if grep -q 'vqe_tap\.so' "$p/maps" 2>/dev/null; then
                if [ -s "$RUN/mic.sock.seen" ]; then
                    state="подключён"
                else
                    state="хук загружен, но звук не поступает"
                fi
            fi
        fi
    done
    echo "$state"
}

case "$1" in
boot)
    [ -f "$D/disabled" ] && exit 0
    mkdir -p "$RUN"
    mic_on
    start
    ;;
start) start ;;
loop) loop ;;
stop)
    stop
    # /tmp живёт в памяти: при перезагрузке (rcK зовёт S98jarvisd stop) журнал иначе пропадает.
    [ -s "$LOG" ] && tail -c 524288 "$LOG" > "$D/jarvisd.prev.log" 2>/dev/null && sync
    ;;
restart) stop; start ;;
no-alice)
    case "$2" in
    on)
        touch "$NO_ALICE"
        echo "no-alice: on"
        ;;
    off)
        rm -f "$NO_ALICE"
        echo "no-alice: off"
        ;;
    status|"")
        [ -f "$NO_ALICE" ] && echo "on" || echo "off"
        ;;
    *)
        echo "usage: $0 no-alice on|off|status"
        exit 2
        ;;
    esac
    ;;
status)
    echo "jarvisd: $(running "$PID" && echo работает || echo остановлен) ($("$D/jarvisd" version 2>/dev/null))"
    [ -s "$RUN/port" ] && echo "панель: порт $(cat "$RUN/port" 2>/dev/null)"
    echo "no-alice: $([ -f "$NO_ALICE" ] && echo вкл || echo выкл) (jarvis-vqe: $(running "$VQE_PID" && echo работает || echo остановлен))"
    echo "микрофон: $(mic_state)"
    echo "автозапуск: $([ -f "$D/disabled" ] && echo выключен || echo включён)"
    ;;
uninstall)
    stop
    touch "$D/disabled"
    if [ "$ANDROID" = 1 ]; then
        android_hook_off
        if grep -q "jarvisd.sh boot" "$RC_LOCAL" 2>/dev/null && mount -o remount,rw /system 2>/dev/null; then
            grep -v "jarvisd.sh boot" "$RC_LOCAL" > "$RUN/rc.local.new" && cat "$RUN/rc.local.new" > "$RC_LOCAL"
            mount -o remount,ro /system 2>/dev/null
        fi
        # снять хук из памяти Алисы: перезапуск только её голосового процесса, без перезагрузки колонки
        for p in /proc/[0-9]*; do
            grep -q 'vqe_tap\.so' "$p/maps" 2>/dev/null && kill -9 "${p#/proc/}" 2>/dev/null
        done
        rm -rf "$D" "$RUN"
        sync
        exit 0
    fi
    while mounted "$LAUNCH"; do umount "$LAUNCH" || break; done
    mount -o remount,rw / 2>/dev/null
    rm -f "$INIT" /etc/init.d/S96jarvisd
    mount -o remount,ro / 2>/dev/null
    rm -rf "$D" "$RUN"
    sync
    reboot
    ;;
*) echo "usage: $0 boot|start|stop|restart|no-alice|status|uninstall"; exit 2 ;;
esac
