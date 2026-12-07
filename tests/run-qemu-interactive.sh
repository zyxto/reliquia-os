#!/usr/bin/env bash
# Arranca la imagen Fase 0 de Reliquia OS en modo TTY interactivo en QEMU.
# Credenciales de desarrollo Fase 0: root / reliquia (salir de QEMU con Ctrl-A X).

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
exec python3 "$SCRIPT_DIR/qemu-fase0.py" --interactive "$@"
