#!/usr/bin/env bash
# Variables y utilidades compartidas por los scripts de build de Reliquia OS.

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR="${OUT_DIR:-$REPO_ROOT/out}"
CACHE_DIR="${CACHE_DIR:-$OUT_DIR/cache}"

# Perfil de compilación:
#   'fase0' (TTY mínimo < 70 MiB)
#   'fase1' (Core sin systemd + audio + red)
#   'fase2' (Core + Xorg mínimo/Xvfb + fuentes + herramientas QA de reliquia-ui, listo para Fase 3)
RELIQUIA_PROFILE="${RELIQUIA_PROFILE:-fase2}"

# Debian Stable (trixie es Debian 13 Stable; se puede sobreescribir con DEBIAN_SUITE)
DEBIAN_SUITE="${DEBIAN_SUITE:-trixie}"
DEBIAN_MIRROR="${DEBIAN_MIRROR:-http://deb.debian.org/debian}"
DEBIAN_SECURITY_MIRROR="${DEBIAN_SECURITY_MIRROR:-http://security.debian.org/debian-security}"
ARCH="${ARCH:-amd64}"

# Modo mmdebstrap: unshare (rootless), auto, root, fakeroot
MMDEBSTRAP_MODE="${MMDEBSTRAP_MODE:-unshare}"

# Tamaño de la imagen ext4 en MiB (1024 para fase0, 2048 para fase1 con margen para apt install)
if [[ "$RELIQUIA_PROFILE" == "fase0" ]]; then
    DEFAULT_IMAGE_SIZE_MB=1024
else
    DEFAULT_IMAGE_SIZE_MB=2048
fi
IMAGE_SIZE_MB="${IMAGE_SIZE_MB:-$DEFAULT_IMAGE_SIZE_MB}"

# Artefactos generados
ROOTFS_TAR="${ROOTFS_TAR:-$OUT_DIR/reliquia-${RELIQUIA_PROFILE}-rootfs.tar}"
KERNEL_PATH="${KERNEL_PATH:-$OUT_DIR/vmlinuz}"
INITRD_PATH="${INITRD_PATH:-$OUT_DIR/initrd.img}"
DISK_IMAGE="${DISK_IMAGE:-$OUT_DIR/reliquia-${RELIQUIA_PROFILE}.img}"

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
