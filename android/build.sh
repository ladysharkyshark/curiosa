#!/usr/bin/env bash
# Builds the Android app, for example `android/build.sh :app:assembleRelease`. The arguments go to
# Gradle. `:app:installRelease` also puts it on the phone that is connected through adb.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"

# Enter the flake's shell first, unless we are already in it.
if [[ -z ${CURIOSA_ANDROID_SHELL:-} ]]; then
    exec nix develop ..#android --command ./build.sh "$@"
fi

exec gradle "$@"
