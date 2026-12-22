#!/bin/sh
# Проверка выкатки на заглушках: без колонки, сети и сборки. «Станция» — временный каталог на этом компьютере,
# ssh и curl подменены, защита guard.sh настоящая (временный репозиторий с «форком»).
# Использование: scripts/station1/test-release.sh
set -eu
SRC="$(cd "$(dirname "$0")" && pwd)"
TMP=$(mktemp -d); trap 'rm -rf "$TMP"; pkill -f "$TMP/" 2>/dev/null || true' EXIT
TMP=$(cd "$TMP" && pwd -P)
FAILED=0; PASSED=0
ok() { PASSED=$((PASSED + 1)); echo "  ok: $1"; }
bad() { FAILED=$((FAILED + 1)); echo "  ОШИБКА: $1"; sed 's/^/      /' "$TMP/out" | tail -15; }
check() { _name=$1; shift; if "$@"; then ok "$_name"; else bad "$_name"; fi; }

ST="$TMP/station"; D="$ST/data"; R="$ST/run"
mkdir -p "$D" "$R" "$ST/tmp" "$TMP/bin" "$TMP/home/.cargo"
: > "$TMP/home/.cargo/env"

# «busybox»: те же команды этого компьютера
cat > "$TMP/bin/bb" <<'EOF'
#!/bin/sh
c=$1; shift
case "$c" in sha256sum) exec shasum -a 256 "$@";; *) exec "$c" "$@";; esac
EOF
# ssh: последний аргумент — команда; пути станции переносятся во временный каталог
cat > "$TMP/bin/ssh" <<EOF
#!/bin/sh
for a; do cmd=\$a; done
cmd=\$(printf '%s' "\$cmd" | sed -e 's|/data/opt/jarvisd|$D|g' -e 's|/data/local/tmp|$ST/tmp|g' -e 's|/system/bin/busybox-smp|$TMP/bin/bb|g')
JARVIS_DIR="$D" JARVIS_RUN="$R" BB="$TMP/bin/bb" JARVIS_WAIT=4 JARVIS_STABLE=2 sh -c "\$cmd"
EOF
# curl: /healthz отвечает, если «ядро» запущено и панель в нём не «зависла»
cat > "$TMP/bin/curl" <<EOF
#!/bin/sh
p=\$(cat "$R/jarvisd.pid" 2>/dev/null) || exit 7
kill -0 "\$p" 2>/dev/null || exit 7
grep -q hung "$R/running" 2>/dev/null && exit 28
echo '{"ready":true,"mic":true,"version":"test"}'
EOF
chmod +x "$TMP/bin/bb" "$TMP/bin/ssh" "$TMP/bin/curl"

# jarvisd.sh «станции»: поведение задаёт содержимое файла ядра
cat > "$D/jarvisd.sh" <<EOF
#!/bin/sh
kill "\$(cat "$R/jarvisd.pid" 2>/dev/null)" 2>/dev/null
rm -f "$R/jarvisd.pid" "$R/rust.ready"
cp "$D/jarvisd" "$R/running"
echo restart >> "$R/restarts"
grep -q nostart "$D/jarvisd" && exit 0
sleep 60 >/dev/null 2>&1 &
p=\$!
ln -sf "\$0" "$R/last"
echo \$p > "$R/jarvisd.pid"
grep -q noready "$D/jarvisd" || echo "\$p test" > "$R/rust.ready"
if grep -q crash "$D/jarvisd"; then (sleep 1; kill \$p) >/dev/null 2>&1 & fi
EOF
printf '#!/bin/sh\n' > "$D/jarvis-supervisor"; chmod +x "$D/jarvis-supervisor" "$D/jarvisd.sh"

# временный репозиторий на ветке station1-integration с «форком» — защита должна пропустить его сама
REPO="$TMP/repo"
mkdir -p "$REPO/scripts/station1" "$REPO/jarvis"
cp "$SRC"/*.sh "$SRC/plugin-index.py" "$SRC/ALLOWED_UNMERGED" "$REPO/scripts/station1/"
printf 'version = "9.9.9"\n' > "$REPO/jarvis/Cargo.toml"
cat > "$REPO/build.sh" <<'EOF'
mkdir -p build/release
printf '%s\n' "${FAKE_BUILD:-good-release}" > build/release/jarvisd-android-arm64
EOF
printf 'build/\n' > "$REPO/.gitignore"
g() { git -C "$REPO" -c user.name=test -c user.email=test@example.org -c commit.gpgsign=false "$@"; }
git init -q --bare "$TMP/fork.git"
g init -q; g symbolic-ref HEAD refs/heads/station1-integration
g add -A; g commit -q -m test; g remote add fork "$TMP/fork.git"; g push -q fork station1-integration

run() { env PATH="$TMP/bin:$PATH" HOME="$TMP/home" STATION_IP=192.0.2.1 STATION_KEY=/dev/null JARVIS_HTTP_TRIES=3 "$@" > "$TMP/out" 2>&1; }
core() { printf '%s\n' "$1" > "$D/jarvisd"; rm -f "$D/jarvisd.prev" "$D/DEPLOYED_COMMIT"; : > "$R/restarts"; sh "$D/jarvisd.sh"; : > "$R/restarts"; }
is() { [ "$(cat "$1" 2>/dev/null)" = "$2" ]; }
says() { grep -q "$1" "$TMP/out"; }
restarts() { [ "$(wc -l < "$R/restarts" | tr -d ' ')" = "$1" ]; }
release() { run env FAKE_BUILD="$1" sh "$REPO/scripts/station1/release.sh"; }

echo "удачная выкатка"
core old
check "release.sh завершается успешно" release good-v2
check "на станции новая сборка" is "$D/jarvisd" good-v2
check "прежняя сохранена" is "$D/jarvisd.prev" old
check "записан DEPLOYED_COMMIT" test -s "$D/DEPLOYED_COMMIT"

for case in noready nostart crash hung; do
  echo "новая сборка: $case"
  core old
  if release "$case"; then bad "release.sh должен вернуть ошибку"; else ok "release.sh вернул ошибку"; fi
  check "вернулась прежняя сборка" is "$D/jarvisd" old
  check "прежняя запущена" is "$R/running" old
  check "сказано про откат" says "откат"
  check "DEPLOYED_COMMIT не записан" test ! -e "$D/DEPLOYED_COMMIT"
done

echo "та же сборка"
core good-same
check "успех без перезапуска" release good-same
check "перезапусков нет" restarts 0

echo "битая передача"
core old
printf 'good-v3\n' > "$TMP/swap.bin"
cat "$REPO/scripts/station1/remote-lib.sh" "$REPO/scripts/station1/remote-swap.sh" > "$D/swap.sh"
printf 'good-v3 broken\n' > "$D/jarvisd.new"
JARVIS_DIR="$D" JARVIS_RUN="$R" BB="$TMP/bin/bb" sh "$D/swap.sh" swap deadbeef > "$TMP/out" 2>&1 || true
check "сумма не совпала: ничего не менял" is "$D/jarvisd" old
check "результат bad-sum" says "RESULT=bad-sum"

echo "джарвис выключен"
core old; : > "$D/disabled"
if release good-v4; then bad "должен отказаться"; else ok "отказ"; fi
check "ядро не тронуто" is "$D/jarvisd" old
rm -f "$D/disabled"

echo "защита не ослаблена"
core old; : > "$REPO/dirty"
if release good-v5; then bad "грязное дерево должно останавливать выкатку"; else ok "грязное дерево: отказ"; fi
check "ядро не тронуто" is "$D/jarvisd" old
rm -f "$REPO/dirty"
g commit -q --allow-empty -m unpushed
if release good-v5; then bad "незапушенный HEAD должен останавливать выкатку"; else ok "незапушенный HEAD: отказ"; fi
g push -q fork station1-integration

echo "плагин: обновление одной командой"
P="$D/plugins/homeassistant"; PROC="$ST/proc"
plugin_setup() { rm -rf "$P" "$PROC" "$D/plugin-prev"; mkdir -p "$P" "$PROC"; printf 'old-plugin\n' > "$P/plugin"; printf '{"v":1}\n' > "$P/plugin.json"; echo secret > "$P/data.json"; }
# перезапуск ядра поднимает и процесс плагина, если файл не «dies»
cat >> "$D/jarvisd.sh" <<EOF
rm -rf "$PROC"; mkdir -p "$PROC"
if [ -f "$P/plugin" ] && ! grep -q dies "$P/plugin" && [ ! -f "$ST/plugin-off" ]; then
  mkdir -p "$PROC/4242"; ln -s "$P/plugin" "$PROC/4242/exe"
fi
exit 0
EOF
pack() { # содержимое файла plugin [коммит сборки]
  _d=$(mktemp -d "$TMP/pkg.XXXXXX"); mkdir -p "$REPO/build/release"
  printf '%s\n' "$1" > "$_d/plugin"; printf '{"v":2}\n' > "$_d/plugin.json"
  rm -f "$REPO/build/release/plugin-homeassistant-android-arm64.zip"
  (cd "$_d" && zip -q "$REPO/build/release/plugin-homeassistant-android-arm64.zip" plugin plugin.json)
  printf '%s forced=0\n' "${2:-$(g rev-parse HEAD)}" > "$REPO/build/release/plugin-homeassistant.BUILD_COMMIT"
}
push() { run env JARVIS_PROC="$PROC" sh "$REPO/scripts/station1/push-plugin.sh" homeassistant "${1:---no-build}"; }

core old; plugin_setup; sh "$D/jarvisd.sh"; pack new-plugin
check "обновление успешно" push
check "новый файл" is "$P/plugin" new-plugin
check "новый манифест" is "$P/plugin.json" '{"v":2}'
check "прежний сохранён" is "$D/plugin-prev/homeassistant/plugin" old-plugin
check "данные не тронуты" is "$P/data.json" secret
check "временных файлов нет" test ! -e "$D/plugin-homeassistant.new"

check "откат по просьбе" push --rollback
check "вернулась прежняя" is "$P/plugin" old-plugin

core old; plugin_setup; sh "$D/jarvisd.sh"; pack dies-plugin
if push; then bad "падающий плагин должен откатываться"; else ok "ошибка при падающем плагине"; fi
check "откат файла" is "$P/plugin" old-plugin
check "откат манифеста" is "$P/plugin.json" '{"v":1}'

core old; plugin_setup; : > "$ST/plugin-off"; sh "$D/jarvisd.sh"; pack new-plugin
check "выключенный плагин обновляется" push
check "файл заменён" is "$P/plugin" new-plugin
rm -f "$ST/plugin-off"

core old; rm -rf "$P"; pack new-plugin
if push; then bad "неустановленный плагин: должен быть отказ"; else ok "неустановленный плагин: отказ"; fi
check "ничего не создано" test ! -e "$P"

core old; plugin_setup; sh "$D/jarvisd.sh"; pack new-plugin deadbeefdeadbeef
if push; then bad "пакет чужого коммита должен отклоняться"; else ok "пакет чужого коммита: отказ"; fi
check "плагин не тронут" is "$P/plugin" old-plugin

echo "каталог плагинов: подготовка без выкладки"
printf '#!/bin/sh\necho "$@" >> "%s/gh.log"\n' "$ST" > "$TMP/bin/gh"; chmod +x "$TMP/bin/gh"
rm -rf "$REPO/build/release"; mkdir -p "$REPO/build/release"
_d=$(mktemp -d "$TMP/pkg.XXXXXX"); printf 'bin\n' > "$_d/plugin"
printf '{"arch":"android-arm64","id":"vpn","name":"VPN","version":"0.3.9","kind":"rust","category":"system","main":"plugin","api":1}\n' > "$_d/plugin.json"
(cd "$_d" && zip -q "$REPO/build/release/plugin-vpn-android-arm64.zip" plugin plugin.json)
check "подготовка" run sh "$REPO/scripts/station1/publish-plugins.sh" --no-build
R="$REPO/build/release/plugins-release"
check "каталог" python3 -I -c 'import json,sys; p=json.load(open(sys.argv[1]))["plugins"]; assert p[0]["id"]=="vpn" and p[0]["size"]>0 and "main" not in p[0]' "$R/index.json"
check "сумма пакета" sh -c "cd '$R' && shasum -a 256 -c SHA256SUMS"
check "без --upload наружу ничего" test ! -e "$ST/gh.log"
upload() { run env FORK_REPO=someone/YaJarvis sh "$REPO/scripts/station1/publish-plugins.sh" --no-build --upload; }
printf 'deadbeefdeadbeef forced=0\n' > "$REPO/build/release/plugin-vpn.BUILD_COMMIT"
if upload; then bad "пакет чужого коммита не выкладывается"; else ok "пакет чужого коммита не выкладывается"; fi
check "наружу по-прежнему ничего" test ! -e "$ST/gh.log"
printf '%s forced=0\n' "$(g rev-parse HEAD)" > "$REPO/build/release/plugin-vpn.BUILD_COMMIT"
check "выкладка с --upload" upload
check "выложен каталог и суммы" sh -c "grep -q 'index.json.*SHA256SUMS' '$ST/gh.log'"

echo "журнал одной командой"
pull() { rm -f "$ST/log.txt"; run sh "$REPO/scripts/station1/pull-logs.sh" "$ST/log.txt"; }
core old
if pull; then bad "старое ядро не запускаем: должен быть отказ"; else ok "старое ядро не запускаем"; fi
check "файла нет" test ! -e "$ST/log.txt"
printf '#!/bin/sh\necho "журнал: $*"\n' > "$D/jarvisd"; chmod +x "$D/jarvisd"
if pull; then bad "без команды logs-export: отказ"; else ok "без команды logs-export: отказ"; fi
printf '#!/bin/sh\necho "журнал: $*"\n# jarvis-logs-export-v1\n' > "$D/jarvisd"
check "журнал получен" pull
check "вызвана нужная команда" grep -q "журнал: logs-export -data $D" "$ST/log.txt"
check "файл только для владельца" sh -c "ls -l '$ST/log.txt' | grep -q '^-rw-------'"
check "временного файла нет" test ! -e "$ST/log.txt.part"

echo "итого: прошло $PASSED, ошибок $FAILED"
[ "$FAILED" = 0 ]
