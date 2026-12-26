#!/usr/bin/env bash
# Runs Cargo for Android, for example `./android.sh build -p curiosa-core`.
#
# Needs Android's NDK in ANDROID_NDK_HOME, and Rust with the target aarch64-linux-android.
set -euo pipefail
target=aarch64-linux-android
# Android 8. A choice for now, and easy to change.
api=26
bin=$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin

# Not the compiler with the version in its name: BoringSSL's build uses this one anyway, and stops
# when they differ.
export CC_aarch64_linux_android=$bin/clang
export CXX_aarch64_linux_android=$bin/clang++
export CFLAGS_aarch64_linux_android=--target=$target$api
export CXXFLAGS_aarch64_linux_android=--target=$target$api
# For the headers of C libraries. NDK 30 refuses to work without a version.
export BINDGEN_EXTRA_CLANG_ARGS_aarch64_linux_android=--target=$target$api
export AR_aarch64_linux_android=$bin/llvm-ar
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=$bin/$target$api-clang
command=$1
shift
exec cargo "$command" --target "$target" "$@"
