#!/usr/bin/env bash
# Signs the Android app for a release: release/sign.sh UNSIGNED.apk SIGNED.apk
#
# Takes the key as Base64 from SIGNING_KEY, its password from SIGNING_KEY_PASSWORD, and the SHA-256
# fingerprint that its certificate must have from CERTIFICATE. release/make-key.sh gives them to GitHub.
set -euo pipefail
unsigned=$1
signed=$2

if [[ -z ${SIGNING_KEY:-} || -z ${SIGNING_KEY_PASSWORD:-} || -z ${CERTIFICATE:-} ]]; then
    echo "There is no key to sign with. docs/releasing.md says how to make it. After that, run this job again." >&2
    exit 1
fi

tools=$(find "$ANDROID_HOME/build-tools" -mindepth 1 -maxdepth 1 | sort -V | tail -n 1)
version=$("$(dirname "${BASH_SOURCE[0]}")/version.sh")
# Whether we got the app and version that this is about.
about=$("$tools/aapt2" dump badging "$unsigned")
about=${about%%$'\n'*}
if [[ $about != "package: name='io.github.ladysharkyshark.curiosa' "*" versionName='$version' "* ]]; then
    echo "This isn't version $version of the app: $about" >&2
    exit 1
fi

key=$(mktemp)
trap 'rm -f "$key"' EXIT
base64 --decode <<<"$SIGNING_KEY" >"$key"
"$tools/apksigner" sign --ks "$key" --ks-type PKCS12 --ks-key-alias curiosa \
    --ks-pass env:SIGNING_KEY_PASSWORD --out "$signed" "$unsigned"

# Phones refuse updates that are signed with another key.
certificates=$("$tools/apksigner" verify --print-certs "$signed")
if ! grep -qiF "SHA-256 digest: $CERTIFICATE" <<<"$certificates"; then
    echo "The app is signed with another key than expected:" >&2
    echo "$certificates" >&2
    exit 1
fi
sha256sum "$signed"
