# Plan Estratégico: Reliquia OS (Un "antiX Mejorado" 100% Rust)

> **Objetivo central:** Crear una distribución Linux basada en **Debian**, **sin systemd**, con consumo en reposo estrictamente **inferior a 200 MB de RAM** (apuntando a **110–155 MB reales en frío**), con **todo el software propio y el motor visual construidos en Rust puro**, exprimiendo cada kilobyte de memoria y cada ciclo de CPU sin sacrificar estética moderna, responsividad ni experiencia *plug & play* (sonido, red, pantallas chicas, modo Live e instalación).

---

## 1. Diagnóstico: Qué amamos de antiX vs. Qué vamos a resolver

| Aspecto | Problema en antiX actual | Solución en Reliquia OS |
| :--- | :--- | :--- |
| **Kernels** | Múltiples kernels (legacy/modern) confunden al usuario y engordan la ISO. | **Un único kernel Linux LTS moderno y confiable**, con firmware incluido y respaldo automático del kernel anterior al actualizar. |
| **Entornos / WM** | Exceso de gestores de ventanas (IceWM, Fluxbox, JWM, Herbstluftwm...) con experiencias inconsistentes. | **Un único gestor de ventanas en Rust (`ReliquiaWM`)** estilo IceWM evolucionado: ultraliviano, moderno, con búsqueda rápida, *window snapping* y estética unificada. |
| **Configuración** | Centro de control visualmente anticuado que lanza decenas de scripts/ventanas inconsistentes. | **Centro de Control nativo en Rust (`reliquia-control-center`)**, unificado, instantáneo (< 20 ms al abrir) y sin dependencias de GTK/Qt/Electron. |
| **Compatibilidad Debian sin systemd** | Algunos paquetes de Debian se rompen o carecen de scripts de servicio cuando no existe systemd. | Base **Debian Stable pura** + `runit` + `elogind` + paquetes oficiales `systemd-standalone-*` + **traductor automático en Rust de `.service` → `runit`**. |
| **Sonido** | ALSA crudo sin *hotplug*: enchufar auriculares no redirige el audio y obliga a reiniciar apps. | **PipeWire + WirePlumber** supervisado en sesión de usuario por `reliquia-session` (Rust, sin systemd): cambio automático de salida/entrada en caliente sin reiniciar programas. |
| **Red / Internet** | Herramientas poco intuitivas y ventanas no *responsive* que se cortan en pantallas chicas (800×600 / 1024×600). | **Backend NetworkManager + iwd** con **interfaz propia en Rust sobre D-Bus (`zbus`)**, 100% responsive (Flexbox/Grid desde 640×480 hasta 4K) + popover instantáneo en bandeja. |
| **Live e Instalador** | Menús de arranque recargados e instalador funcional pero poco amigable para principiantes. | **ISO Live híbrida (BIOS + UEFI)** con menú minimalista e **instalador guiado en Rust de 5 pasos**, limpio y responsive. |

---

## 2. Presupuesto Estricto de Memoria RAM (Meta: 110–155 MB / Techo absoluto: < 200 MB)

Al reemplazar demonios tradicionales fragmentados (`nm-applet`, `dunst`, `upowerd`, `xfce4-power-manager`, `rofi`, `tint2`, `pavucontrol`, `polkit-gnome`) por un **stack unificado en Rust puro**, bajamos drásticamente la memoria residente en `x86_64`:

| Componente | Tecnología elegida | Presupuesto RAM (PSS real) |
| :--- | :--- | :---: |
| **Kernel Linux LTS + buffers base** | Kernel LTS Debian/propio + `zram` (`zstd`) activado | 45 – 55 MB |
| **Init y capa de sistema** | `runit` + `eudev`/`udev` + `dbus-daemon` + `elogind` + `polkitd` | 16 – 22 MB |
| **Audio Plug & Play** | `pipewire` + `pipewire-pulse` + `wireplumber` | 12 – 18 MB |
| **Red y Conectividad** | `NetworkManager` + `iwd` (sin `wpa_supplicant` ni `nm-applet`) | 14 – 20 MB |
| **Servidor Gráfico** | `Xorg` (modo mínimo + aceleración automática / fallback limpio) | 22 – 30 MB |
| **Stack Visual Propio (Rust)** | `reliquia-session` + `ReliquiaWM` (WM + Panel + Bandeja + Notificaciones + Lanzador + Energía `sysfs` + Agente Polkit) | **6 – 12 MB** |
| **Margen y cachés menores** | `acpid` / buffers iniciales | 5 – 8 MB |
| **TOTAL EN REPOSO (COLD BOOT)** | | **~120 – 165 MB (< 200 MB)** |

> **Consumo al abrir herramientas del sistema:** Abrir `reliquia-control-center` o `reliquia-installer` consume únicamente **~3–6 MB de RAM** adicionales mientras la ventana está abierta y **0 MB** al cerrarla.
> **Multiplicador de RAM en hardware antiguo:** **`zram` con compresión `zstd`** activado por defecto (50% de la RAM física como swap comprimido en memoria) para mantener fluido incluso un equipo de 512 MB – 2 GB al abrir navegadores modernos.

---

## 3. Filosofía "Exprimir el Jugo al Milímetro" (Ingeniería 100% Rust)

Todo el ecosistema propio de Reliquia OS vive en un único **Cargo Workspace** optimizado para latencia mínima, cero bloat y mínimo consumo de memoria:

### 3.1. Motor Visual Nativo en Rust Puro (`reliquia-ui`)
En lugar de arrastrar GTK3/GTK4, Qt o Electron (que consumen 20–250 MB y dependen de stacks C/C++ pesados o GPUs OpenGL 3.3+/Vulkan), construiremos un **micro-toolkit visual propio en Rust puro** compartido por el WM, el Centro de Control y el Instalador:

| Capa del Motor Visual | Crate Rust elegido | Por qué exprime el rendimiento al milímetro |
| :--- | :--- | :--- |
| **Protocolo X11** | `x11rb` (puro Rust) | Cero enlaces C pesados; soporte nativo para `MIT-SHM`, `XRandR`, `XInput2` y `Sync`. |
| **Layout Responsive** | `taffy` | Motor **Flexbox y CSS Grid en Rust puro** (mismo motor que Servo/Dioxus): layouts 100% fluidos con breakpoints reales desde 640×480 hasta 4K. |
| **Rasterizado 2D** | `tiny-skia` | Puerto puro en Rust de Skia con **SIMD (SSE2/AVX2)**: bordes redondeados, antialiasing limpio y sombras suaves **sin requerir aceleración 3D ni Vulkan/OpenGL**. |
| **Tipografía** | `cosmic-text` (o `fontdue` + `swash`) | Shaping Unicode real, fuentes nítidas con caché de glifos en atlas compacto de memoria. |
| **Iconografía** | `resvg` / `usvg` | Iconos vectoriales SVG renderizados al tamaño exacto y cacheados como bitmaps compartidos (cero pixelación y mínimo espacio en disco). |
| **Loop de Eventos** | `calloop` / `polling` (`epoll` directo) | **Sin runtime `tokio` pesado** en demonios residentes: bucle de eventos nativo sobre `epoll` que consume **0.0% CPU en reposo**. |

### 3.2. Técnicas de Optimización Extrema
1. **Renderizado estrictamente orientado a eventos + *Dirty Rectangles*:**
   - Nada se redibuja a 60 FPS en bucle si la pantalla no cambia.
   - Al actualizarse un elemento (hover de un botón, pulso de reloj, barra de volumen), solo se rasteriza el rectángulo sucio afectado y se transfiere a Xorg mediante **X11 `MIT-SHM` (memoria compartida zero-copy)**.
2. **Arquitectura *Multi-Call Binary* (`reliquia` estilo BusyBox):**
   - Los binarios propios (`reliquia-session`, `reliquia-wm`, `reliquia-control-center`, `reliquia-installer`, `reliquia-service-bridge`) pueden compilarse como **un único binario multi-llamada** con symlinks en `/usr/bin/`.
   - **Beneficio directo:** Linux mapea las páginas de código ejecutable (`.text`) en modo solo lectura **una sola vez en RAM física** compartida entre todos los procesos propios, y reduce el tamaño total en disco de ~30 MB a **~4–7 MB comprimidos** en SquashFS.
3. **Eliminación de demonios redundantes vía acceso directo al kernel:**
   - Lectura directa de `/sys/class/power_supply` (batería), `/sys/class/backlight` (brillo), `/proc/meminfo` y eventos `netlink` (`udev`) en Rust puro → eliminamos `upowerd` y gestores de energía extra (~10–15 MB ahorrados).
   - Comunicación D-Bus nativa con **`zbus`** (Rust puro, sin `libdbus`) para hablar directo con `NetworkManager`, `BlueZ`, `elogind`, `StatusNotifierItem` y `Polkit`.
4. **Perfil de compilación agresivo (`Cargo.toml`):**
   ```toml
   [profile.release]
   opt-level = "s"       # Equilibrio óptimo entre tamaño de binario/caché L1 y velocidad
   lto = "fat"           # Optimización global entre todos los crates
   codegen-units = 1     # Máxima optimización e inlining
   panic = "abort"       # Elimina tablas de unwinding (ahorra tamaño y RAM)
   strip = "symbols"     # Binario limpio sin símbolos de debug
   ```
   *(Para el rasterizador `tiny-skia` en concreto, usar override `[profile.release.package.tiny-skia] opt-level = 3` para máxima velocidad SIMD sin inflar el resto del binario).*
5. **Control de arenas de memoria:**
   - Buffers de framebuffer reutilizados por ventana (cero realocaciones en cada frame) y `MALLOC_ARENA_MAX=2` en entorno de sesión para evitar fragmentación y retención de memoria de `glibc`.

---

## 4. Arquitectura Técnica del Sistema

```mermaid
flowchart TD
    HW["Hardware (x86_64: BIOS Legacy / UEFI, 512MB+ RAM)"] --> K["Kernel Único Linux LTS + Firmware + ZRAM (zstd)"]
    K --> INIT["PID 1: runit (arranque paralelo ultrarrápido)"]
    INIT --> SYS["Sistema: udev + dbus + elogind + polkitd"]
    INIT --> NET["Red: NetworkManager + iwd"]
    SYS --> SESS["reliquia-session (Rust, supervisor de sesión)"]
    SESS --> AUDIO["Audio: PipeWire + WirePlumber + pipewire-pulse/alsa"]
    SESS --> XORG["Servidor Gráfico: Xorg (X11 + MIT-SHM)"]
    XORG --> WM["ReliquiaWM (Rust + reliquia-ui: WM, Panel, Lanzador, Bandeja, Notificaciones, Polkit)"]
    WM --> APPS["Apps del Sistema (Rust + reliquia-ui): Control Center / Red / Sonido / Instalador"]
    SYS --> APT["Compatibilidad Debian: APT + systemd-standalone-* + reliquia-service-bridge (Rust)"]
```

---

### 4.1. Un Único Kernel Moderno y Confiable
- **Rama:** Un único **Linux LTS moderno** (rama LTS de Debian Stable/Backports).
- **Por qué uno solo:** Elimina menús confusos, achica la ISO, unifica compatibilidad con DKMS/módulos y garantiza soporte moderno de hardware y parches de seguridad.
- **Afinado clave:**
  - `PREEMPT_DYNAMIC` para respuesta instantánea del escritorio y audio sin *xruns*.
  - Compresión **`zstd`** en initramfs y SquashFS (descompresión rapidísima en CPUs antiguas).
  - Paquetes `firmware-linux-free` + `non-free-firmware` de Debian incluidos de fábrica (Wi-Fi, Bluetooth, audio y microcódigos Intel/AMD funcionando out-of-the-box).
- **Respaldo seguro:** Al actualizar el kernel vía APT, se conserva automáticamente el kernel anterior en GRUB como entrada secundaria de recuperación.

---

### 4.2. Compatibilidad Real con Debian SIN systemd
Para eliminar los problemas clásicos de incompatibilidad en sistemas Debian sin systemd:

1. **Base Debian Stable pura + repositorio overlay mínimo:**
   - El 98% de los paquetes provienen directo de los espejos oficiales de Debian Stable.
   - El repositorio propio (`repo.reliquia-os`) entrega el paquete `reliquia` (multi-call binary en Rust), temas, configuración base y `reliquia-runit-services`.
2. **Shims oficiales estándar (sin PID 1 systemd):**
   - **PID 1:** `runit` (`runit-init`), < 2 MB de RAM, supervisión nativa y arranque paralelo.
   - **Sesiones:** `elogind` + `libpam-elogind` (API `logind` para montaje USB, suspensión, brillo, Polkit y Flatpak).
   - **Compatibilidad binaria total:** Permitir `libsystemd0` (librería cliente compartida, no implica systemd PID 1; asegura que `.deb` de terceros como VS Code, Chrome, Steam o Discord instalen sin errores).
   - **Instalación de paquetes Debian modernos:** Incluir `systemd-standalone-tmpfiles` y `systemd-standalone-sysusers` (paquetes oficiales de Debian) para que cualquier `postinst` que use `tmpfiles.d` o `sysusers.d` funcione a la perfección.
3. **Puente automático de servicios en Rust (`reliquia-service-bridge`):**
   - Ejecutado desde `DPkg::Post-Invoke` en milisegundos tras cada `apt install`:
     1. Verifica si el paquete ya posee servicio nativo en `runit-services`.
     2. Si solo incluye unidades `.service` de systemd (tendencia creciente en Debian 13+), el parser en Rust traduce automáticamente directivas estándar (`Type=simple/exec/oneshot`, `ExecStart`, `ExecStartPre`, `User`, `Group`, `EnvironmentFile`, `WorkingDirectory`, `Restart`) a un script `run` de `runit` limpio y seguro.
     3. Informa claramente en consola si una unidad compleja requiere revisión manual.
4. **Control de bloat:** `APT::Install-Recommends "false";` por defecto para evitar que instalar una utilidad simple arrastre medio GNOME/KDE.

---

### 4.3. Sonido 100% Plug & Play y Automático (PipeWire + WirePlumber sin systemd)
- **Motor:** **PipeWire + WirePlumber** + `pipewire-pulse` + `pipewire-alsa` + `libspa-0.2-bluetooth`.
- **Comportamiento automático:**
  - Al conectar auriculares (jack 3.5 mm, DAC USB o Bluetooth), WirePlumber detecta el evento, cambia el *default sink* y **mueve en caliente todos los flujos activos** (navegador, reproductor, llamadas) sin reiniciar ninguna aplicación.
  - Al desconectarlos, retorna automáticamente a los parlantes (con opción de silenciar automáticamente al desenchufar).
  - Al usar micrófono Bluetooth en videollamadas, cambia automáticamente entre perfil A2DP (alta calidad) y HFP/HSP.
- **Supervisión sin systemd (`reliquia-session` en Rust):**
  - Levanta en orden determinista `dbus-daemon --session` → `pipewire` → `pipewire-pulse` → `wireplumber` → `ReliquiaWM`.
  - Supervisa procesos hijos vía `pidfd`/`waitpid`: si `pipewire` o `wireplumber` cae, lo reinicia automáticamente en < 100 ms sin cortar la sesión.
  - Prioridad de audio en tiempo real otorgada por `/etc/security/limits.d/95-pipewire.conf` para el grupo `audio`.
- **Control en Rust:** Mezclador integrado directo en el popover del panel y en el Centro de Control usando `pipewire-rs` (cambio de dispositivo en 1 clic + volumen por aplicación, sin necesitar `pavucontrol`).

---

### 4.4. Un Único Gestor de Ventanas Moderno en Rust: `ReliquiaWM`
Inspirado en la filosofía monolítica y rápida de IceWM, pero diseñado desde cero en **Rust + `x11rb` + `reliquia-ui`**:

- **Todo integrado en un único proceso ultraliviano (< 12 MB RAM):**
  - Gestor de ventanas (ICCCM + EWMH estricto para compatibilidad impecable con navegadores, juegos fullscreen, MPV, LibreOffice y apps Electron).
  - Panel inferior elegante con lista de ventanas, workspaces, reloj y bandeja moderna (**StatusNotifierItem via `zbus`** + fallback XEmbed).
  - **Menú de inicio con búsqueda instantánea (`Super`):** Indexa `.desktop` en memoria y filtra en < 1 ms mientras escribís.
  - **Window Snapping moderno:** Arrastrar ventanas a bordes izquierdo/derecho/superior o atajos `Super + Flechas` (mitades, cuadrantes y maximizar).
  - **`Alt + Tab` visual:** Tarjeta centrada nítida con iconos vectoriales y títulos claros.
  - **Notificaciones integradas:** Implementa `org.freedesktop.Notifications` vía `zbus` dentro del propio WM (cero demonio externo).
  - **XRandR Plug & Play:** Al conectar HDMI/VGA/DisplayPort, detecta el evento `RandR` y muestra un overlay minimalista (*Duplicar / Extender / Solo externo*).
  - **Agente Polkit integrado:** Diálogo de contraseña limpio en `reliquia-ui` cuando una acción requiere privilegios de administrador.
  - **Temas Claro y Oscuro unificados:** Un solo archivo de paleta genera automáticamente la apariencia de `ReliquiaWM`, `reliquia-ui` y un tema CSS armonizado para apps GTK/Qt de Debian que el usuario instale.

---

### 4.5. Red e Internet 100% Responsive (en Rust + `zbus`)
- **Backend:** `NetworkManager` + **`iwd`** (backend Wi-Fi rápido y ligero de Intel, sin `wpa_supplicant`). Soporta Wi-Fi WPA2/WPA3, Ethernet, tethering USB de celulares y VPNs (WireGuard/OpenVPN).
- **Frontend en Rust (`reliquia-ui` + `zbus`):**
  1. **Popover instantáneo desde la bandeja:** Lista de redes Wi-Fi con fuerza de señal SVG, campo de contraseña inline y botón de conectar. Sin abrir ventanas gigantes.
  2. **Módulo completo en el Centro de Control:** IP estática, DNS personalizados, Proxy, VPN y perfiles guardados.
- **Responsividad garantizada matemáticamente por `taffy` (Flexbox/Grid):**
  - Certificado en **640×480**, **800×600**, **1024×600** y **1366×768**.
  - **Breakpoints dinámicos:** Por debajo de `720 px` de ancho, la barra lateral colapsa a navegación apilada/drawer superior; toda lista larga tiene scroll suave táctil/rueda/teclado y las barras de acción ("Guardar", "Conectar") permanecen siempre fijas y visibles.

---

### 4.6. Centro de Control Unificado (`reliquia-control-center`)
Una sola ventana nativa en Rust (`reliquia-ui`), rápida como un rayo y coherente visualmente:

1. **Internet y Red** (Wi-Fi, Cable, VPN, Proxy, Tethering).
2. **Sonido** (Salida/Entrada en 1 clic, volumen por aplicación en vivo con `pipewire-rs`, micrófono, prueba de parlantes, Bluetooth).
3. **Pantalla y Apariencia** (Resoluciones XRandR, múltiples monitores, tema Claro/Oscuro, escala/tamaño de fuente, fondo de pantalla).
4. **Dispositivos y Energía** (Teclado, touchpad, Bluetooth vía `zbus`/BlueZ, ahorro de energía/brillo vía `sysfs` + `elogind`, impresoras CUPS).
5. **Software y Actualizaciones** (Interfaz simple y responsive sobre APT con barra de progreso real).
6. **Sistema** (Usuarios, idioma, fecha/hora, gestor visual de servicios `runit`, monitor de RAM/CPU en vivo).

---

### 4.7. Modo Live e Instalador Sencillo (`reliquia-installer`)
#### ISO Live Híbrida (BIOS Legacy + UEFI)
- Compresión **SquashFS (`zstd`)** + `overlayfs` en RAM.
- Arranque GRUB limpio con 3 opciones claras:
  1. `Probar Reliquia OS (Modo Live)`
  2. `Instalar Reliquia OS`
  3. `Modo Seguro (Gráficos compatibles / nomodeset)`
- Soporte opcional `toram` (para equipos con >= 2 GB RAM) y persistencia USB configurable.

#### Instalador Propio en Rust (5 pasos, ~4 MB RAM, 100% responsive en 800×600)
1. **Idioma y Teclado:** Selección clara con campo de prueba inmediato.
2. **Red (opcional):** Mini selector Wi-Fi integrado en `reliquia-ui`.
3. **Disco:**
   - *Borrar disco e instalar* (checkbox opcional de cifrado LUKS).
   - *Instalar junto a otro sistema operativo* (redimensionado asistido).
   - *Particionado manual*.
4. **Cuenta:** Usuario, contraseña y nombre del equipo.
5. **Resumen e Instalación:** Ejecución supervisada de particionado (`sfdisk`/`parted`), formateo (`mkfs.ext4`/`mkfs.vfat`), despliegue rápido (`unsquashfs`), configuración de `fstab`/locales/usuario e instalación automática de GRUB (UEFI o BIOS según el arranque detectado).

---

## 5. Aplicaciones Base de Usuario (Livianas y Compatibles)

El usuario puede instalar cualquier paquete de Debian vía APT, pero de fábrica incluimos solo esenciales muy livianos:

| Función | Elección | Motivo |
| :--- | :--- | :--- |
| **Gestor de archivos** | `PCManFM` (o a mediano plazo explorador nativo en `reliquia-ui`) | Montaje USB automático vía `gvfs` + `elogind`, muy bajo consumo. |
| **Terminal** | `alacritty` (si hay GL) / `sakura` o terminal ligera en Rust (CPU/SHM) | Respuesta instantánea incluso sin GPU 3D. |
| **Editor de texto** | `Mousepad` o editor minimalista en `reliquia-ui` | Liviano y directo. |
| **Visor imágenes / PDF** | `Viewnior` / `MuPDF` | Apertura instantánea, < 10 MB RAM. |
| **Multimedia** | `mpv` | El estándar de eficiencia en reproducción de video/audio. |
| **Navegador web** | `Firefox ESR` (perfil optimizado de RAM) o selector en primer arranque | Permite mantener la ISO base aún más compacta y dar elección al usuario. |

---

## 6. Estructura del Monorepo e Infraestructura de Build + QA

```text
reliquia/
├── Cargo.toml                     # Workspace Rust unificado (perfil release optimizado)
├── crates/
│   ├── reliquia-core/             # Config, paletas, IPC, sysfs (batería/brillo/RAM)
│   ├── reliquia-ui/               # Motor visual: x11rb + MIT-SHM + taffy + tiny-skia + cosmic-text + resvg
│   ├── reliquia-dbus/             # Clientes zbus (NetworkManager, BlueZ, elogind, Polkit, SNI)
│   ├── reliquia-audio/            # Integración PipeWire/WirePlumber (pipewire-rs)
│   ├── reliquia-session/          # Supervisor de sesión de usuario (dbus + pipewire + wm)
│   ├── reliquia-wm/               # Gestor de ventanas + panel + lanzador + bandeja + notificaciones
│   ├── reliquia-control-center/   # Centro de control unificado y responsive
│   ├── reliquia-installer/        # Instalador gráfico de 5 pasos
│   ├── reliquia-service-bridge/   # Traductor .service -> runit (hook APT/dpkg)
│   └── reliquia-bin/              # Binario multi-call único (`reliquia`)
├── build/                         # Scripts reproducibles (mmdebstrap, squashfs, xorriso, .deb)
├── config/                        # Overlays rootfs (/etc, runit, PipeWire, NetworkManager, APT)
├── assets/                        # Iconos SVG, fuentes, temas GTK/Qt armonizados
├── tests/                         # Suite QEMU automatizada (RAM, audio hotplug, UI 800x600)
└── plan.md
```

### Quality Gates Automatizados en QEMU/KVM
Cada compilación se valida automáticamente contra 3 perfiles virtuales:
1. **Perfil "Netbook Reliquia" (512 MB RAM, 1 vCPU, 800×600, BIOS Legacy):**
   - Arranque completo exitoso, **RAM en reposo < 200 MB** (objetivo < 165 MB), captura automática de pantallas verificando que Red, Control Center e Instalador no tengan ningún elemento cortado ni desbordado.
2. **Perfil "Audio & Hotplug" (1 GB RAM, 2 vCPU, 1366×768, UEFI):**
   - Prueba automatizada con stream de audio activo + conexión/desconexión de dispositivo de audio USB virtual en QEMU verificando migración automática del stream sin reiniciar el proceso reproductor.
3. **Perfil "Compatibilidad Debian" (2 GB RAM):**
   - Instalación vía `apt install` de paquetes reales exigentes (`openssh-server`, `cups`, `nginx`, `docker.io`, `libreoffice`, `.deb` externos) verificando resolución de dependencias, hooks `tmpfiles`/`sysusers` y arranque en `runit`.
4. **Perfilado de Memoria:**
   - Medición automática de PSS/RSS por proceso con `smem` y perfilado de heap con `DHAT` en `reliquia-wm` y `reliquia-ui` para detectar cualquier fuga o exceso de memoria.

---

## 7. Hoja de Ruta (Roadmap por Fases)

### Fase 0: Workspace Rust, Pipeline Base y Banco QEMU (Semanas 1–2)
- [x] Inicializar Cargo Workspace (`Cargo.toml` con perfiles extremos) y estructura de `crates/` + `build/`.
- [x] Crear script reproducible con `mmdebstrap` para generar un rootfs Debian Stable + `runit` + kernel LTS único.
- [x] Montar pruebas en **QEMU** con reporte automático de RAM (`free` / `smem`).
- **Entregable:** Imagen booteable en TTY con `runit`, `< 70 MB` RAM.

### Fase 1: Sistema Base "Core" sin systemd + Plug & Play (Semanas 3–6)
- [x] Integrar `elogind`, `polkitd`, `dbus`, `systemd-standalone-tmpfiles`, `systemd-standalone-sysusers` y `zram`.
- [x] Desarrollar `reliquia-session` en Rust (supervisión de sesión sin systemd: D-Bus + PipeWire + WirePlumber + WM).
- [x] Configurar **PipeWire + WirePlumber** y validar *hotplug* automático (jack/USB/Bluetooth) sin reiniciar apps.
- [x] Configurar **NetworkManager + iwd** y construir el cliente `reliquia-dbus` (`zbus`).
- [x] Implementar `reliquia-service-bridge` en Rust (hook APT `.service` → `runit`).
- **Entregable:** Base Debian sin systemd completa, con audio/red automáticos y pruebas de compatibilidad APT pasando.

### Fase 2: Motor Visual `reliquia-ui` (Semanas 7–11)
- [x] Construir backend `x11rb` + `MIT-SHM` + tracking de *dirty rectangles* + loop `calloop`/`epoll` (0% CPU en idle).
- [x] Integrar layout responsive `taffy` (Flexbox/Grid + scrollbars fluidos + breakpoints `< 720 px`).
- [x] Integrar `tiny-skia` + `cosmic-text` + `resvg` (renderizado 2D nítido sin GPU 3D).
- [x] Crear catálogo base de widgets modernos (botones, toggles, sliders, inputs de texto/contraseña, listas virtuales, tabs, popovers, diálogos) con temas Claro y Oscuro.
- **Entregable:** Demo funcional de `reliquia-ui` corriendo en 640×480 y 1920×1080 en < 4 MB de RAM y < 20 ms de arranque.
  - *Estado (8 dic 2026 — **Completada y verificada en QEMU, 25/25 gates PASS**):* `reliquia ui-demo` validado en QEMU (512 MiB RAM, 1 vCPU, KVM) sobre `Xvfb` + `MIT-SHM` con **5,6 ms** de primer cuadro y **1,24 MB** de RAM anónima en `640×480`, **18,7 ms** y **1,32 MB** de RAM anónima en `1920×1080`, **0,0 % CPU / 0 despertares** en reposo, portapapeles X11 (`CLIPBOARD`/`PRIMARY`), deshacer/rehacer, doble clic, pestañas con scroll horizontal, interacción real automatizada (`xdotool`/`xclip`/teclas muertas), fuentes `Cascadia Code`/`DejaVu` y `xserver-xorg-core` en el rootfs (`reliquia` **4,17 MiB**, **30/30** capturas QA sin desbordes). Base lista para iniciar Fase 3 (`ReliquiaWM`).

### Fase 3: Gestor de Ventanas `ReliquiaWM` (Semanas 12–17)
- [ ] Núcleo X11/XCB en Rust: gestión de ventanas, foco, workspaces, cumplimiento ICCCM/EWMH y *window snapping*.
- [ ] Panel integrado, barra de tareas, bandeja (`SNI` + XEmbed), reloj y popovers de Red, Sonido y Batería (`sysfs`).
- [ ] Lanzador con búsqueda instantánea (`Super`), `Alt+Tab`, notificaciones (`org.freedesktop.Notifications`), agente Polkit y selector XRandR plug & play.
- **Entregable:** Escritorio completo en Rust puro operando por debajo de **165 MB de RAM en frío**.

### Fase 4: Centro de Control Responsive (Semanas 18–21)
- [ ] Construir `reliquia-control-center` sobre `reliquia-ui` con navegación adaptativa.
- [ ] Módulos completos: **Red** (`zbus`/NetworkManager), **Sonido** (`pipewire-rs`), **Pantalla/Apariencia** (XRandR + sincronizador de temas GTK/Qt), **Energía/Bluetooth**, **Actualizaciones (APT)** y **Servicios `runit`**.
- **Entregable:** Configuración 100% unificada, validada en 640×480 y 800×600.

### Fase 5: Modo Live, Instalador en Rust y Release 1.0 (Semanas 22–26)
- [ ] Pipeline de **ISO Live híbrida (BIOS + UEFI)** con SquashFS `zstd` y GRUB minimalista.
- [ ] Desarrollar `reliquia-installer` sobre `reliquia-ui` (5 pasos, particionado asistido/manual/LUKS).
- [ ] Empaquetar todo en el **binario multi-call `reliquia`**, auditar RAM con `smem`/`DHAT` y probar en hardware real variado.
- [ ] Publicar repositorio APT y liberar **Reliquia OS 1.0**.

---

## 8. Riesgos Técnicos y Mitigaciones

| Riesgo | Impacto | Mitigación concreta |
| :--- | :---: | :--- |
| **Construir un toolkit UI propio (`reliquia-ui`) + WM desde cero** | Alto | Mantener el conjunto de widgets estrictamente acotado a lo que necesita el SO (~15 widgets sólidos), apoyarse en crates probados (`taffy`, `tiny-skia`, `cosmic-text`, `resvg`, `x11rb`) en lugar de reinventar algoritmos de texto, SVG o Flexbox. |
| **Casos borde en ICCCM/EWMH del WM** (juegos fullscreen, Electron, Java, IME) | Alto | Pruebas tempranas con apps reales (Firefox, MPV, LibreOffice, VS Code, juegos SDL) y suite de tests X11 automatizados en `Xvfb`/QEMU. |
| **Tamaño de binarios Rust o consumo por crates pesados** | Medio | Prohibir dependencias infladas (evitar `tokio` full, usar `zbus` en modo mínimo / `blocking` o `smol`), activar `lto = "fat"`, `opt-level = "s"`, `panic = "abort"`, y unificar en binario *multi-call* para compartir `.text` en RAM. |
| **Paquetes Debian futuros asumiendo systemd PID 1** | Medio | `systemd-standalone-*`, `elogind`, `libsystemd0` y evolución continua de `reliquia-service-bridge` probado contra Debian Testing. |
| **Rendimiento de renderizado por software en CPUs muy viejas** | Medio | *Dirty-rectangle tracking* estricto + caché de glifos/SVGs + `MIT-SHM` zero-copy + `tiny-skia` con `opt-level = 3` (SIMD): solo dibuja los píxeles que cambiaron y consume 0% CPU en reposo. |
