#!/usr/bin/env bash
set -euo pipefail

# Build H2O Launcher: Rust native libraries + signed release APK.
# Requires: rustup Android targets, cargo-ndk, CMake 3.x (or portable target/cmake), Android SDK + NDK 27.2, JDK 21.
# Signing: export H2O_STORE_PASSWORD (and optionally H2O_KEYSTORE / H2O_KEY_ALIAS / H2O_KEY_PASSWORD).

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

export ANDROID_HOME="${ANDROID_HOME:-$HOME/android-sdk}"
export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-$ANDROID_HOME/ndk/27.2.12479018}"

if [ -z "${JAVA_HOME:-}" ]; then
  for candidate in \
    /usr/lib/jvm/java-21-openjdk-amd64 \
    /usr/lib/jvm/java-21-openjdk \
    "$HOME/.sdkman/candidates/java/current"; do
    if [ -x "$candidate/bin/java" ]; then
      JAVA_HOME="$candidate"
      break
    fi
  done
fi
if [ -z "${JAVA_HOME:-}" ] && command -v java >/dev/null 2>&1; then
  JAVA_HOME="$(dirname "$(dirname "$(readlink -f "$(command -v java)")")")"
fi
if [ -z "${JAVA_HOME:-}" ]; then
  echo "Errore: JDK 21 non trovato; imposta JAVA_HOME" >&2
  exit 1
fi
export JAVA_HOME
export PATH="$JAVA_HOME/bin:$PATH"

: "${H2O_STORE_PASSWORD:=}"
if [ -z "$H2O_STORE_PASSWORD" ] && [ ! -f "$ROOT/keystore/keystore.properties" ]; then
  echo "Errore: imposta H2O_STORE_PASSWORD o crea keystore/keystore.properties" >&2
  exit 1
fi
export H2O_KEYSTORE="${H2O_KEYSTORE:-$ROOT/keystore/h2o-release.jks}"
export H2O_KEY_ALIAS="${H2O_KEY_ALIAS:-h2o}"

if [ -z "${CMAKE:-}" ]; then
  for candidate in "$ROOT"/target/cmake/*/bin/cmake; do
    if [ -x "$candidate" ]; then
      CMAKE="$candidate"
      break
    fi
  done
fi
export CMAKE="${CMAKE:-cmake}"
export WHISPER_DONT_GENERATE_BINDINGS=1
export ANDROID_PLATFORM=android-26
TOOLCHAIN_WRAPPER="$ROOT/target/android-toolchain-wrapper/android.toolchain.cmake"
mkdir -p "$(dirname "$TOOLCHAIN_WRAPPER")"
cat > "$TOOLCHAIN_WRAPPER" <<'CMAKE'
if(DEFINED ENV{ANDROID_ABI})
  set(ANDROID_ABI "$ENV{ANDROID_ABI}")
endif()
if(DEFINED ENV{ANDROID_PLATFORM})
  set(ANDROID_PLATFORM "$ENV{ANDROID_PLATFORM}")
endif()
include("$ENV{ANDROID_NDK_HOME}/build/cmake/android.toolchain.cmake")
CMAKE
export CMAKE_TOOLCHAIN_FILE="$TOOLCHAIN_WRAPPER"

echo "==> Rust native libraries (CMake: $CMAKE)"
rm -rf app/src/main/jniLibs
for abi in arm64-v8a x86_64; do
  case "$abi" in
    arm64-v8a) triple=aarch64-linux-android ;;
    x86_64) triple=x86_64-linux-android ;;
  esac
  ANDROID_ABI="$abi" \
    cargo ndk \
    --platform 26 \
    -t "$abi" \
    -o app/src/main/jniLibs \
    build --release
  mkdir -p "app/src/main/jniLibs/$abi"
  cp "$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/sysroot/usr/lib/$triple/libc++_shared.so" \
    "app/src/main/jniLibs/$abi/libc++_shared.so"
done

echo "==> Android APK"
./gradlew assembleRelease --no-daemon

mkdir -p dist
OUT="dist/h2o-launcher-1.1-universal.apk"
cp app/build/outputs/apk/release/app-release.apk "$OUT"

APKSIGNER="$ANDROID_HOME/build-tools/35.0.0/apksigner"
ZIPALIGN="$ANDROID_HOME/build-tools/35.0.0/zipalign"
"$APKSIGNER" verify --print-certs "$OUT" | head -4
"$ZIPALIGN" -c -P 16 -v 4 "$OUT" >/dev/null
echo "==> $OUT"
