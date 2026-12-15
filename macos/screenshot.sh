#!/usr/bin/env bash
# Take a screenshot of the running app for a proof.
#
#   macos/screenshot.sh menu FILE      the open status item
#   macos/screenshot.sh window FILE    the load window, opened by `Load`
#
# It captures the area of the menu or the window, not the whole screen, so
# the picture holds little else that was on the desktop.
#
# The terminal that runs this needs the Screen Recording permission, and
# Accessibility to open the menu. The Mac has to be unlocked with its
# display awake. See docs/spec/desktop.md "Screenshots".
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "${HERE}/.." && pwd)"
APP="${ROOT}/target/Kluge.app"
MARGIN=6

what="${1:-}"
out="${2:-}"
if { [ "${what}" != "menu" ] && [ "${what}" != "window" ]; } || [ -z "${out}" ]; then
  echo "usage: macos/screenshot.sh menu|window FILE" >&2
  exit 2
fi

if [ ! -d "${APP}" ]; then
  echo "${APP} is not built. Run macos/build.sh." >&2
  exit 1
fi
# Read each answer whole first. A `grep -q` that stops early would fail
# the pipe under `pipefail`.
session="$(ioreg -n Root -d1)"
display="$(pmset -g powerstate IODisplayWrangler)"
if grep -q '"CGSSessionScreenIsLocked"=Yes' <<<"${session}"; then
  echo "The Mac is locked. Unlock it and run this again." >&2
  exit 1
fi
state="$(awk '$1 == "IODisplayWrangler" { print $2 }' <<<"${display}")"
if [ "${state:-0}" -lt 4 ]; then
  echo "The display is asleep. Wake it and run this again." >&2
  exit 1
fi

ask() {
  osascript -e "tell application \"System Events\" to tell process \"KlugeMenu\" to $1"
}

if ! pgrep -qf "${APP}/Contents/MacOS/KlugeMenu"; then
  open "${APP}"
fi
# The item starts as `kluge 0`. Wait until it shows what `kluge menu` says.
title=""
want=""
for _ in $(seq 1 30); do
  want="$("${APP}/Contents/MacOS/kluge" menu | head -1)"
  title="$(ask 'get title of menu bar item 1 of menu bar 1' 2>/dev/null || true)"
  [ -n "${title}" ] && [ "${title}" = "${want}" ] && break
  sleep 0.5
done
if [ -z "${title}" ] || [ "${title}" != "${want}" ]; then
  echo "The status item says '${title}', not '${want}'. Is Accessibility allowed for this terminal?" >&2
  exit 1
fi

# A click on a status item does not return until its menu closes.
ask 'click menu bar item 1 of menu bar 1' >/dev/null 2>&1 &
click=$!
sleep 1.5
if [ "${what}" = "menu" ]; then
  # An open status menu is not in the accessibility tree, so its size is
  # worked out from the item's place and the number of rows `kluge menu`
  # prints: 22 points a row, 7 a letter, and room for the rule, `Load`, and `Quit`.
  item="$(ask 'get {position, size} of menu bar item 1 of menu bar 1')"
  text="$("${APP}/Contents/MacOS/kluge" menu)"
  rows="$(wc -l <<<"${text}" | tr -d ' ')"
  widest="$(awk '{ if (length($0) > w) w = length($0) } END { print w + 0 }' <<<"${text}")"
  box="$(tr -d ' ' <<<"${item}" | awk -F, -v m="${MARGIN}" -v rows="${rows}" -v widest="${widest}" '
    { L = ($1 - m < 0) ? 0 : $1 - m; T = ($2 < 0) ? 0 : $2
      printf "%d,%d,%d,%d", L, T, widest * 7 + 50 + 2 * m, $4 + rows * 22 + 52 + m }')"
else
  # The runs are not choosable, so Down lands on `Load`.
  osascript -e 'tell application "System Events"' -e 'key code 125' -e 'delay 0.3' -e 'key code 36' -e 'end tell'
  # The window, and a moment for its first read.
  for _ in $(seq 1 20); do
    frame="$(osascript -e 'tell application "System Events" to tell process "kluge-desk" to get {position, size} of window 1' 2>/dev/null || true)"
    [ -n "${frame}" ] && break
    sleep 0.5
  done
  if [ -z "${frame}" ]; then
    echo "Load did not open a window." >&2
    exit 1
  fi
  sleep 4
  osascript -e 'tell application "System Events" to set frontmost of process "kluge-desk" to true'
  sleep 0.5
  box="$(tr -d ' ' <<<"${frame}")"
fi
status=0
screencapture -x -R "${box}" "${out}" || status=$?
if [ "${what}" = "menu" ]; then
  osascript -e 'tell application "System Events" to key code 53' >/dev/null 2>&1 || true
fi
wait "${click}" 2>/dev/null || true
if [ "${status}" -ne 0 ] || [ ! -s "${out}" ]; then
  echo "screencapture failed. Is Screen Recording allowed for this terminal?" >&2
  exit 1
fi

# A terminal without the permission gets a picture that is one flat colour.
probe="$(mktemp -d)/probe.bmp"
sips -s format bmp -z 8 8 "${out}" --out "${probe}" >/dev/null
colours="$(tail -c 192 "${probe}" | od -An -v -tu1 | tr -s ' ' '\n' | sort -u | grep -c . || true)"
if [ "${colours}" -le 2 ]; then
  echo "${out} is one flat colour. Is Screen Recording allowed for this terminal?" >&2
  exit 1
fi
echo "wrote ${out} (${box})"
