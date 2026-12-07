//! Aplicaciones: el contrato [`App`], la ventana real ([`run`]) y el modo sin servidor X
//! ([`render_headless`]) que usan las pruebas y las capturas de QA.

use std::sync::OnceLock;
use std::time::Instant;

use crate::ThemeMode;
use crate::ui::Ui;
use crate::widget::Action;

static PROCESS_START: OnceLock<Instant> = OnceLock::new();

/// Marca el inicio del proceso (llamalo primero en `main`) para medir el arranque real.
pub fn mark_process_start() {
    let _ = PROCESS_START.set(Instant::now());
}

pub(crate) fn process_start() -> Instant {
    *PROCESS_START.get_or_init(Instant::now)
}

#[derive(Debug, Clone)]
pub struct WindowConfig {
    pub title: String,
    /// Clase de ventana (`WM_CLASS`), p. ej. `reliquia-control-center`.
    pub app_id: String,
    /// Tamaño inicial en píxeles lógicos.
    pub width: u32,
    pub height: u32,
    pub min_width: u32,
    pub min_height: u32,
    pub theme: ThemeMode,
    /// Escala fija; si es `None` se toma de `RELIQUIA_SCALE` o de `Xft.dpi`.
    pub scale: Option<f32>,
    /// Imprime tiempos de arranque y memoria tras el primer cuadro.
    pub bench: bool,
    /// Cierra la ventana tras el primer cuadro (para medir arranque en QA).
    pub exit_after_first_frame: bool,
}

impl WindowConfig {
    pub fn new(title: impl Into<String>, app_id: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            app_id: app_id.into(),
            width: 960,
            height: 640,
            min_width: 320,
            min_height: 240,
            theme: ThemeMode::Light,
            scale: None,
            bench: false,
            exit_after_first_frame: false,
        }
    }

    pub fn size(mut self, w: u32, h: u32) -> Self {
        self.width = w;
        self.height = h;
        self
    }

    pub fn theme(mut self, mode: ThemeMode) -> Self {
        self.theme = mode;
        self
    }
}

/// Una aplicación de `reliquia-ui`: arma su árbol y reacciona a acciones.
pub trait App {
    fn build(&mut self, ui: &mut Ui);

    fn action(&mut self, _ui: &mut Ui, _action: Action) {}

    /// La ventana cambió de tamaño; `crossed` indica si cruzó el breakpoint de 720 px.
    fn resized(&mut self, _ui: &mut Ui, _crossed: bool) {}

    /// Se llama en cada vuelta del bucle; devolvé cuándo querés que te despierten.
    fn tick(&mut self, _ui: &mut Ui, _now: Instant) -> Option<Instant> {
        None
    }

    fn should_close(&self) -> bool {
        false
    }
}

/// Entrega a la app las acciones pendientes (y las que generen sus reacciones).
pub(crate) fn pump_actions(ui: &mut Ui, app: &mut impl App) {
    for _ in 0..16 {
        let actions = ui.take_actions();
        if actions.is_empty() {
            break;
        }
        for a in actions {
            app.action(ui, a);
        }
    }
}

/// Abre la ventana y corre el bucle de eventos hasta que se cierre.
pub fn run(config: WindowConfig, app: impl App) -> Result<RunReport, crate::backend::Error> {
    crate::backend::x11::run(config, app)
}

/// Arma la interfaz sin servidor X y devuelve el PNG de la ventana entera.
pub fn render_headless(config: &WindowConfig, app: &mut impl App) -> (Ui, Vec<u8>) {
    let scale = config.scale.unwrap_or(1.0);
    let pw = (config.width as f32 * scale).round() as u32;
    let ph = (config.height as f32 * scale).round() as u32;
    let trace = std::env::var_os("RELIQUIA_TRACE").is_some();
    let t = Instant::now();
    let mut ui = Ui::new(config.theme, scale, pw, ph);
    app.build(&mut ui);
    pump_actions(&mut ui, app);
    let built = t.elapsed();
    ui.update();
    let laid = t.elapsed();
    let mut buf = vec![0u8; (pw * ph * 4) as usize];
    ui.invalidate_all();
    ui.render(&mut buf, pw, ph);
    let painted = t.elapsed();
    ui.invalidate_all();
    ui.render(&mut buf, pw, ph);
    let warm = t.elapsed() - painted;
    if trace {
        eprintln!(
            "armado {:.2} ms · layout {:.2} ms · pintado en frío {:.2} ms · pintado en caliente {:.2} ms",
            built.as_secs_f64() * 1e3,
            (laid - built).as_secs_f64() * 1e3,
            (painted - laid).as_secs_f64() * 1e3,
            warm.as_secs_f64() * 1e3
        );
    }
    let png = crate::paint::encode_png_bgra(&buf, pw, ph).unwrap_or_default();
    (ui, png)
}

/// Memoria del proceso según `/proc/self/smaps_rollup` (kB).
#[derive(Debug, Default, Clone, Copy)]
pub struct MemoryReport {
    pub rss_kb: u64,
    pub pss_kb: u64,
    /// Memoria anónima privada (montículo, pilas): lo que de verdad es «nuestro».
    pub private_anon_kb: u64,
    /// Parte compartida con Xorg (el segmento MIT-SHM), contada en PSS a medias.
    pub shmem_kb: u64,
}

impl MemoryReport {
    pub fn read() -> Self {
        let mut r = Self::default();
        let Ok(s) = std::fs::read_to_string("/proc/self/smaps_rollup") else { return r };
        for line in s.lines() {
            let mut it = line.split_whitespace();
            let (Some(k), Some(v)) = (it.next(), it.next()) else { continue };
            let v: u64 = v.parse().unwrap_or(0);
            match k {
                "Rss:" => r.rss_kb = v,
                "Pss:" => r.pss_kb = v,
                "Pss_Anon:" => r.private_anon_kb = v,
                "Pss_Shmem:" => r.shmem_kb = v,
                _ => {}
            }
        }
        r
    }
}

/// Resultado de una sesión de ventana (para `--bench`).
#[derive(Debug, Default, Clone, Copy)]
pub struct RunReport {
    /// Desde el inicio del proceso hasta el primer cuadro visible.
    pub first_frame_ms: f64,
    pub memory_after_first_frame: MemoryReport,
    pub shm: bool,
    pub frames: u64,
}
