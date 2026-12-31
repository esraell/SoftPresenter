#!/bin/sh
# The tests that judge how fast the app is, on a quiet computer, one at a time (AGENTS.md, End-to-end tests).
#
#   scripts/speed-tests.sh E2E_PROGRAM
#
# E2E_PROGRAM is what `cargo test -p sp-app --test e2e --no-run` prints. Run where the processor draws,
# with nothing else set but what chooses the graphics, it judges the times there by the same limits.
# Each test passes, fails, or is NOT JUDGED here: it said itself what this computer lacks. The last line
# names those, for another computer to judge. One that judged nothing and gave no reason has failed.
set -u
[ $# = 1 ] && [ -x "$1" ] || { echo "usage: $0 E2E_PROGRAM" >&2; exit 2; }
list=$(cd "$(dirname "$0")/.." && pwd)/crates/sp-app/tests/speed-tests.txt
[ -s "$list" ] || { echo "no list: $list" >&2; exit 2; }
there=$("$1" --list) || exit 2
out=$(mktemp) || exit 2
trap 'rm -f "$out"' EXIT
passed=0 failed=0 not_judged=0 names=
not_judged() {
  echo "NOT JUDGED here ($2): $1"
  not_judged=$((not_judged + 1)); names="${names:+$names; }$1 ($2)"
}
for name in $(cat "$list"); do
  if ! echo "$there" | grep -qx "$name: test"; then
    # The one test only Windows has.
    case "$(uname) $name" in
      *_NT*) ;;
      *" the_first_picture_waits_for_the_audiences_window_three_seconds_at_most") not_judged "$name" "only on Windows"; continue ;;
    esac
    echo "FAILED (not in this program): $name"; failed=$((failed + 1)); continue
  fi
  SOFTPRESENTER_JUDGE_SPEED=1 "$1" --exact "$name" --nocapture > "$out" 2>&1
  code=$?
  grep -aE '^e2e: (speed judged|skipped)|^too slow:' "$out"
  why=$(sed -n "s/^e2e: skipped $name: //p" "$out" | head -n 1)
  if [ $code != 0 ]; then
    echo "FAILED: $name"; grep -a -A2 'panicked at' "$out"; failed=$((failed + 1))
  elif [ -n "$why" ]; then
    not_judged "$name" "$why"
  elif ! grep -qa "^e2e: speed judged: $name:" "$out"; then
    echo "FAILED (judged nothing, and said no reason): $name"; failed=$((failed + 1))
  else
    echo "passed: $name"; passed=$((passed + 1))
  fi
done
# A computer that could judge none of them has no verdict to give.
[ "$passed" = 0 ] && [ "$failed" = 0 ] && { echo "FAILED: not one was judged here"; failed=1; }
echo "speed tests: $passed passed, $failed failed, $not_judged not judged here${names:+: $names}"
[ "$failed" = 0 ]
