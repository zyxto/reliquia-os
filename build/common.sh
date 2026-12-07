#!/usr/bin/env bash
# Variables y utilidades compartidas por los scripts de build de Reliquia OS.

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR="${OUT_DIR:-$REPO_ROOT/out}"
CACHE_DIR="${CACHE_DIR:-$OUT_DIR/cache}"

# Debian Stable (trixie es Debian 13 Stable desde 2025; se puede sobreescribir con DEBIAN_SUITE)
DEBIAN_SUITE="${DEBIAN_SUITE:-trixie}"
DEBIAN_MIRROR="${DEBIAN_MIRROR:-http://deb.debian.org/debian}"
DEBIAN_SECURITY_MIRROR="${DEBIAN_SECURITY_MIRROR:-http://security.debian.org/debian-security}"
ARCH="${ARCH:-amd64}"

# Modo mmdebstrap: unshare (rootless), auto, root, fakeroot
MMDEBSTRAP_MODE="${MMDEBSTRAP_MODE:-unshare}"

# Tamaño de la imagen ext4 de Fase 0 en MiB
IMAGE_SIZE_MB="${IMAGE_SIZE_MB:-1024}"

# Artefactos generados
ROOTFS_TAR="${ROOTFS_TAR:-$OUT_DIR/reliquia-fase0-rootfs.tar}"
KERNEL_PATH="${KERNEL_PATH:-$OUT_DIR/vmlinuz}"
INITRD_PATH="${INITRD_PATH:-$OUT_DIR/initrd.img}"
DISK_IMAGE="${DISK_IMAGE:-$OUT_DIR/reliquia-fase0.img}"

# Binario multi-call Rust
CARGO_TARGET="${CARGO_TARGET:-}"
if [[ -n "$CARGO_TARGET" ]]; then
    RELIQUIA_BIN="$REPO_ROOT/target/$CARGO_TARGET/release/reliquia"
else
    RELIQUIA_BIN="$REPO_ROOT/target/release/reliquia"
fi

log() {
    printf '[reliquia-build] %s\n' "$*"
}

die() {
    printf '[reliquia-build] ERROR: %s\n' "$*" >&2
    exit 1
}

require_cmd() {
    local cmd="$1"
    local pkg="${2:-$1}"
    if ! command -v "$cmd" >/dev/null 2>&1; then
        die "Falta el comando '$cmd'. Instalalo con: sudo apt-get install -y $pkg"
    fi
}
