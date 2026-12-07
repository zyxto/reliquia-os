# Reliquia OS

> Distribución Linux basada en **Debian Stable**, **sin `systemd`**, con todo el entorno y el motor visual escritos en **Rust puro**, diseñada para consumir **menos de 200 MB de RAM en reposo** (meta: **110–155 MB** con escritorio completo) sin sacrificar estética moderna ni experiencia *plug & play*.

---

## Objetivo del proyecto

Reliquia OS busca combinar la ligereza y longevidad en hardware modesto de distribuciones como antiX con una experiencia moderna, unificada y 100% mantenible:

- **Base Debian Stable pura sin `systemd`:** PID 1 con `runit`, `elogind`, `systemd-standalone-sysusers`, `systemd-standalone-tmpfiles` y puente automático `.service` → `runit` en Rust para máxima compatibilidad con paquetes `.deb`.
- **Un único kernel Linux LTS moderno:** Sin confusión de múltiples kernels, con `initramfs` comprimido en `zstd` y soporte de hardware de fábrica.
- **100% Rust propio (binario *multi-call*):** Un único binario `reliquia` estilo BusyBox (`reliquia-session`, `reliquia-wm`, `reliquia-control-center`, `reliquia-installer`, `reliquia-service-bridge`) con perfil optimizado (`opt-level = "s"`, `lto = "fat"`, `panic = "abort"`) para maximizar código compartido en RAM.
- **Motor visual nativo (`reliquia-ui`):** X11 (`x11rb` + `MIT-SHM`) + layout Flexbox/Grid (`taffy`) + rasterizado 2D por CPU/SIMD (`tiny-skia`, `cosmic-text`, `resvg`) — sin GTK, Qt ni Electron, y 100% *responsive* desde 640×480 hasta 4K.
- **Audio y Red *plug & play*:** PipeWire + WirePlumber supervisados sin `systemd` y NetworkManager + `iwd` gestionados vía D-Bus nativo (`zbus`).

Para el diseño detallado, presupuesto de RAM y hoja de ruta por fases, consultá [`plan.md`](./plan.md).

---

## Estado actual

- **Fase 0 — Completada y verificada en QEMU:**
  - Workspace Rust unificado con binario *multi-call* `reliquia` (`~316 KB` en release).
  - Pipeline reproducible y **100% rootless** de Debian 13 (`trixie`) + `runit` + kernel Linux `6.12` LTS único.
  - Benchmark automatizado en QEMU (512 MiB RAM, 1 vCPU): **~54.7 MiB** de RAM usada en reposo (`< 70 MiB`), PID 1 `runit`, `0` paquetes de `systemd` instalados.

---

## Requisitos para desarrolladores

### 1. Toolchain de Rust
- `rustc` >= 1.85 y `cargo` (recomendado instalar vía [rustup](https://rustup.rs/)).

### 2. Paquetes del sistema (Debian / Ubuntu / Linux Mint)

```bash
sudo apt-get update
sudo apt-get install -y \
  mmdebstrap \
  debian-archive-keyring \
  qemu-system-x86 \
  fakeroot \
  e2fsprogs \
  python3 \
  make
```

> **Notas:**
> - El build es **100% rootless** (`mmdebstrap --mode=unshare` + `fakeroot` + `mke2fs -d`): no necesitás `sudo` para construir la imagen.
> - Si `/dev/kvm` está disponible para tu usuario, QEMU usa aceleración KVM automáticamente; de lo contrario hace fallback a TCG.
> - Se requiere acceso a internet la primera vez que construís el rootfs (`deb.debian.org`).

---

## Cómo compilar y probar

### Flujo completo de Fase 0 (tests Rust + rootfs + imagen ext4 + QA en QEMU)

```bash
make fase0
```

### Comandos individuales

| Comando | Descripción |
| :--- | :--- |
| `make rust-test` | Ejecuta los tests unitarios de todo el workspace Rust. |
| `make rust-build` | Compila el binario multi-call `target/release/reliquia`. |
| `make rootfs` | Genera el rootfs Debian Stable + `runit` + kernel LTS en `out/` con `mmdebstrap`. |
| `make image` | Empaqueta `out/reliquia-fase0-rootfs.tar` en la imagen ext4 `out/reliquia-fase0.img`. |
| `make test-qemu` | Arranca la imagen en QEMU en modo QA y valida PID 1, ausencia de `systemd`, kernel único y RAM `< 70 MiB`. |
| `make run-tty` | Arranca la imagen en QEMU con TTY interactiva por consola serie. |
| `make clean` | Borra los artefactos generados en `out/`. |

### Acceso interactivo a la VM (`make run-tty`)
- **Usuario:** `root`
- **Contraseña (desarrollo Fase 0):** `reliquia`
- **Comandos útiles dentro de la VM:** `reliquia sysinfo`, `reliquia-ram-report`, `sv status /etc/service/*`
- **Salir de QEMU:** `Ctrl-A` seguido de `X`

### Variables de entorno configurables

Podés personalizar el build sobrescribiendo variables definidas en [`build/common.sh`](./build/common.sh):

```bash
DEBIAN_SUITE=trixie \
DEBIAN_MIRROR=http://deb.debian.org/debian \
IMAGE_SIZE_MB=1024 \
MMDEBSTRAP_MODE=unshare \
make rootfs image
```

---

## Estructura del repositorio

```text
.
├── Cargo.toml                     # Workspace Rust unificado y perfil release optimizado
├── Makefile                       # Atajos de build, empaquetado y pruebas QEMU
├── plan.md                        # Plan estratégico, arquitectura y roadmap completo
├── crates/
│   ├── reliquia-core/             # Config, paletas Claro/Oscuro, lecturas /proc y /sys
│   ├── reliquia-ui/               # Motor visual nativo (Fase 2)
│   ├── reliquia-dbus/             # Clientes D-Bus sobre zbus (Fase 1)
│   ├── reliquia-audio/            # Integración PipeWire/WirePlumber (Fase 1)
│   ├── reliquia-session/          # Supervisor de sesión sin systemd (Fase 1)
│   ├── reliquia-wm/               # Gestor de ventanas ReliquiaWM (Fase 3)
│   ├── reliquia-control-center/   # Centro de control responsive (Fase 4)
│   ├── reliquia-installer/        # Instalador guiado de 5 pasos (Fase 5)
│   ├── reliquia-service-bridge/   # Traductor .service -> runit (Fase 1)
│   └── reliquia-bin/              # Binario multi-call único (`reliquia`)
├── build/                         # Scripts reproducibles (`build-rootfs.sh`, `build-image.sh`)
├── config/                        # Overlays rootfs (/etc, APT no-recommends/no-systemd, runit)
├── assets/                        # Recursos gráficos (SVGs, fuentes, temas)
└── tests/                         # Suite QEMU automatizada (`qemu-fase0.py`)
```

---

## Reportes y Quality Gates

Al ejecutar `make test-qemu` (o `python3 ./tests/qemu-fase0.py`), se generan automáticamente:
- `out/reports/fase0-report.json`: métricas estructuradas de RAM (`free`, `reliquia sysinfo`, `smem`) y resultado de cada gate.
- `out/reports/fase0-boot.log`: salida completa de arranque y apagado de la consola serie (`ttyS0`).
