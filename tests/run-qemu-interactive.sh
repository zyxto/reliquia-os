#!/usr/bin/env bash
# Arranca Reliquia OS en modo TTY interactivo sobre QEMU (Ctrl-A X para salir).
# Credenciales de desarrollo: root/reliquia o reliquia/reliquia (en Fase 1).

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
PROFILE="${RELIQUIA_PROFILE:-fase1}"
IMAGE="${DISK_IMAGE:-$REPO_ROOT/out/reliquia-${PROFILE}.img}"

if [[ ! -f "$IMAGE" && -f "$REPO_ROOT/out/reliquia-fase0.img" ]]; then
    IMAGE="$REPO_ROOT/out/reliquia-fase0.img"
fi

exec python3 "$SCRIPT_DIR/qemu-fase0.py" --interactive --image "$IMAGE" "$@"
