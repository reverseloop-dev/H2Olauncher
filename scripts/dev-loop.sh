#!/usr/bin/env bash
set -euo pipefail

# Live rebuild + reinstall on a connected Android device.
# Usage: ./scripts/dev-loop.sh <adb-serial>
# Example: ./scripts/dev-loop.sh LBCMAMCMHIXSORJ7

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

DEVICE="${1:-}"
if [ -z "$DEVICE" ]; then
  echo "Uso: $0 <adb-serial>" >&2
  adb devices >&2
  exit 1
fi

ABI="$(adb -s "$DEVICE" shell getprop ro.product.cpu.abi | tr -d '\r')"
case "$ABI" in
  arm64-v8a) TARGET="arm64-v8a" ;;
  armeabi-v7a) TARGET="armeabi-v7a" ;;
  x86_64) TARGET="x86_64" ;;
  x86) TARGET="x86" ;;
  *) echo "ABI non supportata: $ABI" >&2; exit 1 ;;
esac

export ANDROID_HOME="${ANDROID_HOME:-$HOME/android-sdk}"
export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-$ANDROID_HOME/ndk/27.2.12479018}"
mkdir -p .build

build_and_install() {
  echo "==> build $(date +%H:%M:%S) target=$TARGET device=$DEVICE" | tee -a .build/dev-loop.log

  cargo ndk --platform 26 -t "$TARGET" -o app/src/main/jniLibs build --release 2>&1 | tee -a .build/dev-loop.log

  if command -v java >/dev/null 2>&1; then
    ./gradlew assembleRelease --no-daemon 2>&1 | tee -a .build/dev-loop.log
  else
    distrobox enter kali -- bash -lc "cd '$ROOT' && export JAVA_HOME=/usr/lib/jvm/java-21-openjdk-amd64 && export PATH=\$JAVA_HOME/bin:\$PATH && ./gradlew assembleRelease --no-daemon" 2>&1 | tee -a .build/dev-loop.log
  fi

  adb -s "$DEVICE" install -r app/build/outputs/apk/release/app-release.apk 2>&1 | tee -a .build/dev-loop.log
  adb -s "$DEVICE" shell am force-stop com.h2o.launcher
  adb -s "$DEVICE" shell am start -n com.h2o.launcher/com.h2o.launcher.MainActivity 2>&1 | tee -a .build/dev-loop.log
}

snapshot() {
  find src app/src/main Cargo.toml app/build.gradle.kts -type f -printf '%T@ %p\n' 2>/dev/null | sort | md5sum | cut -d' ' -f1
}

LAST=""
build_and_install
LAST="$(snapshot)"
echo "==> watching src/app/Cargo.toml (Ctrl+C per uscire)" | tee -a .build/dev-loop.log

while true; do
  sleep 2
  CURRENT="$(snapshot)"
  if [ "$CURRENT" != "$LAST" ]; then
    LAST="$CURRENT"
    build_and_install || echo "Build fallita, in attesa di modifiche" | tee -a .build/dev-loop.log
  fi
done
