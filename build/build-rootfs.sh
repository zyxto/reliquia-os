#!/usr/bin/env bash
# Genera un rootfs reproducible de Debian Stable + runit + kernel Linux LTS único usando mmdebstrap.
# Soporta RELIQUIA_PROFILE=fase0 (TTY mínimo), fase1 (Core sin systemd + audio + red)
# y fase2 (Core + Xorg mínimo/Xvfb + fuentes + QA de reliquia-ui).

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=build/common.sh
source "$SCRIPT_DIR/common.sh"

require_cmd mmdebstrap "mmdebstrap debian-archive-keyring"
require_cmd cargo "cargo"
require_cmd tar "tar"

mkdir -p "$OUT_DIR" "$CACHE_DIR"

log "Perfil seleccionado: $RELIQUIA_PROFILE"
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

HAS_CORE=0
if [[ "$RELIQUIA_PROFILE" == "fase1" || "$RELIQUIA_PROFILE" == "fase2" ]]; then
    HAS_CORE=1
fi

if [[ "$HAS_CORE" == "1" ]]; then
    cp "$REPO_ROOT/config/apt/apt.conf.d/99reliquia-service-bridge" "$STAGE_DIR/etc/apt/apt.conf.d/"
    cp "$REPO_ROOT/config/apt/preferences.d/99reliquia-no-wpasupplicant" "$STAGE_DIR/etc/apt/preferences.d/"
    cp -a "$REPO_ROOT/config/rootfs/." "$STAGE_DIR/"
    if [[ "$RELIQUIA_PROFILE" == "fase2" ]]; then
        cp "$REPO_ROOT/tests/test-fase2-x11.py" "$STAGE_DIR/usr/local/bin/reliquia-fase2-x11"
    fi
else
    # En fase0 copiamos solo el overlay mínimo TTY
    mkdir -p "$STAGE_DIR/etc/profile.d" "$STAGE_DIR/etc/udev" "$STAGE_DIR/etc/sv" "$STAGE_DIR/usr/local/bin"
    cp "$REPO_ROOT/config/rootfs/etc/fstab" "$STAGE_DIR/etc/"
    cp "$REPO_ROOT/config/rootfs/etc/hostname" "$STAGE_DIR/etc/"
    cp "$REPO_ROOT/config/rootfs/etc/hosts" "$STAGE_DIR/etc/"
    cp "$REPO_ROOT/config/rootfs/etc/profile.d/reliquia.sh" "$STAGE_DIR/etc/profile.d/"
    cp "$REPO_ROOT/config/rootfs/etc/udev/udev.conf" "$STAGE_DIR/etc/udev/"
    cp -a "$REPO_ROOT/config/rootfs/etc/sv/getty-ttyS0" "$STAGE_DIR/etc/sv/"
    cp -a "$REPO_ROOT/config/rootfs/etc/sv/reliquia-qa-report" "$STAGE_DIR/etc/sv/"
    cp "$REPO_ROOT/config/rootfs/usr/local/bin/reliquia-ram-report" "$STAGE_DIR/usr/local/bin/"
fi

chmod 0755 \
    "$STAGE_DIR/usr/local/bin/reliquia-ram-report" \
    "$STAGE_DIR/etc/sv/getty-ttyS0/run" \
    "$STAGE_DIR/etc/sv/getty-ttyS0/finish" \
    "$STAGE_DIR/etc/sv/reliquia-qa-report/run"

if [[ "$HAS_CORE" == "1" ]]; then
    chmod 0755 \
        "$STAGE_DIR/usr/local/bin/reliquia-fase1-qa" \
        "$STAGE_DIR/etc/sv/reliquia-zram/run" \
        "$STAGE_DIR/etc/sv/dbus/run" \
        "$STAGE_DIR/etc/sv/elogind/run" \
        "$STAGE_DIR/etc/sv/iwd/run" \
        "$STAGE_DIR/etc/sv/network-manager/run"
    if [[ "$RELIQUIA_PROFILE" == "fase2" ]]; then
        chmod 0755 \
            "$STAGE_DIR/usr/local/bin/reliquia-fase2-qa" \
            "$STAGE_DIR/usr/local/bin/reliquia-fase2-x11"
    fi
fi

install -m 0755 "$RELIQUIA_BIN" "$STAGE_DIR/usr/bin/reliquia"
for applet in reliquia-session reliquia-wm reliquia-control-center reliquia-installer reliquia-service-bridge reliquia-ui-demo; do
    ln -sf reliquia "$STAGE_DIR/usr/bin/$applet"
done

tar --owner=0 --group=0 -cf "$STAGE_TAR" -C "$STAGE_DIR" .

# Paquetes base (Fase 0)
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

# Paquetes adicionales del Core sin systemd + Plug & Play (Fase 1+)
if [[ "$HAS_CORE" == "1" ]]; then
    PACKAGES+=(
        apt
        ca-certificates
        dbus
        dbus-daemon
        elogind
        libpam-elogind
        polkitd
        libpolkit-agent-1-0
        libpolkit-gobject-1-0
        pipewire
        pipewire-bin
        pipewire-pulse
        pipewire-alsa
        wireplumber
        libspa-0.2-bluetooth
        alsa-utils
        network-manager
        iwd
        iproute2
        rfkill
    )
fi

# Paquetes gráficos mínimos, fuentes del sistema y herramientas X11 de QA (Fase 2, base para Fase 3)
if [[ "$RELIQUIA_PROFILE" == "fase2" ]]; then
    PACKAGES+=(
        xserver-xorg-core
        xvfb
        x11-xkb-utils
        xkb-data
        xdotool
        xclip
        fonts-cascadia-code
        fonts-dejavu-core
    )
fi

INCLUDE_CSV="$(IFS=,; echo "${PACKAGES[*]}")"

KEYRING_ARGS=()
if [[ -r /usr/share/keyrings/debian-archive-keyring.gpg ]]; then
    KEYRING_ARGS+=(--keyring=/usr/share/keyrings/debian-archive-keyring.gpg)
fi

log "Construyendo rootfs Debian '$DEBIAN_SUITE' ($ARCH) perfil '$RELIQUIA_PROFILE' con mmdebstrap (modo: $MMDEBSTRAP_MODE)..."

CONFIGURE_HOOK=$(cat <<EOF
set -eu
ROOT="\$1"
PROFILE="$RELIQUIA_PROFILE"
SUITE="$DEBIAN_SUITE"
MIRROR="$DEBIAN_MIRROR"

# 1. Configurar runit: habilitar tty1, ttyS0 y servicio QA condicional
mkdir -p "\$ROOT/etc/runit/runsvdir/default"
ln -sfn /etc/sv/getty-ttyS0 "\$ROOT/etc/runit/runsvdir/default/getty-ttyS0"
ln -sfn /etc/sv/reliquia-qa-report "\$ROOT/etc/runit/runsvdir/default/reliquia-qa-report"
# Mantener solo tty1 para ahorrar RAM (desactivar tty2..6 si getty-run los habilitó)
for n in 2 3 4 5 6; do
    rm -f "\$ROOT/etc/runit/runsvdir/default/getty-tty\${n}"
done

if [ "\$PROFILE" = "fase1" ] || [ "\$PROFILE" = "fase2" ]; then
    # Evitar duplicados si runit-services habilitó servicios auxiliares
    rm -f "\$ROOT/etc/runit/runsvdir/default/dbus.dep-fixer"

    # Habilitar servicios core de Fase 1 (nombre canónico 'network-manager' para evitar duplicado con runit-services)
    ln -sfn /etc/sv/reliquia-zram "\$ROOT/etc/runit/runsvdir/default/reliquia-zram"
    ln -sfn /etc/sv/dbus "\$ROOT/etc/runit/runsvdir/default/dbus"
    ln -sfn /etc/sv/elogind "\$ROOT/etc/runit/runsvdir/default/elogind"
    ln -sfn /etc/sv/iwd "\$ROOT/etc/runit/runsvdir/default/iwd"
    ln -sfn /etc/sv/network-manager "\$ROOT/etc/runit/runsvdir/default/network-manager"

    # Crear usuario estándar 'reliquia' (UID 1000) con grupos de audio/red/dispositivos
    for grp in audio video netdev plugdev; do
        chroot "\$ROOT" getent group "\$grp" >/dev/null 2>&1 || chroot "\$ROOT" groupadd -r "\$grp"
    done
    if ! chroot "\$ROOT" id -u reliquia >/dev/null 2>&1; then
        chroot "\$ROOT" useradd -m -u 1000 -s /bin/sh -G audio,video,netdev,plugdev reliquia
    fi
    echo 'reliquia:reliquia' | chroot "\$ROOT" chpasswd

    # Configurar APT sources.list para pruebas de compatibilidad Debian en la VM
    cat > "\$ROOT/etc/apt/sources.list" <<SOURCES
deb \$MIRROR \$SUITE main non-free-firmware
SOURCES
fi

# 2. Configurar initramfs con compresión zstd y regenerar
if [ -f "\$ROOT/etc/initramfs-tools/initramfs.conf" ]; then
    sed -i 's/^COMPRESS=.*/COMPRESS=zstd/' "\$ROOT/etc/initramfs-tools/initramfs.conf"
    chroot "\$ROOT" update-initramfs -u -k all
fi

# 3. Contraseña root de desarrollo ('reliquia')
echo 'root:reliquia' | chroot "\$ROOT" chpasswd

# 4. Verificar que los paquetes prohibidos NO estén instalados
FORBIDDEN="systemd systemd-sysv pulseaudio"
if [ "\$PROFILE" = "fase1" ] || [ "\$PROFILE" = "fase2" ]; then
    FORBIDDEN="\$FORBIDDEN wpasupplicant"
fi
for forbidden in \$FORBIDDEN; do
    if chroot "\$ROOT" dpkg-query -W -f='\${Status}\n' "\$forbidden" 2>/dev/null | grep -q 'install ok installed'; then
        echo "ERROR: \$forbidden está instalado en el rootfs!" >&2
        exit 1
    fi
done

KERNEL_FILE="\$(ls -1 "\$ROOT"/boot/vmlinuz-* | head -n 1)"
INITRD_FILE="\$(ls -1 "\$ROOT"/boot/initrd.img-* | head -n 1)"
ln -sf "/boot/\$(basename "\$KERNEL_FILE")" "\$ROOT/tmp/.reliquia-vmlinuz"
ln -sf "/boot/\$(basename "\$INITRD_FILE")" "\$ROOT/tmp/.reliquia-initrd.img"

# 5. Limpiar cachés APT temporales para minimizar imagen
rm -rf "\$ROOT"/var/lib/apt/lists/* "\$ROOT"/var/cache/apt/archives/*.deb
EOF
)

CLEANUP_HOOK='rm -f "$1/tmp/.reliquia-vmlinuz" "$1/tmp/.reliquia-initrd.img"'

# Inyectar preferences antes de resolver dependencias (especialmente 99reliquia-no-systemd y no-wpasupplicant)
SETUP_PREFS_HOOK=$(cat <<EOF
set -eu
mkdir -p "\$1/etc/apt/preferences.d"
cat > "\$1/etc/apt/preferences.d/99reliquia-no-systemd" <<'PREF'
Package: systemd
Pin: release *
Pin-Priority: -1

Package: systemd-sysv
Pin: release *
Pin-Priority: -1
PREF
if [ "$RELIQUIA_PROFILE" = "fase1" ] || [ "$RELIQUIA_PROFILE" = "fase2" ]; then
cat > "\$1/etc/apt/preferences.d/99reliquia-no-wpasupplicant" <<'PREF'
Package: wpasupplicant
Pin: release *
Pin-Priority: -1
PREF
fi
EOF
)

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
    --setup-hook="$SETUP_PREFS_HOOK" \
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
