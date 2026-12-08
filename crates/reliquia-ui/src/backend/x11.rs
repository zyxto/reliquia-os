//! Ventana X11 con `x11rb`, búfer MIT-SHM sobre `memfd` y bucle de eventos sobre `epoll`.
//!
//! Flujo de un cuadro:
//! 1. Se vacía la cola de eventos X (los movimientos del puntero se fusionan).
//! 2. La app recibe las acciones que generaron los widgets.
//! 3. [`Ui::render`] pinta solo los rectángulos sucios, directo en el segmento compartido.
//! 4. `ShmPutImage` por rectángulo y una ida y vuelta para saber que Xorg ya leyó.
//! 5. Se duerme en `epoll` hasta el próximo evento o temporizador: 0 % de CPU en reposo.

use std::io::Write as _;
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
    PropMode, SELECTION_NOTIFY_EVENT, SelectionNotifyEvent, SelectionRequestEvent, VisualClass, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT, CURRENT_TIME};

use super::Error;
use super::keyboard::Keyboard;
use crate::app::{App, MemoryReport, RunReport, WindowConfig, process_start, pump_actions};
use crate::event::{ClipboardTarget, CursorShape, PointerButton};
use crate::geom::IRect;
use crate::theme::{Theme, Tok};
use crate::ui::Ui;
use crate::widget::{ClipboardOp, Id};

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        WM_PROTOCOLS,
        WM_DELETE_WINDOW,
        _NET_WM_NAME,
        _NET_WM_PID,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_NORMAL,
        UTF8_STRING,
        CLIPBOARD,
        TARGETS,
        TEXT,
        RELIQUIA_SEL,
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
    fn new_pipelined<'a>(
        conn: &'a RustConnection,
        bytes: usize,
    ) -> Result<(Self, x11rb::cookie::VoidCookie<'a, RustConnection>), Error> {
        // Margen acotado (hasta 512 kB) para que agrandar la ventana de a poco no recree el segmento a cada paso.
        let cap = (bytes + (bytes / 4).min(512 * 1024)).div_ceil(64 * 1024) * 64 * 1024;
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
        let cookie = conn.shm_attach_fd(seg, fd, false)?;
        Ok((Self { seg, ptr: NonNull::new(ptr.cast()).expect("mmap no devuelve nulo"), cap }, cookie))
    }

    fn new(conn: &RustConnection, bytes: usize) -> Result<Self, Error> {
        let (buf, cookie) = Self::new_pipelined(conn, bytes)?;
        if let Err(e) = cookie.check() {
            buf.release(conn);
            return Err(e.into());
        }
        Ok(buf)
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
    screen_num: usize,
    win: u32,
    gc: u32,
    depth: u8,
    atoms: Atoms,
    size: (u32, u32),
    buffer: Backbuffer,
    shm_ok: bool,
    cursors: Option<[u32; 3]>,
    cursor: CursorShape,
    last_time: u32,
    clipboard_data: Option<String>,
    primary_data: Option<String>,
    pending_paste: Option<(ClipboardTarget, Id, bool)>,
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

    fn load_cursors(&mut self) -> [u32; 3] {
        if let Some(c) = self.cursors {
            return c;
        }
        let db = x11rb::resource_manager::new_from_default(&self.conn).ok();
        let handle = db
            .as_ref()
            .and_then(|d| x11rb::cursor::Handle::new(&self.conn, self.screen_num, d).ok())
            .and_then(|c| c.reply().ok());
        let loaded = match handle {
            Some(h) => [
                h.load_cursor(&self.conn, "left_ptr").unwrap_or(0),
                h.load_cursor(&self.conn, "xterm").unwrap_or(0),
                h.load_cursor(&self.conn, "hand2").unwrap_or(0),
            ],
            None => [0, 0, 0],
        };
        self.cursors = Some(loaded);
        loaded
    }

    fn set_cursor(&mut self, shape: CursorShape) -> Result<(), Error> {
        if shape == self.cursor {
            return Ok(());
        }
        self.cursor = shape;
        let cursors = self.load_cursors();
        let c = match shape {
            CursorShape::Default => cursors[0],
            CursorShape::Text => cursors[1],
            CursorShape::Pointer => cursors[2],
        };
        self.conn.change_window_attributes(self.win, &x11rb::protocol::xproto::ChangeWindowAttributesAux::new().cursor(c))?;
        Ok(())
    }

    fn selection_atom(&self, target: ClipboardTarget) -> u32 {
        match target {
            ClipboardTarget::Clipboard => self.atoms.CLIPBOARD,
            ClipboardTarget::Primary => u32::from(AtomEnum::PRIMARY),
        }
    }

    fn selection_slot(&self, selection: u32) -> Option<&str> {
        if selection == self.atoms.CLIPBOARD {
            self.clipboard_data.as_deref()
        } else if selection == u32::from(AtomEnum::PRIMARY) {
            self.primary_data.as_deref()
        } else {
            None
        }
    }

    fn process_clipboard(&mut self, ui: &mut Ui) -> Result<(), Error> {
        for op in ui.take_clipboard_ops() {
            match op {
                ClipboardOp::Copy { target, text } => {
                    let atom = self.selection_atom(target);
                    match target {
                        ClipboardTarget::Clipboard => self.clipboard_data = Some(text),
                        ClipboardTarget::Primary => self.primary_data = Some(text),
                    }
                    let ts = if self.last_time != 0 { self.last_time } else { CURRENT_TIME };
                    self.conn.set_selection_owner(self.win, atom, ts)?;
                }
                ClipboardOp::RequestPaste { target, widget } => {
                    let local = match target {
                        ClipboardTarget::Clipboard => self.clipboard_data.clone(),
                        ClipboardTarget::Primary => self.primary_data.clone(),
                    };
                    if let Some(text) = local {
                        ui.deliver_paste(widget, text);
                    } else {
                        let atom = self.selection_atom(target);
                        let ts = if self.last_time != 0 { self.last_time } else { CURRENT_TIME };
                        self.pending_paste = Some((target, widget, false));
                        self.conn.convert_selection(self.win, atom, self.atoms.UTF8_STRING, self.atoms.RELIQUIA_SEL, ts)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn handle_selection_request(&mut self, req: SelectionRequestEvent) -> Result<(), Error> {
        let prop = if req.property == x11rb::NONE { req.target } else { req.property };
        let string_atom = u32::from(AtomEnum::STRING);
        let reply_prop = if let Some(text) = self.selection_slot(req.selection) {
            if req.target == self.atoms.TARGETS {
                let targets = [self.atoms.TARGETS, self.atoms.UTF8_STRING, string_atom, self.atoms.TEXT];
                self.conn.change_property32(PropMode::REPLACE, req.requestor, prop, AtomEnum::ATOM, &targets)?;
                prop
            } else if req.target == self.atoms.UTF8_STRING || req.target == string_atom || req.target == self.atoms.TEXT {
                self.conn.change_property8(PropMode::REPLACE, req.requestor, prop, req.target, text.as_bytes())?;
                prop
            } else {
                x11rb::NONE
            }
        } else {
            x11rb::NONE
        };
        let notify = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: req.time,
            requestor: req.requestor,
            selection: req.selection,
            target: req.target,
            property: reply_prop,
        };
        self.conn.send_event(false, req.requestor, EventMask::NO_EVENT, notify)?;
        self.conn.flush()?;
        Ok(())
    }

    fn handle_selection_notify(&mut self, ev: SelectionNotifyEvent, ui: &mut Ui) -> Result<(), Error> {
        let Some((target, widget, tried_fallback)) = self.pending_paste.take() else {
            return Ok(());
        };
        if ev.property == x11rb::NONE {
            if !tried_fallback {
                let atom = self.selection_atom(target);
                let ts = if self.last_time != 0 { self.last_time } else { CURRENT_TIME };
                self.pending_paste = Some((target, widget, true));
                self.conn.convert_selection(self.win, atom, u32::from(AtomEnum::STRING), self.atoms.RELIQUIA_SEL, ts)?;
            }
            return Ok(());
        }
        let reply = self.conn.get_property(true, self.win, ev.property, AtomEnum::ANY, 0, 65536)?.reply()?;
        let text = if reply.type_ == u32::from(AtomEnum::STRING) {
            reply.value.into_iter().map(char::from).collect()
        } else {
            String::from_utf8_lossy(&reply.value).into_owned()
        };
        if !text.is_empty() {
            ui.deliver_paste(widget, text);
        }
        Ok(())
    }
}

fn pixel(theme: &Theme, tok: Tok) -> u32 {
    let c = theme.color(tok);
    (u32::from(c.r) << 16) | (u32::from(c.g) << 8) | u32::from(c.b)
}

fn parse_xft_dpi(rm_bytes: &[u8]) -> Option<f32> {
    let text = std::str::from_utf8(rm_bytes).ok()?;
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("Xft.dpi:") {
            if let Ok(dpi) = rest.trim().parse::<f32>() {
                if dpi > 96.0 {
                    return Some(((dpi / 96.0) * 4.0).round() / 4.0);
                }
            }
        }
    }
    None
}

fn is_local_display() -> bool {
    match std::env::var("DISPLAY") {
        Ok(d) => d.starts_with(':') || d.starts_with('/') || d.starts_with("unix:"),
        Err(_) => true,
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
    let setup = conn.setup();
    let screen = setup.roots[screen_num].clone();
    let (min_keycode, max_keycode) = (setup.min_keycode, setup.max_keycode);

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

    // Todas las consultas iniciales en un solo lote (una sola ida y vuelta al servidor).
    let env_scale = std::env::var("RELIQUIA_SCALE").ok().and_then(|v| v.parse::<f32>().ok()).map(|s| s.clamp(0.5, 4.0));
    let known_scale = config.scale.or(env_scale);
    let atoms_cookie = Atoms::new(&conn)?;
    let shm_cookie = conn.shm_query_version()?;
    let rm_cookie = known_scale
        .is_none()
        .then(|| conn.get_property(false, screen.root, AtomEnum::RESOURCE_MANAGER, AtomEnum::STRING, 0, 16384))
        .transpose()?;
    let kb_cookie = conn.get_keyboard_mapping(min_keycode, max_keycode - min_keycode + 1)?;
    conn.flush()?;

    mark("conectado a X");
    let rm_reply = rm_cookie.and_then(|c| c.reply().ok());
    let scale = known_scale
        .or_else(|| rm_reply.as_ref().and_then(|r| parse_xft_dpi(&r.value)))
        .unwrap_or(1.0);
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

    let shm_reply = shm_cookie.reply().ok();
    let mut shm_ok = is_local_display()
        && shm_reply.is_some_and(|v| (v.major_version, v.minor_version) >= (1, 2))
        && std::env::var_os("RELIQUIA_NO_SHM").is_none();
    let mut keyboard = Keyboard::from_reply(min_keycode, kb_cookie.reply()?);

    // Enviamos `shm_attach_fd` y `map_window` en el mismo lote: Xorg mapea y adjunta SHM
    // mientras nosotros armamos el árbol, calculamos el layout y pintamos el primer cuadro.
    let need = (pw * ph * 4) as usize;
    let (mut ui, buffer, initial_rects) = {
        let init_shm = if shm_ok {
            match ShmBuffer::new_pipelined(&conn, need) {
                Ok(pair) => Some(pair),
                Err(e) => {
                    eprintln!("reliquia-ui: MIT-SHM no disponible ({e}); uso PutImage");
                    shm_ok = false;
                    None
                }
            }
        } else {
            None
        };
        conn.map_window(win)?;
        conn.flush()?;
        mark("ventana creada y mapeada");

        let mut ui = Ui::new(config.theme, scale, pw, ph);
        mark("fuentes cargadas");
        app.build(&mut ui);
        pump_actions(&mut ui, &mut app);
        mark("árbol armado");
        ui.update();
        mark("layout");

        // Pintamos el primer cuadro antes de leer Expose: apenas Xorg la muestre, presentamos sin demora.
        let (buffer, initial_rects) = match init_shm {
            Some((mut shm_buf, attach_cookie)) => {
                let rects = ui.render(shm_buf.bytes(need), pw, ph);
                // En DISPLAY local con MIT-SHM >= 1.2 el adjunto ya viajó junto a map_window;
                // evitar `.check()` ahorra una ida y vuelta síncrona antes del primer cuadro.
                attach_cookie.ignore_error();
                (Backbuffer::Shm(shm_buf), rects)
            }
            None => {
                let mut local = vec![0u8; need];
                let rects = ui.render(&mut local, pw, ph);
                (Backbuffer::Local(local), rects)
            }
        };
        mark("pintado inicial");
        (ui, buffer, initial_rects)
    };

    let mut w = Window {
        conn,
        screen_num,
        win,
        gc,
        depth: screen.root_depth,
        atoms,
        size: (pw, ph),
        buffer,
        shm_ok,
        cursors: None,
        cursor: CursorShape::Default,
        last_time: 0,
        clipboard_data: None,
        primary_data: None,
        pending_paste: None,
    };

    let poller = Poller::new()?;
    // SAFETY: el descriptor de la conexión vive hasta el final de esta función; se quita antes.
    unsafe { poller.add(w.conn.stream().as_raw_fd(), PollEvent::readable(0))? };
    let mut events = Events::new();

    let mut report = RunReport {
        shm: matches!(w.buffer, Backbuffer::Shm(_)),
        frames: u64::from(!initial_rects.is_empty()),
        ..Default::default()
    };
    let mut mapped = false;
    let mut first_frame_done = false;
    let mut expose = crate::geom::DirtyRegion::default();
    for r in initial_rects {
        expose.add(r);
    }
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
                    w.last_time = e.time;
                    pending_motion = Some((f32::from(e.event_x) / scale, f32::from(e.event_y) / scale));
                }
                XEvent::EnterNotify(e) => {
                    w.last_time = e.time;
                    ui.pointer_move(f32::from(e.event_x) / scale, f32::from(e.event_y) / scale);
                }
                XEvent::LeaveNotify(e) => {
                    w.last_time = e.time;
                    ui.pointer_leave();
                }
                XEvent::ButtonPress(e) => {
                    w.last_time = e.time;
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
                    w.last_time = e.time;
                    if let Some(b) = button(e.detail) {
                        ui.pointer_up(f32::from(e.event_x) / scale, f32::from(e.event_y) / scale, b);
                    }
                }
                XEvent::KeyPress(e) => {
                    w.last_time = e.time;
                    if let Some(k) = keyboard.translate(e.detail, e.state) {
                        ui.key(k);
                    }
                }
                XEvent::SelectionRequest(req) => w.handle_selection_request(req)?,
                XEvent::SelectionClear(ev) => {
                    if ev.selection == w.atoms.CLIPBOARD {
                        w.clipboard_data = None;
                    } else if ev.selection == u32::from(AtomEnum::PRIMARY) {
                        w.primary_data = None;
                    }
                }
                XEvent::SelectionNotify(ev) => w.handle_selection_notify(ev, &mut ui)?,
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

        // 2. Portapapeles, acciones y temporizadores.
        w.process_clipboard(&mut ui)?;
        pump_actions(&mut ui, &mut app);
        let now = Instant::now();
        ui.tick(now);
        let app_deadline = app.tick(&mut ui, now);
        w.process_clipboard(&mut ui)?;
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
                mark("primer cuadro presentado");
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
                    let _ = std::io::stdout().flush();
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
