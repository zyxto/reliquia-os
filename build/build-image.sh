#!/usr/bin/env bash
# Empaqueta el rootfs tar generado por build-rootfs.sh en una imagen ext4 booteable en QEMU
# de forma 100% rootless usando fakeroot + mke2fs -d (sin losetup ni sudo).

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=build/common.sh
source "$SCRIPT_DIR/common.sh"

require_cmd fakeroot "fakeroot"
require_cmd tar "tar"

MKE2FS_BIN="/usr/sbin/mke2fs"
if [[ ! -x "$MKE2FS_BIN" ]]; then
    MKE2FS_BIN="$(command -v mke2fs || true)"
fi
[[ -x "$MKE2FS_BIN" ]] || die "No se encontró mke2fs. Instalá e2fsprogs."

[[ -f "$ROOTFS_TAR" ]] || die "No existe $ROOTFS_TAR. Ejecutá primero build/build-rootfs.sh"

TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/reliquia-rootfs.XXXXXX")"
cleanup() {
    rm -rf "$TMP_DIR"
}
trap cleanup EXIT

log "Desempaquetando $ROOTFS_TAR y construyendo imagen ext4 de ${IMAGE_SIZE_MB} MiB..."
rm -f "$DISK_IMAGE"

# Usamos una sola sesión de fakeroot para preservar UID/GID y permisos de tar al crear el ext4.
fakeroot -- bash -euo pipefail -c '
    tar -xf "$1" -C "$2" --numeric-owner
    "$3" -t ext4 -L reliquia-root -F -d "$2" "$4" "${5}M"
' _ "$ROOTFS_TAR" "$TMP_DIR" "$MKE2FS_BIN" "$DISK_IMAGE" "$IMAGE_SIZE_MB"

log "Imagen booteable lista: $DISK_IMAGE ($(du -h "$DISK_IMAGE" | cut -f1))"
