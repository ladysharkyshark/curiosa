#!/usr/bin/env bash
# Runs Cargo for Android, for example `./android.sh build -p curiosa-core`.
#
# Needs Android's NDK in ANDROID_NDK_HOME, and Rust with the target aarch64-linux-android. For an emulator
# on a PC, set ANDROID_TARGET=x86_64-linux-android.
set -euo pipefail
target=${ANDROID_TARGET:-aarch64-linux-android}
# Android 14, the oldest one that the app runs on: minSdk in android/app/build.gradle.kts.
api=34
name=${target//-/_}
bin=$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin

# Not the compiler with the version in its name: BoringSSL's build uses this one anyway, and stops
# when they differ.
export CC_${name}=$bin/clang
export CXX_${name}=$bin/clang++
export CFLAGS_${name}=--target=$target$api
export CXXFLAGS_${name}=--target=$target$api
# For the headers of C libraries. NDK 30 refuses to work without a version.
export BINDGEN_EXTRA_CLANG_ARGS_${name}=--target=$target$api
# Android has no C++ library for apps, so BoringSSL's becomes part of ours. Otherwise the app can't load it.
export BORING_BSSL_RUST_CPPLIB_${name}=static:-bundle=c++
export AR_${name}=$bin/llvm-ar
export CARGO_TARGET_${name^^}_LINKER=$bin/$target$api-clang
command=$1
shift
exec cargo "$command" --target "$target" "$@"
