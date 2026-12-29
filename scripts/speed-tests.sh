#!/bin/sh
# The tests that judge how fast the app is, on a quiet computer, one at a time (AGENTS.md, End-to-end tests).
#
#   scripts/speed-tests.sh E2E_PROGRAM
#
# E2E_PROGRAM is what `cargo test -p sp-app --test e2e --no-run` prints. Run where the processor draws,
# with nothing else set but what chooses the graphics, it judges the times there by the same limits.
# Each test must pass and say a time it judged: one that skipped itself, or judged nothing, is a failure.
set -u
[ $# = 1 ] && [ -x "$1" ] || { echo "usage: $0 E2E_PROGRAM" >&2; exit 2; }
list=$(cd "$(dirname "$0")/.." && pwd)/crates/sp-app/tests/speed-tests.txt
[ -s "$list" ] || { echo "no list: $list" >&2; exit 2; }
there=$("$1" --list) || exit 2
out=$(mktemp) || exit 2
trap 'rm -f "$out"' EXIT
failed=0
for name in $(cat "$list"); do
  if ! echo "$there" | grep -qx "$name: test"; then
    # The one test only Windows has.
    case "$(uname) $name" in
      *_NT*) ;;
      *" the_first_picture_waits_for_the_audiences_window_three_seconds_at_most") echo "not on this system: $name"; continue ;;
    esac
    echo "FAILED (not in this program): $name"; failed=$((failed + 1)); continue
  fi
  SOFTPRESENTER_JUDGE_SPEED=1 "$1" --exact "$name" --nocapture > "$out" 2>&1
  code=$?
  grep -aE '^e2e: (speed judged|skipped)|^too slow:' "$out"
  if [ $code != 0 ]; then
    echo "FAILED: $name"; grep -a -A2 'panicked at' "$out"; failed=$((failed + 1))
  elif grep -qa "^e2e: skipped $name:" "$out"; then
    echo "FAILED (skipped itself, so not judged on this computer): $name"; failed=$((failed + 1))
  elif ! grep -qa "^e2e: speed judged: $name:" "$out"; then
    echo "FAILED (judged nothing): $name"; failed=$((failed + 1))
  else
    echo "passed: $name"
  fi
done
echo "speed tests: $failed failed"
[ "$failed" = 0 ]
