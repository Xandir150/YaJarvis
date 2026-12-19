# Общие функции для скриптов Станции 1. Использование: . scripts/station1/lib.sh
: "${STATION_IP:?задайте STATION_IP (адрес станции)}"
STATION_KEY="${STATION_KEY:-$HOME/.ssh/id_ed25519}"
export JARVIS_SETUP_SSH_KEY="${JARVIS_SETUP_SSH_KEY:-$STATION_KEY}"
REPO_ROOT="$(cd "$(dirname "$0")/../.." && pwd)"

st() { ssh -o ConnectTimeout=8 -o BatchMode=yes -i "$STATION_KEY" "root@$STATION_IP" "$@" 2>&1 \
  | grep -v "post-quantum\|store now\|openssh.com\|DT_FLAGS_1\|__bionic_open_tzdata"; }

# Положить локальный файл на станцию: st_put local /remote/path [mode]
st_put() { ssh -o ConnectTimeout=8 -i "$STATION_KEY" "root@$STATION_IP" "cat > '$2' && chmod ${3:-644} '$2'" < "$1" 2>/dev/null; }

# Выполнить локальный shell-скрипт на станции целиком (кавычки и CR в одной строке ssh ломаются)
st_run_file() { st_put "$1" /data/local/tmp/.station1-run.sh 700 && st "sh /data/local/tmp/.station1-run.sh; rm -f /data/local/tmp/.station1-run.sh"; }
