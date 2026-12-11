#!/usr/bin/env bash
set -euo pipefail

# Build Rust rc-mobile-ffi static library for iOS devices (aarch64-apple-ios)
# and stage it into client-mobile/ios/Runner/ for Flutter --no-codesign builds.

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
FFI_DIR="$ROOT_DIR/crates/rc-mobile-ffi"
IOS_RUNNER_DIR="$ROOT_DIR/client-mobile/ios/Runner"

echo "==> [1/3] Adding Rust iOS target (aarch64-apple-ios)..."
rustup target add aarch64-apple-ios

echo "==> [2/3] Compiling rc-mobile-ffi staticlib for aarch64-apple-ios (release, pure Mach-O without LLVM bitcode)..."
# Disable LTO & LLVM bitcode embedding so Xcode's Apple LLVM toolchain (nm/ld)
# never chokes on newer rustc LLVM bitcode versions ("Not an int attribute").
RUSTFLAGS="${RUSTFLAGS:-} -C embed-bitcode=no" cargo build \
  --manifest-path "$ROOT_DIR/Cargo.toml" \
  -p rc-mobile-ffi \
  --release \
  --config 'profile.release.lto=false' \
  --config 'profile.release.strip=false' \
  --target aarch64-apple-ios

STATIC_LIB="$ROOT_DIR/target/aarch64-apple-ios/release/librc_mobile_ffi.a"
HEADER_FILE="$FFI_DIR/include/rc_mobile_ffi.h"

if [ ! -f "$STATIC_LIB" ]; then
  echo "ERROR: Expected static library not found at $STATIC_LIB" >&2
  exit 1
fi

EXPORTED_SYMS="$(nm -gU "$STATIC_LIB" | grep "rc_mobile_" || true)"
if ! printf '%s\n' "$EXPORTED_SYMS" | grep -q "rc_mobile_init"; then
  echo "ERROR: rc_mobile_init symbol missing from $STATIC_LIB" >&2
  exit 1
fi

echo "==> [3/3] Copying librc_mobile_ffi.a and header into $IOS_RUNNER_DIR..."
mkdir -p "$IOS_RUNNER_DIR"
cp -f "$STATIC_LIB" "$IOS_RUNNER_DIR/librc_mobile_ffi.a"
cp -f "$HEADER_FILE" "$IOS_RUNNER_DIR/rc_mobile_ffi.h"

echo "==> Done! Staged iOS Rust static library:"
ls -lh "$IOS_RUNNER_DIR/librc_mobile_ffi.a" "$IOS_RUNNER_DIR/rc_mobile_ffi.h"
