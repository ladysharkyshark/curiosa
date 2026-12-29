#!/usr/bin/env bash
# Tests the app in Android's emulator, without a window or sound. It needs /dev/kvm. The arguments go to
# Gradle. The pictures of the app are in `android/app/build/screenshots` after that.
# With --oldest as the first argument, it does that on the oldest Android that the app runs on.
# With --update as the first argument, also tests that an update from the last release keeps what someone has.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"

# Enter the flake's shell first, unless we are already in it.
if [[ -z ${CURIOSA_SYSTEM_IMAGE:-} ]]; then
    shell=emulator
    if [[ ${1:-} == --oldest ]]; then
        shell=emulator-oldest
        shift
    fi
    exec nix develop "..#$shell" --command ./test.sh "$@"
fi

if [[ ! -w /dev/kvm ]]; then
    echo "/dev/kvm is missing or not writable, and the emulator is unusably slow without it." >&2
    exit 1
fi

update=
if [[ ${1:-} == --update ]]; then
    shift
    update=$(git ls-remote --tags --refs origin 'v*' | sed 's#.*refs/tags/##' | sort -V | tail -n 1)
    if [[ -z $update ]]; then
        echo "There is no release to update from." >&2
        exit 1
    fi
fi

# Each version of Android has an emulator of its own. The newest one keeps the name that it always had.
name=curiosa
if [[ $CURIOSA_SYSTEM_IMAGE == *";android-34;"* ]]; then name=curiosa-oldest; fi
port=5584
# Outside the repository, so that all worktrees share one emulator.
data=${XDG_DATA_HOME:-$HOME/.local/share}/curiosa-emulator
export ANDROID_AVD_HOME=$data/avd
mkdir -p "$ANDROID_AVD_HOME"
# adb and Gradle only use this device, even when a phone is connected too.
export ANDROID_SERIAL=emulator-$port

if [[ ! -e $ANDROID_AVD_HOME/$name.ini ]]; then
    avdmanager --silent create avd --name "$name" --package "$CURIOSA_SYSTEM_IMAGE" --device pixel_7
    cat >>"$ANDROID_AVD_HOME/$name.avd/config.ini" <<-END
		hw.cpu.ncore=4
		hw.ramSize=4096
	END
fi

# Drawn by the CPU, so that it is the same everywhere.
emulator -avd "$name" -port "$port" -gpu swiftshader -no-window -no-audio -no-boot-anim -no-snapshot \
    >"$data/$name.log" 2>&1 </dev/null &
emulator=$!
trap 'kill "$emulator" 2>/dev/null || true; wait "$emulator" 2>/dev/null || true' EXIT

until [[ $(adb shell getprop sys.boot_completed 2>/dev/null) == 1 ]]; do
    if ! kill -0 "$emulator" 2>/dev/null; then
        echo "The emulator stopped:" >&2
        tail -n 20 "$data/$name.log" >&2
        exit 1
    fi
    sleep 1
done
echo "The emulator is ready after $SECONDS s."
adb logcat -G 16M

# Android would explain the first time how to leave the full screen, above the app.
adb shell settings put secure immersive_mode_confirmations confirmed
adb shell rm -f '/data/local/tmp/curiosa-*'
result=0
gradle :test:connectedSampleAndroidTest -Pabi=x86_64 "$@" || result=$?

# Runs one half of UpdateTest. `am` succeeds also when a test fails, or when none ran.
run_half() {
    local said
    said=$(adb shell am instrument -w -e update "$1" \
        -e class "io.github.ladysharkyshark.curiosa.test.UpdateTest#$1" \
        io.github.ladysharkyshark.curiosa.test/androidx.test.runner.AndroidJUnitRunner)
    echo "$said"
    [[ $said == *"OK (1 test)"* && $said != *Assumption* ]]
}

test_update() {
    local old app=io.github.ladysharkyshark.curiosa.sample apk=app/build/outputs/apk/sample/app-sample.apk
    local test_apk=test/build/outputs/apk/sample/test-sample.apk
    old=$PWD/build/update-from
    echo "Testing the update from $update."
    rm -rf "$old"
    mkdir -p "$old"
    git fetch --quiet --depth 1 origin "refs/tags/$update" || return
    git -C .. archive FETCH_HEAD | tar -x -C "$old" || return
    # So that the dependencies aren't compiled again.
    ln -s "$PWD/../target" "$old/target"
    # Out of the way, because the old version is built in the same places of `target`.
    cp "$apk" "$test_apk" build/ || return
    gradle --project-dir "$old/android" :app:assembleSample -Pabi=x86_64 || return
    adb uninstall "$app" >/dev/null || true
    adb install "$old/android/$apk" || return
    adb install -r build/test-sample.apk || return
    run_half before || return
    adb shell am force-stop "$app"
    adb install -r build/app-sample.apk || return
    run_half after || return
    echo "The update from $update keeps everything."
}
if [[ -n $update ]] && ((!result)); then
    test_update || result=$?
fi

rm -rf app/build/screenshots
mkdir -p app/build/screenshots
for picture in $(adb shell ls /data/local/tmp | tr -d '\r' | grep '^curiosa-.*png$'); do
    adb pull "/data/local/tmp/$picture" "app/build/screenshots/${picture#curiosa-}" >/dev/null || true
done
if ((result)); then
    adb logcat -d -b main -b crash -v time AndroidRuntime:E DEBUG:F TestRunner:E '*:S' | tail -n 200
fi
exit "$result"
