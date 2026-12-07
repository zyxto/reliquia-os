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
- **Fase 2 — Motor visual `reliquia-ui`: implementado, con pendientes para cerrarla (ver abajo):**
  - **Diseño de referencia:** `reliquia-ui.figcraft` (FigCraft): tokens Claro/Oscuro, componentes y una maqueta de escritorio. Los colores viven en `reliquia-core::theme` (fuente única para WM, apps y el futuro tema GTK/Qt); Albert Sans va embebida (OFL) y los íconos SVG se exportaron del diseño a `crates/reliquia-ui/assets/`.
  - **Backend X11 puro Rust:** `x11rb` + **MIT-SHM sobre `memfd`** (Xorg lee el mismo búfer que pinta `tiny-skia`, sin copia; *fallback* a `PutImage`), cursores del tema, `WM_DELETE_WINDOW`, escala por `RELIQUIA_SCALE`/`Xft.dpi`, teclado con AltGr y teclas muertas (á é í ó ú ü ñ) sin `libxkbcommon`.
  - **Bucle sobre `epoll` (`polling`), sin `tokio`:** sin temporizadores propios en reposo (solo despierta por eventos X o por la demora de una ayuda emergente).
  - **Dirty rectangles:** solo se repinta lo que cambió; recorte por primitiva (sin capas del tamaño de la ventana).
  - **Layout `taffy`** (Flexbox/Grid) con estilos responsivos a cada lado del breakpoint de **720 px** y áreas desplazables con barra de 4/6 px.
  - **Texto `cosmic-text`** (shaping real, caché de glifos) e **íconos `resvg`** rasterizados una vez por tamaño y teñidos al pintar.
  - **Catálogo de widgets:** botón (4 tipos, foco por teclado), campo de texto/contraseña/búsqueda, casilla, opción (grupos), interruptor, deslizador, progreso, pestañas, segmentos, **lista virtual** (50 000 filas, solo moldea las visibles), área desplazable, etiqueta, ayuda emergente, popover, diálogo modal y notificación. Foco con Tab/Mayús+Tab, Escape y clic afuera cierran capas.
  - **Demo `reliquia ui-demo`** (applet del binario multi-call): catálogo, módulo «Red» al estilo Centro de Control (la barra lateral colapsa a menú bajo 720 px) y lista virtual con filtro.
  - **Mediciones (release, Xephyr 1366×768, 7 dic 2026):** primer cuadro **11,6–18 ms** desde el inicio del proceso; memoria anónima propia **~2,0 MB** (1,75 MB a 640×480); PSS 6,6–8,6 MB incluyendo el código del binario (compartido entre applets) y la mitad del segmento SHM. Pintado completo de 960×640: **~1,1 ms** en caliente, ~3–5 ms en frío. Binario `reliquia`: **5,0 MB** (antes 1,4 MB).
  - **QA sin servidor X:** `reliquia ui-demo --qa out/ui-qa` captura 3 páginas × 2 temas × 640×480, 800×600, 1024×600, 1366×768 y 1920×1080, y falla si algo se sale de su contenedor o de la ventana: **30/30 sin desbordes**. 22 tests en `reliquia-ui` y 3 de la paleta en `reliquia-core` (incluye contraste WCAG AA en ambos modos).

### Pendiente para cerrar Fase 2

- [ ] **Gate en QEMU** (`tests/qemu-fase2.py`): hoy la imagen no trae Xorg (llega en Fase 3). Hay que sumar `xserver-xorg-core` mínimo (o `Xvfb`) al perfil y medir ahí arranque y RAM de `reliquia ui-demo --bench --exit-after-first-frame` en 640×480 y 1920×1080 (en Xephyr no se pudo probar 1920×1080 real: la ventana quedó limitada a 1366×768).
- [ ] **Confirmar 0 % de CPU en reposo** con una medición sin entrada (en la prueba con Xephyr los despertares venían del puntero real pasando sobre la ventana) y dejarla como test automático.
- [ ] **Interacción real automatizada:** probar con `xdotool` (clic, Tab, escritura con teclas muertas, arrastre del deslizador, rueda) además de las capturas estáticas.
- [ ] **Portapapeles X11** (`CLIPBOARD`/`PRIMARY`) en los campos de texto: no está; tampoco hay doble clic para seleccionar palabra ni deshacer.
- [ ] **Tamaño del binario:** pasó de 1,4 a 5,0 MB; revisar dependencias (hay dos versiones de `skrifa` entre `cosmic-text` y `swash`, y `usvg` trae parser XML completo).
- [ ] **Fuentes en la imagen:** agregar `fonts-cascadia-code` y `fonts-dejavu-core` al rootfs (Albert Sans ya va embebida).
- [ ] **Pendientes menores:** escalado fraccionario probado solo en tests (no en pantalla HiDPI real); pestañas sin desplazamiento horizontal si no entran; sin animaciones (decisión: cero CPU en reposo); sin accesibilidad (AT-SPI) todavía.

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

### Flujo completo de Fase 1 (tests Rust + rootfs + imagen ext4 + suites QEMU)

```bash
make fase1
```

También podés reproducir el perfil mínimo TTY de Fase 0 con `make fase0`.

### Comandos individuales

| Comando | Descripción |
| :--- | :--- |
| `make rust-test` | Ejecuta los tests unitarios de todo el workspace Rust. |
| `make rust-build` | Compila el binario multi-call `target/release/reliquia`. |
| `make rootfs` | Genera el rootfs Debian Stable + `runit` + kernel LTS en `out/` (`RELIQUIA_PROFILE=fase1` por defecto). |
| `make image` | Empaqueta el rootfs en una imagen ext4 booteable (`out/reliquia-fase1.img`). |
| `make test-fase1-core` | Suite QEMU de Fase 1: `runit`, `zram`, `reliquia dbus probe`, `reliquia-session` (`< 100 ms`) y presupuesto RAM. |
| `make test-fase1-audio` | Suite QEMU de audio: PipeWire + WirePlumber + hotplug USB real vía QMP sin reiniciar apps. |
| `make test-fase1-apt` | Suite QEMU de compatibilidad Debian: `apt-get install` real + hook `reliquia-service-bridge`. |
| `make test-fase1` | Ejecuta las 3 suites de Fase 1 (`core`, `audio`, `apt`). |
| `make test-fase2` | Tests de `reliquia-ui` + QA de capturas sin servidor X en 5 resoluciones y 2 temas (`out/ui-qa/`). |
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
RELIQUIA_PROFILE=fase1 \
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
└── tests/                         # Suites QEMU automatizadas (`qemu-fase0.py`, `qemu-fase1.py`)
```

---

## Reportes y Quality Gates

Al ejecutar las suites de QEMU se generan automáticamente reportes JSON y logs de consola serie en `out/reports/`:
- `fase0-report.json` / `fase0-boot.log` (`make test-qemu`)
- `fase1-{core,audio,apt,all}-report.json` y `fase1-{core,audio,apt}.log` (`make test-fase1`)
- Capturas PNG de `reliquia-ui` en `out/ui-qa/` (`make test-fase2`)
