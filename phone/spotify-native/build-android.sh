#!/usr/bin/env bash
set -euo pipefail

native="$(cd "$(dirname "$0")" && pwd)"
toolchain="$1/toolchains/llvm/prebuilt/linux-x86_64/bin"
output="$2"
target_dir="$3"
# optional 4th argument: only these ABIs (space separated), e.g. "arm64-v8a", so a laptop with little memory builds one at a time
only="${4:-}"

for entry in aarch64-linux-android:arm64-v8a armv7-linux-androideabi:armeabi-v7a x86_64-linux-android:x86_64 i686-linux-android:x86; do
    target="${entry%:*}"
    abi="${entry#*:}"
    if [[ -n "$only" && " $only " != *" $abi "* ]]; then continue; fi
    compiler="$target"
    if [[ "$target" == armv7-linux-androideabi ]]; then
        compiler=armv7a-linux-androideabi
    fi
    cargo_target="${target^^}"
    cargo_target="${cargo_target//-/_}"
    cc_target="${target//-/_}"
    env "CARGO_TARGET_${cargo_target}_LINKER=$toolchain/${compiler}24-clang" \
        "CC_${cc_target}=$toolchain/${compiler}24-clang" \
        "AR_${cc_target}=$toolchain/llvm-ar" \
        cargo build --manifest-path "$native/Cargo.toml" --target-dir "$target_dir" \
        -j 1 --release --locked --target "$target"
    install -Dm755 "$target_dir/$target/release/libhikari_spotify.so" "$output/$abi/libhikari_spotify.so"
done
