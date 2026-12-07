#!/usr/bin/env bash
# Genera un rootfs reproducible de Debian Stable + runit + kernel Linux LTS único usando mmdebstrap.
# Fase 0 de Reliquia OS (plan.md).

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=build/common.sh
source "$SCRIPT_DIR/common.sh"

require_cmd mmdebstrap "mmdebstrap debian-archive-keyring"
require_cmd cargo "cargo"
require_cmd tar "tar"

mkdir -p "$OUT_DIR" "$CACHE_DIR"

log "Compilando binario multi-call 'reliquia' en modo release..."
if [[ -n "$CARGO_TARGET" ]]; then
    cargo build --release --manifest-path "$REPO_ROOT/Cargo.toml" --bin reliquia --target "$CARGO_TARGET"
else
    cargo build --release --manifest-path "$REPO_ROOT/Cargo.toml" --bin reliquia
fi

[[ -x "$RELIQUIA_BIN" ]] || die "No se encontró el binario compilado en $RELIQUIA_BIN"
log "Binario reliquia listo: $(du -h "$RELIQUIA_BIN" | cut -f1)"

# Preparamos un tarball temporal con el overlay + binario reliquia (owner root:root)
# para inyectarlo mediante `tar-in`, compatible con `--mode=unshare` incluso si $HOME es 0700/0750.
STAGE_DIR="$(mktemp -d "${TMPDIR:-/tmp}/reliquia-stage.XXXXXX")"
STAGE_TAR="$(mktemp "${TMPDIR:-/tmp}/reliquia-stage.XXXXXX.tar")"
cleanup() {
    rm -rf "$STAGE_DIR" "$STAGE_TAR"
}
trap cleanup EXIT

mkdir -p "$STAGE_DIR/etc/apt/apt.conf.d" "$STAGE_DIR/etc/apt/preferences.d" "$STAGE_DIR/usr/bin"
cp "$REPO_ROOT/config/apt/apt.conf.d/99reliquia-no-recommends" "$STAGE_DIR/etc/apt/apt.conf.d/"
cp "$REPO_ROOT/config/apt/preferences.d/99reliquia-no-systemd" "$STAGE_DIR/etc/apt/preferences.d/"
cp -a "$REPO_ROOT/config/rootfs/." "$STAGE_DIR/"
chmod 0755 \
    "$STAGE_DIR/usr/local/bin/reliquia-ram-report" \
    "$STAGE_DIR/etc/sv/getty-ttyS0/run" \
    "$STAGE_DIR/etc/sv/getty-ttyS0/finish" \
    "$STAGE_DIR/etc/sv/reliquia-qa-report/run"

install -m 0755 "$RELIQUIA_BIN" "$STAGE_DIR/usr/bin/reliquia"
for applet in reliquia-session reliquia-wm reliquia-control-center reliquia-installer reliquia-service-bridge; do
    ln -sf reliquia "$STAGE_DIR/usr/bin/$applet"
done

tar --owner=0 --group=0 -cf "$STAGE_TAR" -C "$STAGE_DIR" .

# Paquetes mínimos de Fase 0:
# - runit-init + runit + runit-services + getty-run: PID 1 sin systemd y TTYs en runit
# - linux-image-amd64 + initramfs-tools + zstd: único kernel LTS moderno con initramfs zstd
# - udev + kmod + e2fsprogs + util-linux + login + passwd: base booteable limpia
# - procps + smem: auditoría exacta de RAM (free/ps/smem)
PACKAGES=(
    runit-init
    runit
    runit-services
    getty-run
    systemd-standalone-sysusers
    systemd-standalone-tmpfiles
    udev
    kmod
    e2fsprogs
    util-linux
    login
    passwd
    procps
    smem
    initramfs-tools
    zstd
    linux-image-amd64
)

INCLUDE_CSV="$(IFS=,; echo "${PACKAGES[*]}")"

KEYRING_ARGS=()
if [[ -r /usr/share/keyrings/debian-archive-keyring.gpg ]]; then
    KEYRING_ARGS+=(--keyring=/usr/share/keyrings/debian-archive-keyring.gpg)
fi

log "Construyendo rootfs Debian '$DEBIAN_SUITE' ($ARCH) con mmdebstrap (modo: $MMDEBSTRAP_MODE)..."

CONFIGURE_HOOK=$(cat <<'EOF'
set -eu
ROOT="$1"

# 1. Configurar runit: habilitar tty1, ttyS0 y servicio QA condicional (solo activo con reliquia.qa=1)
mkdir -p "$ROOT/etc/runit/runsvdir/default"
ln -sfn /etc/sv/getty-ttyS0 "$ROOT/etc/runit/runsvdir/default/getty-ttyS0"
ln -sfn /etc/sv/reliquia-qa-report "$ROOT/etc/runit/runsvdir/default/reliquia-qa-report"
# Mantener solo tty1 para ahorrar RAM (desactivar tty2..6 si getty-run los habilitó)
for n in 2 3 4 5 6; do
    rm -f "$ROOT/etc/runit/runsvdir/default/getty-tty${n}"
done

# 2. Configurar initramfs con compresión zstd y regenerar
if [ -f "$ROOT/etc/initramfs-tools/initramfs.conf" ]; then
    sed -i 's/^COMPRESS=.*/COMPRESS=zstd/' "$ROOT/etc/initramfs-tools/initramfs.conf"
    chroot "$ROOT" update-initramfs -u -k all
fi

# 3. Contraseña root de desarrollo para Fase 0 ('reliquia')
echo 'root:reliquia' | chroot "$ROOT" chpasswd

# 4. Verificar que systemd/systemd-sysv NO estén instalados y preparar symlinks de kernel/initrd
for forbidden in systemd systemd-sysv; do
    if chroot "$ROOT" dpkg-query -W -f='${Status}\n' "$forbidden" 2>/dev/null | grep -q 'install ok installed'; then
        echo "ERROR: $forbidden está instalado en el rootfs!" >&2
        exit 1
    fi
done

KERNEL_FILE="$(ls -1 "$ROOT"/boot/vmlinuz-* | head -n 1)"
INITRD_FILE="$(ls -1 "$ROOT"/boot/initrd.img-* | head -n 1)"
ln -sf "/boot/$(basename "$KERNEL_FILE")" "$ROOT/tmp/.reliquia-vmlinuz"
ln -sf "/boot/$(basename "$INITRD_FILE")" "$ROOT/tmp/.reliquia-initrd.img"

# 5. Limpiar cachés APT temporales para minimizar imagen
rm -rf "$ROOT"/var/lib/apt/lists/* "$ROOT"/var/cache/apt/archives/*.deb
EOF
)

CLEANUP_HOOK='rm -f "$1/tmp/.reliquia-vmlinuz" "$1/tmp/.reliquia-initrd.img"'

mmdebstrap \
    --mode="$MMDEBSTRAP_MODE" \
    --variant=minbase \
    --arch="$ARCH" \
    --components=main,non-free-firmware \
    --aptopt='APT::Install-Recommends "false"' \
    --aptopt='APT::Install-Suggests "false"' \
    --dpkgopt='path-exclude=/usr/share/doc/*' \
    --dpkgopt='path-include=/usr/share/doc/*/copyright' \
    --dpkgopt='path-exclude=/usr/share/man/*' \
    --dpkgopt='path-exclude=/usr/share/info/*' \
    --include="$INCLUDE_CSV" \
    "${KEYRING_ARGS[@]}" \
    --customize-hook="tar-in $STAGE_TAR /" \
    --customize-hook="$CONFIGURE_HOOK" \
    --customize-hook="download /tmp/.reliquia-vmlinuz $KERNEL_PATH" \
    --customize-hook="download /tmp/.reliquia-initrd.img $INITRD_PATH" \
    --customize-hook="$CLEANUP_HOOK" \
    "$DEBIAN_SUITE" \
    "$ROOTFS_TAR" \
    "$DEBIAN_MIRROR"

log "Rootfs generado: $ROOTFS_TAR ($(du -h "$ROOTFS_TAR" | cut -f1))"
log "Kernel extraído: $KERNEL_PATH ($(du -h "$KERNEL_PATH" | cut -f1))"
log "Initrd extraído: $INITRD_PATH ($(du -h "$INITRD_PATH" | cut -f1))"
