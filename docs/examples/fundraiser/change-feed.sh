#!/bin/sh
# Changes feed.json every few seconds, as a fundraiser's server would: the total goes up, and
# the testimonial and the prayer needs change. SoftPresenter's `file` source reads it again
# each time. Stop it with Ctrl-C.
#
#   ./change-feed.sh [FEED]      (FEED: feed.json beside this script if not given)
#   EVERY=2 ./change-feed.sh     (seconds between changes; 4 if not given)
set -eu
here=$(cd "$(dirname "$0")" && pwd)
feed=${1:-"$here/feed.json"}
goal=50000
raised=15200
step=0
while :; do
  step=$((step + 1))
  raised=$((raised + 300 + (step * 137) % 900))
  if [ "$raised" -gt "$goal" ]; then raised=$goal; fi
  percent=$((raised * 100 / goal))
  case $((step % 3)) in
    0) name="Ann"; photo="ann.png"; body="The food bank kept my family going this winter." ;;
    1) name="Ben"; photo="ben.png"; body="I found friends here the week we moved to town." ;;
    *) name="Cara"; photo="cara.png"; body="The youth camp changed how I see my future." ;;
  esac
  case $((step % 2)) in
    0) needs='{ "text": "Healing for Sam after his operation" }, { "text": "A new job for Lee" }' ;;
    *) needs='{ "text": "Safe travel for the youth team" }, { "text": "Comfort for the Okafor family" }' ;;
  esac
  # Written beside it and moved into place, so the source never reads half a file.
  cat > "$feed.tmp" <<JSON
{
  "fundraiser": { "raised": $raised, "goal": $goal, "percent": $percent },
  "testimonial": { "name": "$name", "photo": "$photo", "body": "$body" },
  "needs": [ $needs ]
}
JSON
  mv "$feed.tmp" "$feed"
  printf 'raised %s of %s (%s%%), testimonial from %s\n' "$raised" "$goal" "$percent" "$name"
  sleep "${EVERY:-4}"
done
