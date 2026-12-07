//! Ventana X11 con `x11rb`, búfer MIT-SHM sobre `memfd` y bucle de eventos sobre `epoll`.
//!
//! Flujo de un cuadro:
//! 1. Se vacía la cola de eventos X (los movimientos del puntero se fusionan).
//! 2. La app recibe las acciones que generaron los widgets.
//! 3. [`Ui::render`] pinta solo los rectángulos sucios, directo en el segmento compartido.
//! 4. `ShmPutImage` por rectángulo y una ida y vuelta para saber que Xorg ya leyó.
//! 5. Se duerme en `epoll` hasta el próximo evento o temporizador: 0 % de CPU en reposo.

use std::os::fd::{AsFd, AsRawFd, OwnedFd};
use std::ptr::NonNull;
use std::time::{Duration, Instant};

use polling::{Event as PollEvent, Events, Poller};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::properties::WmSizeHints;
use x11rb::protocol::Event as XEvent;
use x11rb::protocol::shm::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{
    AtomEnum, ConnectionExt as _, CreateGCAux, CreateWindowAux, EventMask, Gravity, ImageFormat, ImageOrder,
    PropMode, VisualClass, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT};

use super::Error;
use super::keyboard::Keyboard;
use crate::app::{App, MemoryReport, RunReport, WindowConfig, process_start, pump_actions};
use crate::event::{CursorShape, PointerButton};
use crate::geom::IRect;
use crate::theme::{Theme, Tok};
use crate::ui::Ui;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        WM_PROTOCOLS,
        WM_DELETE_WINDOW,
        _NET_WM_NAME,
        _NET_WM_PID,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_NORMAL,
        UTF8_STRING,
    }
}

/// Píxeles por notch de rueda.
const WHEEL_STEP: f32 = 48.0;

/// Segmento MIT-SHM respaldado por un `memfd` mapeado en este proceso y en Xorg.
struct ShmBuffer {
    seg: shm::Seg,
    ptr: NonNull<u8>,
    cap: usize,
}

impl ShmBuffer {
    fn new(conn: &RustConnection, bytes: usize) -> Result<Self, Error> {
        // Margen para que agrandar la ventana de a poco no recree el segmento a cada paso.
        let cap = (bytes + bytes / 4).div_ceil(64 * 1024) * 64 * 1024;
        let fd: OwnedFd = rustix::fs::memfd_create("reliquia-ui", rustix::fs::MemfdFlags::CLOEXEC)
            .map_err(std::io::Error::from)?;
        rustix::fs::ftruncate(&fd, cap as u64).map_err(std::io::Error::from)?;
        // SAFETY: mapeo nuevo de un memfd propio, del tamaño recién fijado; se libera en Drop.
        let ptr = unsafe {
            rustix::mm::mmap(
                std::ptr::null_mut(),
                cap,
                rustix::mm::ProtFlags::READ | rustix::mm::ProtFlags::WRITE,
                rustix::mm::MapFlags::SHARED,
                &fd,
                0,
            )
        }
        .map_err(std::io::Error::from)?;
        let seg = conn.generate_id()?;
        // El descriptor viaja al servidor (SCM_RIGHTS); el mapeo local sigue válido.
        conn.shm_attach_fd(seg, fd, false)?.check()?;
        Ok(Self { seg, ptr: NonNull::new(ptr.cast()).expect("mmap no devuelve nulo"), cap })
    }

    fn bytes(&mut self, len: usize) -> &mut [u8] {
        // SAFETY: `len <= cap` (lo garantiza `ensure`), el mapeo vive mientras viva `self`.
        unsafe { std::slice::from_raw_parts_mut(self.ptr.as_ptr(), len.min(self.cap)) }
    }

    fn release(self, conn: &RustConnection) {
        let _ = conn.shm_detach(self.seg);
        // SAFETY: es el mismo mapeo creado en `new`, y nadie más lo referencia.
        unsafe {
            let _ = rustix::mm::munmap(self.ptr.as_ptr().cast(), self.cap);
        }
    }
}

enum Backbuffer {
    Shm(ShmBuffer),
    /// Sin MIT-SHM (servidor remoto, Xephyr viejo): `PutImage` por la conexión.
    Local(Vec<u8>),
}

struct Window {
    conn: RustConnection,
    win: u32,
    gc: u32,
    depth: u8,
    atoms: Atoms,
    size: (u32, u32),
    buffer: Backbuffer,
    shm_ok: bool,
    cursors: [u32; 3],
    cursor: CursorShape,
}

impl Window {
    fn ensure_buffer(&mut self) -> Result<(), Error> {
        let need = (self.size.0 * self.size.1 * 4) as usize;
        match &mut self.buffer {
            Backbuffer::Shm(s) if s.cap >= need => return Ok(()),
            Backbuffer::Local(v) if v.len() >= need => return Ok(()),
            _ => {}
        }
        if self.shm_ok {
            let fresh = ShmBuffer::new(&self.conn, need);
            match fresh {
                Ok(s) => {
                    if let Backbuffer::Shm(old) = std::mem::replace(&mut self.buffer, Backbuffer::Shm(s)) {
                        old.release(&self.conn);
                    }
                    return Ok(());
                }
                Err(e) => {
                    eprintln!("reliquia-ui: MIT-SHM no disponible ({e}); uso PutImage");
                    self.shm_ok = false;
                }
            }
        }
        if let Backbuffer::Shm(old) = std::mem::replace(&mut self.buffer, Backbuffer::Local(Vec::new())) {
            old.release(&self.conn);
        }
        if let Backbuffer::Local(v) = &mut self.buffer {
            v.resize(need, 0);
            v.shrink_to(need);
        }
        Ok(())
    }

    fn pixels(&mut self) -> &mut [u8] {
        let need = (self.size.0 * self.size.1 * 4) as usize;
        match &mut self.buffer {
            Backbuffer::Shm(s) => s.bytes(need),
            Backbuffer::Local(v) => &mut v[..need],
        }
    }

    fn present(&mut self, rects: &[IRect]) -> Result<(), Error> {
        if rects.is_empty() {
            return Ok(());
        }
        let (w, h) = self.size;
        match &self.buffer {
            Backbuffer::Shm(s) => {
                for r in rects {
                    self.conn.shm_put_image(
                        self.win,
                        self.gc,
                        w as u16,
                        h as u16,
                        r.x as u16,
                        r.y as u16,
                        r.w as u16,
                        r.h as u16,
                        r.x as i16,
                        r.y as i16,
                        self.depth,
                        ImageFormat::Z_PIXMAP.into(),
                        false,
                        s.seg,
                        0,
                    )?;
                }
                // Ida y vuelta: al volver, Xorg ya copió el segmento y podemos volver a pintar.
                self.conn.get_input_focus()?.reply()?;
            }
            Backbuffer::Local(v) => {
                let max = self.conn.maximum_request_bytes().saturating_sub(64).max(4096);
                for r in rects {
                    let row = (r.w * 4) as usize;
                    let rows_per = (max / row.max(1)).max(1);
                    let mut y = r.y;
                    while y < r.bottom() {
                        let n = (rows_per as i32).min(r.bottom() - y);
                        let mut data = Vec::with_capacity(row * n as usize);
                        for yy in y..y + n {
                            let start = ((yy as u32 * w + r.x as u32) * 4) as usize;
                            data.extend_from_slice(&v[start..start + row]);
                        }
                        self.conn.put_image(
                            ImageFormat::Z_PIXMAP,
                            self.win,
                            self.gc,
                            r.w as u16,
                            n as u16,
                            r.x as i16,
                            y as i16,
                            0,
                            self.depth,
                            &data,
                        )?;
                        y += n;
                    }
                }
                let _ = h;
            }
        }
        Ok(())
    }

    fn set_cursor(&mut self, shape: CursorShape) -> Result<(), Error> {
        if shape == self.cursor {
            return Ok(());
        }
        self.cursor = shape;
        let c = match shape {
            CursorShape::Default => self.cursors[0],
            CursorShape::Text => self.cursors[1],
            CursorShape::Pointer => self.cursors[2],
        };
        self.conn.change_window_attributes(self.win, &x11rb::protocol::xproto::ChangeWindowAttributesAux::new().cursor(c))?;
        Ok(())
    }
}

fn pixel(theme: &Theme, tok: Tok) -> u32 {
    let c = theme.color(tok);
    (u32::from(c.r) << 16) | (u32::from(c.g) << 8) | u32::from(c.b)
}

fn detect_scale(db: &x11rb::resource_manager::Database) -> f32 {
    if let Some(s) = std::env::var("RELIQUIA_SCALE").ok().and_then(|v| v.parse::<f32>().ok()) {
        return s.clamp(0.5, 4.0);
    }
    match db.get_value::<u32>("Xft.dpi", "") {
        Ok(Some(dpi)) if dpi > 96 => ((dpi as f32 / 96.0) * 4.0).round() / 4.0,
        _ => 1.0,
    }
}

fn button(detail: u8) -> Option<PointerButton> {
    match detail {
        1 => Some(PointerButton::Primary),
        2 => Some(PointerButton::Middle),
        3 => Some(PointerButton::Secondary),
        _ => None,
    }
}

pub fn run(config: WindowConfig, mut app: impl App) -> Result<RunReport, Error> {
    let started = process_start();
    let trace = std::env::var_os("RELIQUIA_TRACE").is_some();
    let mark = |what: &str| {
        if trace {
            eprintln!("[{:7.2} ms] {what}", started.elapsed().as_secs_f64() * 1000.0);
        }
    };
    mark("run()");
    let (conn, screen_num) = x11rb::connect(None)?;
    let atoms_cookie = Atoms::new(&conn)?;
    let shm_cookie = conn.shm_query_version()?;
    let setup = conn.setup();
    let screen = setup.roots[screen_num].clone();

    // Visual: TrueColor 24 bits, BGRX little-endian (lo que pinta `tiny-skia` con R↔B).
    let visual_ok = screen.allowed_depths.iter().flat_map(|d| d.visuals.iter()).any(|v| {
        v.visual_id == screen.root_visual
            && v.class == VisualClass::TRUE_COLOR
            && v.red_mask == 0x00ff_0000
            && v.green_mask == 0x0000_ff00
            && v.blue_mask == 0x0000_00ff
    });
    let bpp32 = setup.pixmap_formats.iter().any(|f| f.depth == screen.root_depth && f.bits_per_pixel == 32);
    if !visual_ok || !bpp32 || setup.image_byte_order != ImageOrder::LSB_FIRST || screen.root_depth < 24 {
        return Err(Error::UnsupportedVisual(format!(
            "profundidad {}, orden {:?}",
            screen.root_depth, setup.image_byte_order
        )));
    }

    mark("conectado a X");
    let db = x11rb::resource_manager::new_from_default(&conn)?;
    let scale = config.scale.unwrap_or_else(|| detect_scale(&db));
    let pw = ((config.width as f32 * scale).round() as u32).min(u32::from(screen.width_in_pixels));
    let ph = ((config.height as f32 * scale).round() as u32).min(u32::from(screen.height_in_pixels));
    let theme = Theme::new(config.theme);

    let win = conn.generate_id()?;
    let aux = CreateWindowAux::new()
        .background_pixel(pixel(&theme, Tok::Canvas))
        .bit_gravity(Gravity::NORTH_WEST)
        .event_mask(
            EventMask::EXPOSURE
                | EventMask::STRUCTURE_NOTIFY
                | EventMask::KEY_PRESS
                | EventMask::BUTTON_PRESS
                | EventMask::BUTTON_RELEASE
                | EventMask::POINTER_MOTION
                | EventMask::ENTER_WINDOW
                | EventMask::LEAVE_WINDOW
                | EventMask::FOCUS_CHANGE,
        );
    conn.create_window(
        COPY_DEPTH_FROM_PARENT,
        win,
        screen.root,
        0,
        0,
        pw as u16,
        ph as u16,
        0,
        WindowClass::INPUT_OUTPUT,
        COPY_FROM_PARENT,
        &aux,
    )?;
    let gc = conn.generate_id()?;
    conn.create_gc(gc, win, &CreateGCAux::new().graphics_exposures(0))?;

    let atoms = atoms_cookie.reply()?;
    conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_NAME, AtomEnum::STRING, config.title.as_bytes())?;
    conn.change_property8(PropMode::REPLACE, win, atoms._NET_WM_NAME, atoms.UTF8_STRING, config.title.as_bytes())?;
    let class = format!("{}\0Reliquia\0", config.app_id);
    conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_CLASS, AtomEnum::STRING, class.as_bytes())?;
    conn.change_property32(PropMode::REPLACE, win, atoms.WM_PROTOCOLS, AtomEnum::ATOM, &[atoms.WM_DELETE_WINDOW])?;
    conn.change_property32(PropMode::REPLACE, win, atoms._NET_WM_PID, AtomEnum::CARDINAL, &[std::process::id()])?;
    conn.change_property32(
        PropMode::REPLACE,
        win,
        atoms._NET_WM_WINDOW_TYPE,
        AtomEnum::ATOM,
        &[atoms._NET_WM_WINDOW_TYPE_NORMAL],
    )?;
    let mut hints = WmSizeHints::new();
    hints.min_size = Some(((config.min_width as f32 * scale) as i32, (config.min_height as f32 * scale) as i32));
    hints.set_normal_hints(&conn, win)?;

    let handle = x11rb::cursor::Handle::new(&conn, screen_num, &db).ok().and_then(|c| c.reply().ok());
    let cursors = match handle {
        Some(h) => [
            h.load_cursor(&conn, "left_ptr").unwrap_or(0),
            h.load_cursor(&conn, "xterm").unwrap_or(0),
            h.load_cursor(&conn, "hand2").unwrap_or(0),
        ],
        None => [0, 0, 0],
    };

    let shm_ok = shm_cookie.reply().map(|v| (v.major_version, v.minor_version) >= (1, 2)).unwrap_or(false)
        && std::env::var_os("RELIQUIA_NO_SHM").is_none();

    // La interfaz se arma antes de mapear: el primer Expose ya tiene qué mostrar.
    mark("ventana creada");
    let mut ui = Ui::new(config.theme, scale, pw, ph);
    mark("fuentes cargadas");
    app.build(&mut ui);
    pump_actions(&mut ui, &mut app);
    mark("árbol armado");
    ui.update();
    mark("layout");

    let mut w = Window {
        conn,
        win,
        gc,
        depth: screen.root_depth,
        atoms,
        size: (pw, ph),
        buffer: Backbuffer::Local(Vec::new()),
        shm_ok,
        cursors,
        cursor: CursorShape::Default,
    };
    w.ensure_buffer()?;
    w.conn.map_window(win)?;
    w.conn.flush()?;

    mark("ventana mapeada");
    let mut keyboard = Keyboard::new(&w.conn)?;
    let poller = Poller::new()?;
    // SAFETY: el descriptor de la conexión vive hasta el final de esta función; se quita antes.
    unsafe { poller.add(w.conn.stream().as_raw_fd(), PollEvent::readable(0))? };
    let mut events = Events::new();

    let mut report = RunReport { shm: matches!(w.buffer, Backbuffer::Shm(_)), ..Default::default() };
    let mut mapped = false;
    let mut first_frame_done = false;
    let mut expose = crate::geom::DirtyRegion::default();
    let mut closing = false;
    let mut backlog: Option<XEvent> = None;

    loop {
        // 1. Eventos pendientes (los movimientos se fusionan: solo cuenta el último).
        let mut pending_motion: Option<(f32, f32)> = None;
        let mut got_any = false;
        loop {
            let ev = match backlog.take() {
                Some(ev) => ev,
                None => match w.conn.poll_for_event()? {
                    Some(ev) => ev,
                    None => break,
                },
            };
            got_any = true;
            if trace && first_frame_done {
                let name = format!("{ev:?}");
                eprintln!("evento: {}", name.split(['(', ' ']).next().unwrap_or(""));
            }
            if !matches!(ev, XEvent::MotionNotify(_)) {
                if let Some((x, y)) = pending_motion.take() {
                    ui.pointer_move(x, y);
                }
            }
            match ev {
                XEvent::Expose(e) => {
                    mapped = true;
                    expose.add(IRect::new(i32::from(e.x), i32::from(e.y), i32::from(e.width), i32::from(e.height)));
                }
                XEvent::MapNotify(_) => mapped = true,
                XEvent::ConfigureNotify(e) => {
                    let size = (u32::from(e.width), u32::from(e.height));
                    if size != w.size && size.0 > 0 && size.1 > 0 {
                        w.size = size;
                        w.ensure_buffer()?;
                        let crossed = ui.resize(size.0, size.1);
                        app.resized(&mut ui, crossed);
                    }
                }
                XEvent::MotionNotify(e) => {
                    pending_motion = Some((f32::from(e.event_x) / scale, f32::from(e.event_y) / scale));
                }
                XEvent::EnterNotify(e) => ui.pointer_move(f32::from(e.event_x) / scale, f32::from(e.event_y) / scale),
                XEvent::LeaveNotify(_) => ui.pointer_leave(),
                XEvent::ButtonPress(e) => {
                    let (x, y) = (f32::from(e.event_x) / scale, f32::from(e.event_y) / scale);
                    ui.set_modifiers(crate::event::Modifiers {
                        shift: e.state.contains(x11rb::protocol::xproto::KeyButMask::SHIFT),
                        ctrl: e.state.contains(x11rb::protocol::xproto::KeyButMask::CONTROL),
                        alt: e.state.contains(x11rb::protocol::xproto::KeyButMask::MOD1),
                        logo: e.state.contains(x11rb::protocol::xproto::KeyButMask::MOD4),
                    });
                    match e.detail {
                        4 => ui.scroll(0.0, -WHEEL_STEP),
                        5 => ui.scroll(0.0, WHEEL_STEP),
                        6 => ui.scroll(-WHEEL_STEP, 0.0),
                        7 => ui.scroll(WHEEL_STEP, 0.0),
                        d => {
                            if let Some(b) = button(d) {
                                ui.pointer_down(x, y, b);
                            }
                        }
                    }
                }
                XEvent::ButtonRelease(e) => {
                    if let Some(b) = button(e.detail) {
                        ui.pointer_up(f32::from(e.event_x) / scale, f32::from(e.event_y) / scale, b);
                    }
                }
                XEvent::KeyPress(e) => {
                    if let Some(k) = keyboard.translate(e.detail, e.state) {
                        ui.key(k);
                    }
                }
                XEvent::MappingNotify(_) => keyboard.refresh(&w.conn)?,
                XEvent::ClientMessage(e) => {
                    if e.format == 32 && e.data.as_data32()[0] == w.atoms.WM_DELETE_WINDOW {
                        closing = true;
                    }
                }
                XEvent::Error(e) => eprintln!("reliquia-ui: error X11: {e:?}"),
                _ => {}
            }
        }
        if let Some((x, y)) = pending_motion {
            ui.pointer_move(x, y);
        }

        // 2. Acciones y temporizadores.
        pump_actions(&mut ui, &mut app);
        let now = Instant::now();
        ui.tick(now);
        let app_deadline = app.tick(&mut ui, now);
        pump_actions(&mut ui, &mut app);
        if app.should_close() {
            closing = true;
        }
        if closing {
            break;
        }

        // 3–4. Pintar lo sucio y presentar (más lo que Xorg pidió por Expose).
        if mapped {
            let (pw, ph) = w.size;
            let mut rects = ui.render(w.pixels(), pw, ph);
            if !first_frame_done {
                mark("pintado");
            }
            if !rects.is_empty() {
                report.frames += 1;
            }
            for r in expose.take() {
                rects.push(r);
            }
            let mut merged = crate::geom::DirtyRegion::default();
            for r in rects {
                merged.add(r);
            }
            merged.clip_to(IRect::new(0, 0, pw as i32, ph as i32));
            w.present(merged.rects())?;
            if !first_frame_done && report.frames > 0 {
                first_frame_done = true;
                report.first_frame_ms = started.elapsed().as_secs_f64() * 1000.0;
                report.memory_after_first_frame = MemoryReport::read();
                if config.bench {
                    let m = report.memory_after_first_frame;
                    println!(
                        "reliquia-ui: primer cuadro en {:.1} ms · {}×{} px · escala {} · {} · RSS {} kB · PSS {} kB (anónima {} kB, SHM {} kB)",
                        report.first_frame_ms,
                        pw,
                        ph,
                        scale,
                        if report.shm { "MIT-SHM" } else { "PutImage" },
                        m.rss_kb,
                        m.pss_kb,
                        m.private_anon_kb,
                        m.shmem_kb
                    );
                }
                if config.exit_after_first_frame {
                    break;
                }
            }
        }
        w.set_cursor(ui.cursor())?;
        w.conn.flush()?;

        // ¿Llegó algo mientras pintábamos (lo leyó la ida y vuelta)? Entonces no dormir.
        if got_any || ui.has_pending_actions() {
            continue;
        }
        if let Some(ev) = w.conn.poll_for_event()? {
            // Se procesa en la próxima vuelta, sin esperar.
            backlog = Some(ev);
            continue;
        }

        // 5. Dormir hasta el próximo evento o temporizador.
        let deadline = [ui.next_deadline(), app_deadline].into_iter().flatten().min();
        let timeout = deadline.map(|d| d.saturating_duration_since(Instant::now()).max(Duration::from_millis(1)));
        events.clear();
        poller.wait(&mut events, timeout)?;
        poller.modify(w.conn.stream().as_fd(), PollEvent::readable(0))?;
    }

    let _ = poller.delete(w.conn.stream().as_fd());
    if let Backbuffer::Shm(s) = std::mem::replace(&mut w.buffer, Backbuffer::Local(Vec::new())) {
        s.release(&w.conn);
    }
    let _ = w.conn.destroy_window(w.win);
    let _ = w.conn.flush();
    Ok(report)
}
