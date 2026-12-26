#!/usr/bin/env bash
# Runs the tests of curiosa-video with AddressSanitizer.
set -euo pipefail
cd "$(dirname "$0")"

# The sanitizer is not in stable Rust yet, and this allows it.
export RUSTC_BOOTSTRAP=1
export RUSTFLAGS="-Zsanitizer=address"
# Leaks are not checked, because GStreamer and Mesa keep things until the process ends. The C
# libraries are not instrumented, so freed memory is overwritten to make them crash when they use it.
export ASAN_OPTIONS="detect_leaks=0:max_free_fill_size=1000000:free_fill_byte=221"
# With a target, build scripts are left alone. In its own folder, it does not replace normal builds.
exec cargo test --locked -p curiosa-video --tests \
  --target x86_64-unknown-linux-gnu --target-dir target/asan "$@"
