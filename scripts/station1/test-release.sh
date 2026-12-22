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
cmd=\$(printf '%s' "\$cmd" | sed -e 's|/data/opt/jarvisd|$D|g' -e 's|/data/local/tmp|$ST/tmp|g')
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
cp "$SRC"/*.sh "$SRC/ALLOWED_UNMERGED" "$REPO/scripts/station1/"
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
cp "$REPO/scripts/station1/remote-swap.sh" "$D/swap.sh"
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

echo "итого: прошло $PASSED, ошибок $FAILED"
[ "$FAILED" = 0 ]
