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
  - Workspace Rust unificado con binario *multi-call* `reliquia` y pipeline reproducible **100% rootless** de Debian 13 (`trixie`) + `runit` + kernel Linux `6.12` LTS único.
  - Benchmark TTY mínimo en QEMU (512 MiB RAM, 1 vCPU): **~54.7 MiB** de RAM usada en reposo (`< 70 MiB`), PID 1 `runit`, `0` paquetes de `systemd`.
- **Fase 1 — Completada y verificada en QEMU (24/24 gates PASS):**
  - **Base sin `systemd` + `zram`:** `runit` + `udev` (`children_max=2`) + `dbus` + `elogind` + `polkitd` + `systemd-standalone-{sysusers,tmpfiles}` + `zram` (`zstd`, 50% RAM).
  - **Supervisor de sesión en Rust (`reliquia-session`):** arranque determinista (`dbus-daemon --session` → `pipewire` → `pipewire-pulse` → `wireplumber` → WM) sobre `pidfd` + `signalfd` + `poll` (**0% CPU en reposo**), con auto-recuperación real de `pipewire` tras `SIGKILL` en **~22 ms** (`< 100 ms`).
  - **Audio Plug & Play (PipeWire + WirePlumber):** probado con **hotplug USB real en QEMU vía QMP** (`intel-hda` ↔ `usb-audio`), migrando automáticamente el *default sink* sin reiniciar el reproductor ALSA.
  - **Red + D-Bus en Rust (`reliquia-dbus` sobre `zbus` sin `tokio`):** `NetworkManager` + `iwd` (sin `wpasupplicant`), clientes nativos para NetworkManager, `elogind`, `Polkit` y `BlueZ` (`reliquia dbus probe`, `reliquia net status|devices|wifi`).
  - **Compatibilidad Debian (`reliquia-service-bridge`):** traductor `.service` → `runit` disparado por `DPkg::Post-Invoke`, validado instalando `openssh-server`, `rsync` y `nginx` vía `apt-get` en QEMU sin arrastrar `systemd`.
  - **Consumo real en QEMU (512 MiB RAM, 1 vCPU):** **~75.3 MiB** en frío (sistema base + red + D-Bus + elogind + polkitd) y **~85.2 MiB** con sesión PipeWire + WirePlumber activa (binario multi-call `reliquia`: **1.4 MB**).
- **Fase 2 — Completada y verificada en QEMU (25/25 gates PASS):**
  - **Diseño de referencia:** `reliquia-ui.figcraft` (FigCraft): tokens Claro/Oscuro, componentes y maqueta de escritorio. Los colores viven en `reliquia-core::theme` (fuente única para WM, apps y el futuro tema GTK/Qt); Albert Sans va embebida (OFL), `fonts-cascadia-code` y `fonts-dejavu-core` están instalados en el rootfs, y los 17 íconos SVG viven en `crates/reliquia-ui/assets/icons/`.
  - **Backend X11 puro Rust:** `x11rb` + **MIT-SHM sobre `memfd`** en pipeline con `MapWindow` (Xorg lee el mismo búfer que pinta `tiny-skia`, sin copia; *fallback* automático a `PutImage`), cursores del tema cargados de forma diferida, `WM_DELETE_WINDOW`, escala por `RELIQUIA_SCALE`/`Xft.dpi`, **portapapeles X11 (`CLIPBOARD`/`PRIMARY`)** completo (ICCCM `SelectionRequest`/`SelectionNotify`/`TARGETS`/`UTF8_STRING`/`STRING`) y teclado con AltGr y teclas muertas (á é í ó ú ü ñ) sin `libxkbcommon`.
  - **Bucle sobre `epoll` (`polling`), sin `tokio`:** confirmado en test automático en QEMU con **0,0 % CPU y 0 despertares** en reposo durante 2,5 s sin entrada.
  - **Dirty rectangles + Layout `taffy` + Texto `cosmic-text`:** solo se repinta lo que cambió; Flexbox/Grid con breakpoint de **720 px**, áreas desplazables y **pestañas con desplazamiento horizontal**; shaping automático (`Shaping::Basic` para latín simple, `Shaping::Advanced` para escrituras complejas) con caché de medición y glifos; rasterizado vectorial ligero de íconos SVG directo sobre `tiny-skia` (con `resvg` disponible tras la feature opcional `full-svg`).
  - **Catálogo de widgets:** botón (4 tipos, foco por teclado), campo de texto/contraseña/búsqueda (**doble/triple clic, deshacer/rehacer `Ctrl+Z`/`Ctrl+Shift+Z`/`Ctrl+Y`, portapapeles `CLIPBOARD`/`PRIMARY`**, protección de contraseñas ocultas), casilla, opción (grupos), interruptor, deslizador, progreso, pestañas (con scroll horizontal), segmentos, **lista virtual** (50 000 filas, solo moldea las visibles), área desplazable, etiqueta, ayuda emergente, popover, diálogo modal y notificación. Foco con Tab/Mayús+Tab, Escape y clic afuera cierran capas.
  - **Demo `reliquia ui-demo`** (applet del binario multi-call): catálogo, módulo «Red» al estilo Centro de Control (la barra lateral colapsa a menú bajo 720 px) y lista virtual con filtro, con construcción bajo demanda de páginas/capas ocultas y modo `--trace-actions` para QA interactivo.
  - **Mediciones reales en QEMU (512 MiB RAM, 1 vCPU, KVM, `Xvfb` + `MIT-SHM`):**
    - `640×480`: primer cuadro **5,6 ms** (mediana, `< 20 ms`) · RAM anónima **1,24 MB** (`1268 kB < 4 MB`) · PSS `5,35 MiB`.
    - `1920×1080`: primer cuadro **18,7 ms** (mediana, `< 20 ms`) · RAM anónima **1,32 MB** (`1352 kB < 4 MB`) · PSS `9,00 MiB`.
    - **Reposo (2,5 s sin entrada):** **0,0 % CPU**, `0` ticks, `0` cambios de contexto voluntarios.
    - **Binario multi-call `reliquia`:** **4,17 MiB** (reducido desde `5,0 MB` al deduplicar `skrifa`/`read-fonts`/`font-types` y reemplazar el árbol XML de `usvg`/`filtra`/`fearless_simd` por el parser vectorial directo sobre `tiny-skia`).
    - **Regresión Fase 1 Core sobre la imagen `fase2` (con `xserver-xorg-core`, `xvfb` y fuentes instalados):** **13/13 PASS**, RAM con sesión PipeWire+WirePlumber **85,02 MiB** (sin impacto en RAM base).
  - **QA automatizado:** **30/30 capturas sin desbordes** (`640×480` → `1920×1080`, ambos temas), **11/11 pruebas de interacción real con `xdotool` + `xclip` + `setxkbmap es`** (clic, Tab, teclas muertas `é`/`ñ`, doble clic, `CLIPBOARD`/`PRIMARY` entre procesos, `Ctrl+Z`, rueda del mouse, arrastre del deslizador y cambio de pestaña), **26 tests unitarios** en `reliquia-ui` y **40 tests** en el workspace.

### Listo para Fase 3 (`ReliquiaWM`)

- El perfil `fase2` ya incluye `xserver-xorg-core`, `xvfb`, `x11-xkb-utils`, `fonts-cascadia-code`, `fonts-dejavu-core` y el motor visual `reliquia-ui` verificado de punta a punta; la imagen está lista para construir `ReliquiaWM` encima.
- *Notas menores dejadas para fases posteriores:* prueba de escalado fraccionario en monitor HiDPI físico (cubierto hoy por tests unitarios), sin animaciones continuas (decisión de diseño para mantener 0 % CPU en reposo) y accesibilidad AT-SPI planificada para una iteración posterior.

---

## Requisitos para desarrolladores

### 1. Toolchain de Rust
- `rustc` >= 1.86 y `cargo` (recomendado instalar vía [rustup](https://rustup.rs/)).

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

### Flujo completo de Fase 2 (tests Rust + QA sin X + rootfs + imagen ext4 + gate QEMU)

```bash
make fase2
```

También podés reproducir los perfiles anteriores con `make fase1` o `make fase0`.

### Comandos individuales

| Comando | Descripción |
| :--- | :--- |
| `make rust-test` | Ejecuta los tests unitarios de todo el workspace Rust. |
| `make rust-build` | Compila el binario multi-call `target/release/reliquia`. |
| `make rootfs` | Genera el rootfs Debian Stable + `runit` + kernel LTS en `out/` (`RELIQUIA_PROFILE=fase2` por defecto). |
| `make image` | Empaqueta el rootfs en una imagen ext4 booteable (`out/reliquia-fase2.img`). |
| `make test-fase1-core` | Suite QEMU de Fase 1: `runit`, `zram`, `reliquia dbus probe`, `reliquia-session` (`< 100 ms`) y presupuesto RAM. |
| `make test-fase1-audio` | Suite QEMU de audio: PipeWire + WirePlumber + hotplug USB real vía QMP sin reiniciar apps. |
| `make test-fase1-apt` | Suite QEMU de compatibilidad Debian: `apt-get install` real + hook `reliquia-service-bridge`. |
| `make test-fase1` | Ejecuta las 3 suites de Fase 1 (`core`, `audio`, `apt`). |
| `make test-fase2` | Tests de `reliquia-ui` + QA de capturas sin servidor X en 5 resoluciones y 2 temas (`out/ui-qa/`). |
| `make test-fase2-x11` | Pruebas X11 locales bajo `Xvfb`: arranque, 0 % CPU en reposo e interacción (`xdotool`/`xclip`). |
| `make test-fase2-qemu` | Gate QEMU completo de Fase 2 (25 checks: MIT-SHM 640×480 y 1920×1080, < 20 ms, < 4 MB, 0 % CPU, `xdotool`/`xclip`, fuentes). |
| `make ui-demo` | Abre la demo de `reliquia-ui` en tu sesión X11 e imprime arranque y memoria. |
| `make test-qemu` | Ejecuta la validación TTY mínima de Fase 0 (`< 70 MiB`). |
| `make run-tty` | Arranca la imagen en QEMU con TTY interactiva por consola serie. |
| `make clean` | Borra los artefactos generados en `out/`. |

### Demo de `reliquia-ui` (Fase 2)

```bash
reliquia ui-demo                                  # ventana X11 (960×640)
reliquia ui-demo --size 640x480 --theme oscuro    # tamaño y tema
reliquia ui-demo --page red --scale 1.5           # módulo Red, HiDPI
reliquia ui-demo --screenshot demo.png            # captura sin servidor X
reliquia ui-demo --qa out/ui-qa                   # QA de desbordes en todas las resoluciones
reliquia ui-demo --bench --exit-after-first-frame # tiempo al primer cuadro y memoria
RELIQUIA_TRACE=1 reliquia ui-demo                 # tiempos por etapa del arranque
```

### Acceso interactivo a la VM (`make run-tty`)
- **Usuarios de desarrollo:** `root` o `reliquia` (UID 1000, grupos `audio,video,netdev,plugdev`)
- **Contraseña:** `reliquia`
- **Comandos útiles dentro de la VM:** `reliquia sysinfo`, `reliquia dbus probe`, `reliquia net status`, `reliquia-service-bridge status`, `sv status /etc/service/*`
- **Salir de QEMU:** `Ctrl-A` seguido de `X`

### Variables de entorno configurables

Podés personalizar el build sobrescribiendo variables definidas en [`build/common.sh`](./build/common.sh):

```bash
RELIQUIA_PROFILE=fase2 \
DEBIAN_SUITE=trixie \
DEBIAN_MIRROR=http://deb.debian.org/debian \
IMAGE_SIZE_MB=2048 \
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
│   ├── reliquia-ui/               # Motor visual: x11rb + MIT-SHM + taffy + tiny-skia + cosmic-text + resvg
│   ├── reliquia-dbus/             # Clientes D-Bus sobre zbus: NetworkManager, elogind, Polkit, BlueZ
│   ├── reliquia-audio/            # Integración PipeWire/WirePlumber (mezclador Fase 3/4)
│   ├── reliquia-session/          # Supervisor de sesión sin systemd (pidfd/poll, < 100 ms respawn)
│   ├── reliquia-wm/               # Gestor de ventanas ReliquiaWM (Fase 3)
│   ├── reliquia-control-center/   # Centro de control responsive (Fase 4)
│   ├── reliquia-installer/        # Instalador guiado de 5 pasos (Fase 5)
│   ├── reliquia-service-bridge/   # Traductor .service -> runit (hook DPkg::Post-Invoke)
│   └── reliquia-bin/              # Binario multi-call único (`reliquia`)
├── build/                         # Scripts reproducibles (`build-rootfs.sh`, `build-image.sh`)
├── config/                        # Overlays rootfs (/etc, APT, runit, PipeWire/WirePlumber, NM+iwd)
├── assets/                        # Recursos gráficos (SVGs, fuentes, temas)
└── tests/                         # Suites QEMU y X11 (`qemu-fase0.py`, `qemu-fase1.py`, `qemu-fase2.py`, `test-fase2-x11.py`)
```

---

## Reportes y Quality Gates

Al ejecutar las suites de QEMU se generan automáticamente reportes JSON y logs de consola serie en `out/reports/`:
- `fase0-report.json` / `fase0-boot.log` (`make test-qemu`)
- `fase1-{core,audio,apt,all}-report.json` y `fase1-{core,audio,apt}.log` (`make test-fase1`)
- `fase2-report.json` / `fase2-qemu.log` (`make test-fase2-qemu`)
- Capturas PNG de `reliquia-ui` en `out/ui-qa/` (`make test-fase2`)
