# Защита выкатки: сборка и выкатка на Станцию 1 только из чистой, запушенной, полной ветки station1-integration.
# Подключается из build-android.sh, push-core.sh, deploy.sh:  . "$(dirname "$0")/guard.sh"; guard_check
# Аварийный обход: STATION_FORCE=1 (печатает предупреждение, в DEPLOYED_COMMIT пишется пометка forced).
# Правила: docs/station1-harness/RULES.md, раздел «Выкатка».
GUARD_ROOT="${REPO_ROOT:-$(git rev-parse --show-toplevel)}"
GUARD_DIR="$GUARD_ROOT/scripts/station1"
GUARD_BRANCH=station1-integration
GUARD_REMOTE=fork

guard_fail() { # accumulate problem
  GUARD_PROBLEMS="${GUARD_PROBLEMS:-}  - $1
"
}

guard_check() {
  GUARD_PROBLEMS=""
  cd "$GUARD_ROOT"
  _br=$(git symbolic-ref --short -q HEAD || echo "(detached)")
  [ "$_br" = "$GUARD_BRANCH" ] || guard_fail "ветка «$_br», а выкатывать можно только $GUARD_BRANCH"

  # чистое дерево: tracked и untracked, кроме build/ (игнорируемое git и так не видит)
  _dirty=$(git status --porcelain --untracked-files=all | grep -v -E '^.. build/' || true)
  [ -z "$_dirty" ] || guard_fail "рабочее дерево не чистое (закоммитьте или уберите):
$(printf '%s\n' "$_dirty" | head -8 | sed 's/^/      /')"

  if git fetch -q "$GUARD_REMOTE" 2>/dev/null; then
    _head=$(git rev-parse HEAD)
    _rem=$(git rev-parse -q --verify "refs/remotes/$GUARD_REMOTE/$GUARD_BRANCH" || true)
    if [ -z "$_rem" ]; then guard_fail "нет $GUARD_REMOTE/$GUARD_BRANCH"
    elif [ "$_head" != "$_rem" ]; then
      if git merge-base --is-ancestor "$_head" "$_rem"; then
        guard_fail "ветка отстаёт от $GUARD_REMOTE/$GUARD_BRANCH ($(git rev-list --count "$_head..$_rem") коммитов): git pull $GUARD_REMOTE $GUARD_BRANCH"
      elif git merge-base --is-ancestor "$_rem" "$_head"; then
        guard_fail "HEAD не запушен ($(git rev-list --count "$_rem..$_head") коммитов): git push $GUARD_REMOTE $GUARD_BRANCH"
      else
        guard_fail "ветка разошлась с $GUARD_REMOTE/$GUARD_BRANCH: влейте её и запушьте"
      fi
    fi
    # PR-ветки и ветки рабочих деревьев, чьи патчи не влиты
    _allowed=$(sed 's/#.*//' "$GUARD_DIR/ALLOWED_UNMERGED" | awk 'NF{print $1}')
    _refs=$(git for-each-ref --format='%(refname:short)' "refs/remotes/$GUARD_REMOTE/" | sed "s|^$GUARD_REMOTE/||" | grep -v -E "^(HEAD|main|$GUARD_BRANCH|$GUARD_REMOTE)$" || true)
    _refs="$_refs
$(git worktree list --porcelain | sed -n 's|^branch refs/heads/||p' | grep -v "^$GUARD_BRANCH$" || true)"
    for _b in $(printf '%s\n' "$_refs" | sort -u); do
      printf '%s\n' "$_allowed" | grep -qx -- "$_b" && continue
      for _r in "refs/remotes/$GUARD_REMOTE/$_b" "refs/heads/$_b"; do
        git rev-parse -q --verify "$_r" >/dev/null || continue
        _n=$(git cherry HEAD "$_r" | grep -c '^+' || true)
        [ "${_n:-0}" -eq 0 ] || guard_fail "в ветке ${_r#refs/} $_n коммит(ов) не влито (git merge ${_r#refs/remotes/}); если так и задумано, добавьте в ALLOWED_UNMERGED с причиной"
      done
    done
  else
    guard_fail "не удалось git fetch $GUARD_REMOTE (нет сети?): нечем сверить запушенность"
  fi

  if [ -n "$GUARD_PROBLEMS" ]; then
    if [ "${STATION_FORCE:-}" = "1" ]; then
      echo "!!! STATION_FORCE=1: защита обойдена, несмотря на:" >&2
      printf '%s' "$GUARD_PROBLEMS" >&2
      GUARD_FORCED=1
    else
      echo "ОТКАЗ: выкатка/сборка для выкатки запрещена:" >&2
      printf '%s' "$GUARD_PROBLEMS" >&2
      echo "Исправьте причины. Аварийно: STATION_FORCE=1 (только осознанно, см. RULES.md)." >&2
      exit 1
    fi
  fi
  GUARD_COMMIT=$(git rev-parse HEAD)
  GUARD_FORCED="${GUARD_FORCED:-0}"
}

# Проверка сборки: BUILD_COMMIT рядом с файлом должен равняться HEAD. Использование: guard_check_build <каталог сборки>
guard_check_build() {
  _bc=$(cut -d' ' -f1 "$1/BUILD_COMMIT" 2>/dev/null || true)
  if [ -z "$_bc" ]; then _msg="нет $1/BUILD_COMMIT (собрано не через build-android.sh)"
  elif [ "$_bc" != "$GUARD_COMMIT" ]; then _msg="сборка от коммита ${_bc%"${_bc#???????}"}, а HEAD ${GUARD_COMMIT%"${GUARD_COMMIT#???????}"}: пересоберите build-android.sh"
  else return 0; fi
  if [ "${STATION_FORCE:-}" = "1" ]; then echo "!!! STATION_FORCE=1: $_msg" >&2; GUARD_FORCED=1
  else echo "ОТКАЗ: $_msg" >&2; exit 1; fi
}

# Записать на Станцию, какой коммит выкачен (нужен lib.sh: st_put). Файл /data/opt/jarvisd/DEPLOYED_COMMIT
guard_record_deploy() {
  _f=/private/tmp/station1-deployed.$$
  printf '%s %s %s%s\n' "$GUARD_COMMIT" "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$(git -C "$GUARD_ROOT" symbolic-ref --short -q HEAD || echo detached)" "$([ "$GUARD_FORCED" = 1 ] && echo ' forced')" > "$_f"
  st_put "$_f" /data/opt/jarvisd/DEPLOYED_COMMIT 644 && echo "записал DEPLOYED_COMMIT: $(cut -c1-7 "$_f")" || echo "не удалось записать DEPLOYED_COMMIT"
  rm -f "$_f"
}
