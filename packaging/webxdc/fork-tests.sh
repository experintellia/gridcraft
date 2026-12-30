#!/usr/bin/env bash
# Runs the regression tests that pin this fork's own fixes, listed in packaging/webxdc/fork-tests.txt
# (one per line: `[cargo] <package> <exact test name>` or `node <path to test file>`; `#` comments).
#
# Usage: packaging/webxdc/fork-tests.sh [--list-only] [extra cargo test args…]
#
# It fails when a listed test no longer exists (renamed or lost in an upstream rebase) or fails,
# so a rebase is verified by running it on the rebased branch. docs/fork-patches.md says which fix
# each test pins. Every fork-only fix gets a line here in the same commit as its test.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
LIST="$ROOT/packaging/webxdc/fork-tests.txt"
LIST_ONLY=0
if [ "${1:-}" = "--list-only" ]; then LIST_ONLY=1; shift; fi
[ -f "$LIST" ] || { echo "error: $LIST missing" >&2; exit 1; }

declare -A tests_of=()
packages=()
nodes=()
n=0
while IFS= read -r line || [ -n "$line" ]; do
  line="${line%%#*}"
  read -r kind a b rest <<<"$line" || true
  [ -n "${kind:-}" ] || continue
  case "$kind" in
    cargo)
      [ -n "${b:-}" ] && [ -z "${rest:-}" ] || { echo "error: bad line in $LIST: $line" >&2; exit 1; }
      [ -n "${tests_of[$a]+x}" ] || packages+=("$a")
      tests_of[$a]="${tests_of[$a]:-} $b"
      n=$((n + 1)) ;;
    node)
      [ -n "${a:-}" ] && [ -z "${b:-}" ] || { echo "error: bad line in $LIST: $line" >&2; exit 1; }
      [ -f "$ROOT/$a" ] || { echo "MISSING node test file: $a" >&2; exit 1; }
      nodes+=("$a")
      n=$((n + 1)) ;;
    *)
      # `<package> <test>`, the cargo form without its keyword.
      [ -n "${a:-}" ] && [ -z "${b:-}" ] || { echo "error: bad line in $LIST: $line" >&2; exit 1; }
      [ -n "${tests_of[$kind]+x}" ] || packages+=("$kind")
      tests_of[$kind]="${tests_of[$kind]:-} $a"
      n=$((n + 1)) ;;
  esac
done < "$LIST"
[ "$n" -gt 0 ] || { echo "error: $LIST lists no tests" >&2; exit 1; }

cd "$ROOT"
missing=0
for p in "${packages[@]}"; do
  # Every test the package's targets hold, as `name: test`.
  listed=$(cargo test -p "$p" "$@" -- --list --format terse 2>/dev/null | sed -n 's/: test$//p' | sort -u) \
    || { echo "error: cargo test -p $p --list failed (does it build?)" >&2; cargo test -p "$p" "$@" --no-run >&2; exit 1; }
  for t in ${tests_of[$p]}; do
    grep -qxF -- "$t" <<<"$listed" || { echo "MISSING $p $t" >&2; missing=$((missing + 1)); }
  done
done
[ "$missing" -eq 0 ] || { echo "error: $missing fork regression test(s) no longer exist; restore them or update $LIST and docs/fork-patches.md" >&2; exit 1; }
echo "all $n fork regression tests exist"
[ "$LIST_ONLY" -eq 0 ] || exit 0

LOG=$(mktemp)
trap 'rm -f "$LOG"' EXIT
for p in "${packages[@]}"; do
  # shellcheck disable=SC2086 # one filter per test name
  cargo test -p "$p" "$@" -- --exact ${tests_of[$p]} 2>&1 | tee -a "$LOG"
  [ "${PIPESTATUS[0]}" -eq 0 ] || { echo "error: fork regression tests failed in $p" >&2; exit 1; }
done
# Each listed test ran and passed (an #[ignore]d one would only count as ignored).
want=$((n - ${#nodes[@]}))
passed=$(awk '/^test result: ok\. [0-9]+ passed/ { s += $4 } END { print s + 0 }' "$LOG")
[ "${passed:-0}" -eq "$want" ] || { echo "error: $want cargo tests listed, ${passed:-0} passed" >&2; exit 1; }
for f in "${nodes[@]}"; do
  node --test "$f"
done
echo "all $n fork regression tests passed"
