#!/bin/sh
# Выкатка ядра одной командой: сборка → замена на станции → проверка запуска и /healthz → при неудаче откат.
# Использование: STATION_IP=<адрес> [STATION_KEY=<ключ>] scripts/station1/release.sh
# Только ядро с панелью. Изменения jarvisd.sh, тапа микрофона, mini1-pcm и моделей ставит deploy.sh.
set -eu
: "${STATION_IP:?задайте STATION_IP (адрес станции)}"
DIR="$(cd "$(dirname "$0")" && pwd)"
sh "$DIR/build-android.sh"
exec sh "$DIR/push-core.sh"
