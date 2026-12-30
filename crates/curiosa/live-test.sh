#!/usr/bin/env bash
# Uses the installed app with the real sites, in a compositor without a screen and without sound:
#
#   nix develop .#ci --command crates/curiosa/live-test.sh "$(nix build --print-out-paths)/bin/curiosa"
#
# It searches, scrolls, and plays the first videos of the results, which are from both sites. It prints
# what the sites answered and how the videos played, without titles and addresses. With SCREENSHOTS set
# to a folder, it also saves pictures there.
#
# With `--home` as a second argument, it only opens each of the three lists of the start page once.
set -euo pipefail
app=$1
words=${2:-kiss}

folder=$(mktemp -d)
trap 'kill $(jobs -p) 2>/dev/null || true; wait 2>/dev/null || true; rm -rf "${folder:?}"' EXIT
cat > "$folder/niri.kdl" <<'NIRI'
output "winit" { scale 1.25; }
hotkey-overlay { skip-at-startup; }
animations { off; }
layout { gaps 0; focus-ring { off; }; default-column-width { proportion 1.0; }; }
gestures { hot-corners { off; }; }
prefer-no-csd
NIRI

# Nothing of the session around it can be reached, so nothing appears or makes a sound there.
unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET NIRI_SOCKET PIPEWIRE_REMOTE DBUS_SESSION_BUS_ADDRESS
# It also has a library of its own, so that it adds nothing to the real history.
export XDG_DATA_HOME=$folder/data
export XDG_RUNTIME_DIR=$folder PULSE_SERVER=unix:/nonexistent
export GST_PLUGIN_FEATURE_RANK=pulsesink:NONE,pipewiresink:NONE,alsasink:NONE,openalsink:NONE,jackaudiosink:NONE,osssink:NONE,oss4sink:NONE
# The compositor draws on the CPU, and cannot use buffers from a real GPU.
export LIBGL_ALWAYS_SOFTWARE=1 VK_LOADER_DRIVERS_SELECT='*lvp*' LIBVA_DRIVER_NAME=none

wait_for() { for _ in $(seq 200); do [ -S "$folder/$1" ] && return; sleep 0.1; done; echo "no $1"; exit 1; }
weston --backend=headless --renderer=gl --socket=wayland-test --idle-time=0 --debug --shell=kiosk \
  --width=1600 --height=1000 > "$folder/weston.log" 2>&1 &
wait_for wayland-test
WAYLAND_DISPLAY=wayland-test niri --config="$folder/niri.kdl" > "$folder/niri.log" 2>&1 &
wait_for wayland-1

export WAYLAND_DISPLAY=wayland-1
arguments=("$words")
if [ "$words" = --home ]; then arguments=(); fi
RUST_LOG=curiosa=info "$app" "${arguments[@]}" 2> >(grep --line-buffered ' curiosa' >&2) &
app=$!

step() {
  echo "== $1" >&2
  if [ -n "${SCREENSHOTS:-}" ]; then
    (cd "$folder" && WAYLAND_DISPLAY=wayland-test weston-screenshooter > /dev/null 2>&1 \
      && mv ./*.png "$SCREENSHOTS/$1.png")
  fi
  kill -0 $app || { echo "the app stopped"; exit 1; }
}
point() { wlrctl pointer move -9999 -9999; wlrctl pointer move "$1" "$2"; }
click() { point "$1" "$2"; wlrctl pointer click left; }

# A new app first asks whether someone is an adult. The button is the last but one.
sleep 3; step welcome
wtype -M shift -k Tab -s 100 -k Tab -m shift -s 100 -k Return

if [ "$words" = --home ]; then
  sleep 15; step recommended
  click 461 94
  sleep 15; step popular
  click 559 94
  sleep 15; step new
  exit
fi

sleep 12; step results
point 600 400
for _ in $(seq 30); do wlrctl pointer scroll 400 0; sleep 0.1; done
sleep 6; step scrolled
for _ in $(seq 40); do wlrctl pointer scroll -400 0; done
sleep 1
# The first cards take turns between the sites.
for column in 1 2 3; do
  point $((column * 349 + 45)) 220
  sleep 8; step "preview-$column"
done
for column in 1 2; do
  click $((column * 349 + 45)) 220
  sleep 25; step "video-$column"
  # Subscribes, which looks at the creator's videos.
  wtype s
  sleep 8; step "subscribed-$column"
  wtype -k Right -k Right -k Right
  sleep 15; step "video-$column-later"
  wtype f
  sleep 3; step "video-$column-fullscreen"
  wtype -k Escape
  sleep 1
  wtype -k Escape
  sleep 2; step "back-$column"
done
