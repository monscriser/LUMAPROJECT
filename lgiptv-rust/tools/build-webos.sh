#!/bin/sh
# Compila para a TV (ARM, ABI soft-float da LG).
# WEBOS_NDK: toolchain webOS nativo; SDL_WEBOS: SDL-webOS compilado (com pkgconfig/ e lib/).
set -eu
: "${WEBOS_NDK:?defina WEBOS_NDK}" "${SDL_WEBOS:?defina SDL_WEBOS}"
R=$(dirname "$(dirname "$(realpath "$0")")")
CC="$WEBOS_NDK/bin/arm-webos-linux-gnueabi-gcc"
SYS="$WEBOS_NDK/arm-webos-linux-gnueabi/sysroot"
export CARGO_TARGET_ARMV7_UNKNOWN_LINUX_GNUEABI_LINKER="$CC"
export CARGO_TARGET_ARMV7_UNKNOWN_LINUX_GNUEABI_RUSTFLAGS="-C target-cpu=cortex-a9 -C target-feature=-neon,-soft-float -C link-arg=--sysroot=$SYS -C link-arg=-Wl,-rpath,\$ORIGIN/lib"
export CC_armv7_unknown_linux_gnueabi="$CC" AR_armv7_unknown_linux_gnueabi="$WEBOS_NDK/bin/arm-webos-linux-gnueabi-ar" CFLAGS_armv7_unknown_linux_gnueabi="--sysroot=$SYS"
export PKG_CONFIG_ALLOW_CROSS=1 PKG_CONFIG_PATH= PKG_CONFIG_SYSROOT_DIR=/ PKG_CONFIG_LIBDIR="$SDL_WEBOS/pkgconfig"
exec cargo build --locked --manifest-path "$R/Cargo.toml" --bins --target armv7-unknown-linux-gnueabi --features webos "$@"
