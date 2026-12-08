#!/usr/bin/env bash
# Builds the Quest client and packages it as build/openloop-quest.apk with the SDK
# command-line tools (no Gradle). Pass --install to install it on the connected
# headset.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
case "$(uname -s)" in
  Darwin) default_sdk="$HOME/Library/Android/sdk" host_tag=darwin-x86_64 ;;
  *) default_sdk="$HOME/Android/Sdk" host_tag=linux-x86_64 ;;
esac
sdk="${ANDROID_HOME:-$default_sdk}"
ndk="${ANDROID_NDK_HOME:-$(ls -d "$sdk"/ndk/* | sort -V | tail -1)}"
build_tools="$sdk/build-tools/$(ls "$sdk/build-tools" | grep -v rc | sort -V | tail -1)"
android_jar="$sdk/platforms/$(ls "$sdk/platforms" | grep -E '^android-[0-9]+$' | sort -V | tail -1)/android.jar"
toolchain="$ndk/toolchains/llvm/prebuilt/$host_tag/bin"
keystore="$HOME/.android/debug.keystore"
if [[ ! -f "$keystore" ]]; then
  mkdir -p "$(dirname "$keystore")"
  keytool -genkeypair -keystore "$keystore" -storepass android -alias androiddebugkey \
    -keypass android -keyalg RSA -keysize 2048 -validity 10000 \
    -dname "CN=Android Debug,O=Android,C=US" >/dev/null
fi

export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$toolchain/aarch64-linux-android29-clang"
export CC_aarch64_linux_android="$toolchain/aarch64-linux-android29-clang"
export AR_aarch64_linux_android="$toolchain/llvm-ar"
cargo build --manifest-path "$root/Cargo.toml" -p openloop-quest --target aarch64-linux-android --release

loader="$root/build/quest-loader/src/loader/libopenxr_loader.so"
[[ -f "$loader" ]] || "$root/scripts/quest-loader.sh"

stage="$root/build/quest-apk"
rm -rf "$stage"
mkdir -p "$stage/lib/arm64-v8a"
cp "${CARGO_TARGET_DIR:-$root/target}/aarch64-linux-android/release/libopenloop_quest.so" "$loader" "$stage/lib/arm64-v8a/"

"$build_tools/aapt2" link -o "$stage/unaligned.apk" --manifest "$root/apps/quest/AndroidManifest.xml" -I "$android_jar"
(cd "$stage" && zip -qr unaligned.apk lib)
"$build_tools/zipalign" -f -p 4 "$stage/unaligned.apk" "$stage/aligned.apk"
"$build_tools/apksigner" sign --ks "$keystore" --ks-pass pass:android \
  --out "$root/build/openloop-quest.apk" "$stage/aligned.apk"
echo "built $root/build/openloop-quest.apk"

if [[ "${1:-}" == "--install" ]]; then
  adb="$sdk/platform-tools/adb"
  [[ -x "$adb" ]] || adb=adb
  "$adb" install -r "$root/build/openloop-quest.apk"
fi
