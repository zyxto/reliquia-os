//! Demo de Fase 2: `reliquia ui-demo`.
//!
//! Tres pestañas:
//! - **Componentes**: la hoja del diseño en FigCraft, con cada widget funcionando.
//! - **Red**: un módulo al estilo Centro de Control; debajo de 720 px la barra
//!   lateral colapsa a un menú.
//! - **Lista virtual**: 50 000 paquetes con filtro; solo se moldean las filas visibles.
//!
//! Opciones: `--size 960x640`, `--theme claro|oscuro`, `--scale 1.5`, `--page red`,
//! `--screenshot archivo.png` (sin servidor X), `--qa carpeta` (capturas en todas las
//! resoluciones certificadas + informe de desbordes), `--bench`, `--exit-after-first-frame`.

use std::io::Write as _;
use std::path::PathBuf;
use std::time::Instant;

use crate::app::{App, WindowConfig, mark_process_start, render_headless};
use crate::compose;
use crate::icons::Icon;
use crate::layout::{Align, Justify, StyleExt, col, row};
use crate::theme::{Tok, type_scale};
use crate::widget::{Action, ActionKind, Id};
use crate::widgets::{
    Button, ButtonKind, Checkbox, Divider, FnModel, Frame, IconView, Label, ListRow, Progress, Radio,
    ScrollView, Segmented, Sides, Slider, Switch, Tabs, Tag, TagKind, TextInput, VirtualList,
};
use crate::{ThemeMode, Ui};

const PACKAGES: usize = 50_000;

const PREFIX: [&str; 16] = [
    "lib", "python3-", "fonts-", "gir1.2-", "node-", "golang-", "r-cran-", "texlive-", "xserver-", "gstreamer1.0-",
    "ruby-", "perl-", "php-", "qml-", "kde-", "gnome-",
];
const STEM: [&str; 32] = [
    "acl", "bz2", "cairo", "dbus", "exif", "ffi", "gif", "harfbuzz", "icu", "jpeg", "krb5", "lz4", "magic", "nghttp2",
    "ogg", "pcre2", "qrencode", "rsvg", "sqlite3", "tiff", "uuid", "vorbis", "webp", "xml2", "yaml", "zstd", "zip",
    "ssl", "png", "opus", "flac", "sndfile",
];

/// Nombre de paquete calculado (no se guarda: la lista no ocupa memoria por fila).
fn package_name(i: usize) -> String {
    let base = format!("{}{}", PREFIX[i % 16], STEM[(i / 16) % 32]);
    match i / 512 {
        0 => base,
        n => format!("{base}{n}"),
    }
}

fn package_row(i: usize) -> ListRow {
    ListRow::new(package_name(i)).detail(format!("{}.{}.{}-1", 1 + i % 7, i % 40, i % 9))
}

const NETWORKS: [(&str, u8, bool); 6] = [
    ("Biblioteca Popular", 92, true),
    ("Taller Comunitario", 71, true),
    ("Fibertel WiFi 584", 48, true),
    ("Invitados", 40, false),
    ("Escuela 12 — Aula 3", 22, true),
    ("DIRECT-roku-218", 15, false),
];

fn network_rows() -> Vec<ListRow> {
    NETWORKS
        .iter()
        .map(|(name, signal, secure)| {
            let r = ListRow::new(*name).leading(Icon::wifi_for_signal(*signal));
            if *secure { r.trailing(Icon::Lock) } else { r }
        })
        .collect()
}

#[derive(Default)]
struct Ids {
    theme: Option<Id>,
    tabs: Option<Id>,
    scroll: Option<Id>,
    pages: Vec<Id>,
    slider: Option<Id>,
    slider_label: Option<Id>,
    progress: Option<Id>,
    open_dialog: Option<Id>,
    open_notification: Option<Id>,
    open_popover: Option<Id>,
    dialog: Option<compose::DialogParts>,
    dialog_password: Option<Id>,
    dialog_help: Option<Id>,
    dialog_cancel: Option<Id>,
    dialog_ok: Option<Id>,
    notification: Option<Id>,
    notification_back: Option<Id>,
    popover: Option<Id>,
    popover_switch: Option<Id>,
    popover_list: Option<Id>,
    name_field: Option<Id>,
    name_help: Option<Id>,
    sidebar: Option<Id>,
    compact_bar: Option<Id>,
    menu_button: Option<Id>,
    menu_popover: Option<Id>,
    wifi_switch: Option<Id>,
    wifi_status: Option<Id>,
    networks: Option<Id>,
    networks_area: Option<Id>,
    filter: Option<Id>,
    packages: Option<Id>,
    packages_count: Option<Id>,
}

pub struct Demo {
    ids: Ids,
    initial_page: usize,
    built_pages: [bool; 3],
    trace_actions: bool,
    traced_layout: bool,
    last_scroll_y: f32,
    last_focused: Option<Id>,
}

impl Demo {
    pub fn new(initial_page: usize) -> Self {
        Self {
            ids: Ids::default(),
            initial_page,
            built_pages: [false; 3],
            trace_actions: std::env::var_os("RELIQUIA_TRACE_ACTIONS").is_some(),
            traced_layout: false,
            last_scroll_y: 0.0,
            last_focused: None,
        }
    }

    pub fn with_trace_actions(mut self, enabled: bool) -> Self {
        self.trace_actions = enabled;
        self
    }

    fn widget_tag(&self, id: Id) -> &'static str {
        let s = Some(id);
        if s == self.ids.theme {
            "theme"
        } else if s == self.ids.tabs {
            "tabs"
        } else if s == self.ids.name_field {
            "name_field"
        } else if s == self.ids.slider {
            "slider"
        } else if s == self.ids.filter {
            "filter"
        } else if s == self.ids.open_dialog {
            "open_dialog"
        } else if s == self.ids.wifi_switch {
            "wifi_switch"
        } else {
            "widget"
        }
    }

    /// Fila documentada: título y nota a la izquierda, contenido a la derecha.
    /// En pantallas chicas se apila.
    fn section(ui: &mut Ui, parent: Id, title: &str, note: &str) -> Id {
        let sec = ui.add(parent, Frame::new().border_side(Tok::Border, Sides::Top));
        ui.set_responsive(sec, row().gap(32.0).pad_xy(0.0, 24.0).align(Align::START), col().gap(12.0).pad_xy(0.0, 20.0));
        let info = ui.add(sec, Frame::new());
        ui.set_responsive(info, col().gap(4.0).w(220.0).shrink(0.0), col().gap(4.0));
        ui.add(info, Label::new(title).text_style(type_scale::SUBTITLE).wrap());
        ui.add(info, Label::new(note).text_style(type_scale::SMALL).color(Tok::TextSecondary).wrap());
        ui.add(sec, Frame::new().with_style(col().gap(12.0).grow(1.0).shrink(1.0).min_w(0.0)))
    }

    fn build_components(&mut self, ui: &mut Ui, parent: Id) {
        let scroll = ui.add(parent, ScrollView::new());
        self.ids.scroll = Some(scroll);
        let page = ui.add(scroll, Frame::new());
        ui.set_responsive(page, col().pad4(20.0, 32.0, 32.0, 32.0), col().pad4(16.0, 16.0, 24.0, 16.0));
        ui.add(
            page,
            Label::new(
                "Albert Sans 13 px para controles, Cascadia Code para datos. Tinta para acciones, cobre para \
                 estados. Una sola sombra, solo en lo que flota.",
            )
            .text_style(type_scale::BODY)
            .color(Tok::TextSecondary)
            .wrap(),
        );
        let spacer = ui.add(page, Frame::new());
        ui.update_style(spacer, |s| *s = s.clone().h(16.0));

        // Botones.
        let c = Self::section(
            ui,
            page,
            "Botón",
            "32 px de alto. Primario, secundario, fantasma y peligro. Un solo primario por vista.",
        );
        for (kind, label) in [
            (ButtonKind::Primary, "Conectar"),
            (ButtonKind::Secondary, "Cancelar"),
            (ButtonKind::Ghost, "Más opciones"),
            (ButtonKind::Danger, "Olvidar red"),
        ] {
            let r = ui.add(c, Frame::row().with_style(row().gap(12.0).wrap()));
            ui.add(r, Button::new(label, kind));
            ui.add(r, Button::new(label, kind).disabled(true));
        }
        let r = ui.add(c, Frame::row().with_style(row().gap(8.0)));
        let b = ui.add(r, Button::secondary("Buscar").with_icon(Icon::Search));
        let _ = b;
        let i = ui.add(r, Button::icon_only(Icon::Info));
        ui.set_tooltip(i, "Más información");
        let i = ui.add(r, Button::icon_only(Icon::Close));
        ui.set_tooltip(i, "Cerrar");

        // Campos.
        let c = Self::section(
            ui,
            page,
            "Campos de texto",
            "Normal, foco, error y deshabilitado. El error siempre lleva un mensaje: el color solo no alcanza.",
        );
        let grid = ui.add(c, Frame::row().with_style(row().gap(16.0).wrap().align(Align::START)));
        let name = compose::field(
            ui,
            grid,
            "Nombre del equipo",
            TextInput::text_field().placeholder("netbook-taller").value("netbook taller"),
            Some("Sin espacios: usá letras, números o guiones."),
        );
        ui.update_style(name.root, |s| *s = s.clone().w(260.0).shrink(1.0).min_w(180.0));
        ui.with::<TextInput, _>(name.input, |t| t.set_error(true));
        if let Some(h) = name.help {
            ui.with::<Label, _>(h, |l| l.set_color(Tok::Danger));
        }
        self.ids.name_field = Some(name.input);
        self.ids.name_help = name.help;
        let pw = compose::field(ui, grid, "Contraseña", TextInput::password().value("reliquia-2024"), None);
        ui.update_style(pw.root, |s| *s = s.clone().w(260.0).shrink(1.0).min_w(180.0));
        let row2 = ui.add(c, Frame::row().with_style(row().gap(16.0).wrap()));
        let search = ui.add(row2, TextInput::search("Esc").placeholder("Buscar aplicaciones"));
        ui.update_style(search, |s| *s = s.clone().w(260.0).shrink(1.0));
        let dis = ui.add(row2, TextInput::text_field().placeholder("Nombre del equipo"));
        ui.with::<TextInput, _>(dis, |t| t.disabled = true);
        ui.update_style(dis, |s| *s = s.clone().w(260.0).shrink(1.0));

        // Casillas, opciones, interruptores.
        let c = Self::section(
            ui,
            page,
            "Casilla, opción, interruptor",
            "Cobre = encendido o elegido. El interruptor es rectangular a propósito: se lee igual a 16 px que a 32.",
        );
        let r = ui.add(c, Frame::row().with_style(row().gap(20.0).wrap()));
        ui.add(r, Checkbox::labeled("Conectar automáticamente", true));
        ui.add(r, Checkbox::labeled("Compartir", false));
        ui.add(r, Checkbox::labeled("Algunas", false).mixed());
        ui.add(r, Checkbox::labeled("Bloqueada", false).disabled(true));
        let r = ui.add(c, Frame::row().with_style(row().gap(20.0).wrap()));
        ui.add(r, Radio::labeled("Parlantes", 1, true));
        ui.add(r, Radio::labeled("Auriculares USB", 1, false));
        ui.add(r, Radio::labeled("HDMI", 1, false).disabled(true));
        let r = ui.add(c, Frame::row().with_style(row().gap(12.0).wrap()));
        ui.add(r, Switch::new(false));
        ui.add(r, Label::new("Modo avión"));
        ui.add(r, Switch::new(true));
        ui.add(r, Label::new("Wi-Fi"));
        ui.add(r, Switch::new(false).disabled(true));
        ui.add(r, Label::new("Bluetooth (sin adaptador)").color(Tok::TextTertiary));

        // Deslizador y progreso.
        let c = Self::section(
            ui,
            page,
            "Deslizador y progreso",
            "Riel de 4 px, manija de 14: cómoda con touchpad viejo. El progreso no anima si no avanza.",
        );
        let r = ui.add(c, Frame::row().with_style(row().gap(12.0)));
        ui.add(r, IconView::new(Icon::Volume).color(Tok::TextSecondary));
        let s = ui.add(r, Slider::new(65.0, 0.0, 100.0).step(1.0));
        ui.update_style(s, |st| *st = st.clone().grow(1.0).max_w(320.0));
        let l = ui.add(r, Label::new("65 %").text_style(type_scale::MONO).color(Tok::TextSecondary));
        ui.update_style(l, |st| *st = st.clone().w(40.0).shrink(0.0));
        let p = ui.add(c, Progress::new(0.65));
        ui.update_style(p, |st| *st = st.clone().max_w(376.0));
        self.ids.slider = Some(s);
        self.ids.slider_label = Some(l);
        self.ids.progress = Some(p);

        // Pestañas y segmentos.
        let c = Self::section(
            ui,
            page,
            "Pestañas y segmentos",
            "Pestañas para secciones; segmentos para elegir entre 2 y 4 valores sin abrir un menú.",
        );
        let t = ui.add(c, Tabs::new(&["General", "Wi-Fi", "Cableada", "VPN"], 1));
        ui.update_style(t, |s| s.align_self = Some(Align::START));
        let sg = ui.add(c, Segmented::new(&["Claro", "Oscuro", "Automático"], 0));
        ui.update_style(sg, |s| s.align_self = Some(Align::START));

        // Etiquetas.
        let c = Self::section(
            ui,
            page,
            "Etiqueta y ayuda",
            "La ayuda emergente aparece a los 600 ms de dejar el puntero quieto.",
        );
        let r = ui.add(c, Frame::row().with_style(row().gap(8.0).wrap()));
        ui.add(r, Tag::new("Guardada", TagKind::Neutral));
        ui.add(r, Tag::new("Conectada", TagKind::Copper));
        ui.add(r, Tag::new("Actualizado", TagKind::Success));
        ui.add(r, Tag::new("Sin conexión", TagKind::Danger));
        let h = ui.add(r, Button::secondary("Pasá el puntero").small());
        ui.set_tooltip(h, "Volumen 65 %");

        // Capas flotantes.
        let c = Self::section(
            ui,
            page,
            "Diálogo, notificación, popover",
            "La única sombra del sistema. Escape o un clic afuera cierran el popover; el diálogo atrapa el foco.",
        );
        let r = ui.add(c, Frame::row().with_style(row().gap(12.0).wrap()));
        self.ids.open_dialog = Some(ui.add(r, Button::secondary("Pedir autorización").with_icon(Icon::Shield)));
        self.ids.open_notification = Some(ui.add(r, Button::secondary("Mostrar notificación").with_icon(Icon::Headphones)));
        self.ids.open_popover = Some(ui.add(r, Button::secondary("Wi-Fi").with_icon(Icon::WifiStrong)));
    }

    fn build_network(&mut self, ui: &mut Ui, parent: Id) {
        let body = ui.add(parent, Frame::row().with_style(row().grow(1.0).align(Align::STRETCH)));

        // Barra lateral (se oculta en modo compacto).
        let side = ui.add(body, Frame::new().fill(Tok::Subtle).border_side(Tok::Border, Sides::Right));
        ui.set_responsive(side, col().w(232.0).shrink(0.0).pad(12.0).gap(2.0), col().hidden());
        let search = ui.add(side, TextInput::search("/").placeholder("Buscar ajustes"));
        ui.update_style(search, |s| *s = s.clone().margin_top(0.0).w_pct(100.0));
        let gap = ui.add(side, Frame::new());
        ui.update_style(gap, |s| *s = s.clone().h(8.0));
        let sections = vec![
            ListRow::new("Internet y red").leading(Icon::WifiStrong),
            ListRow::new("Sonido").leading(Icon::Volume),
            ListRow::new("Pantalla y apariencia").leading(Icon::Eye),
            ListRow::new("Dispositivos y energía").leading(Icon::Headphones),
            ListRow::new("Software").leading(Icon::Shield).detail("3"),
            ListRow::new("Sistema").leading(Icon::Info),
        ];
        let nav = ui.add(side, VirtualList::new(sections).with_style(col().h(6.0 * 36.0).shrink(0.0)));
        ui.with::<VirtualList, _>(nav, |l| l.set_selected(Some(0)));
        self.ids.sidebar = Some(side);

        // Contenido.
        let main = ui.add(body, Frame::new().with_style(col().grow(1.0).shrink(1.0).min_w(0.0)));
        let compact_bar = ui.add(main, Frame::row().border_side(Tok::Border, Sides::Bottom));
        ui.set_responsive(compact_bar, row().hidden(), row().gap(8.0).pad_xy(12.0, 6.0));
        let menu = ui.add(compact_bar, Button::icon_only(Icon::Menu));
        ui.set_tooltip(menu, "Secciones");
        self.ids.menu_button = Some(menu);
        ui.add(compact_bar, Label::new("Internet y red").text_style(type_scale::LABEL));
        self.ids.compact_bar = Some(compact_bar);

        let content = ui.add(main, Frame::new().with_style(col().grow(1.0).gap(16.0).pad4(20.0, 28.0, 20.0, 28.0)));
        ui.set_responsive(
            content,
            col().grow(1.0).gap(16.0).pad4(20.0, 28.0, 20.0, 28.0),
            col().grow(1.0).gap(12.0).pad4(12.0, 16.0, 12.0, 16.0),
        );
        // En compacto, el título ya está en la barra de arriba: no se repite.
        let heading = compose::heading(ui, content, "Internet y red", type_scale::HEADING, None);
        ui.set_responsive(heading, col().gap(4.0), col().hidden());
        let t = ui.add(content, Tabs::new(&["General", "Wi-Fi", "Cableada", "VPN"], 1));
        let _ = t;

        let card = ui.add(
            content,
            Frame::row().fill(Tok::Surface).border(Tok::Border).radius(8.0).with_style(row().gap(12.0).pad_xy(14.0, 12.0)),
        );
        ui.add(card, IconView::new(Icon::WifiStrong));
        let texts = ui.add(card, Frame::new().with_style(col().gap(2.0).grow(1.0).shrink(1.0).min_w(0.0)));
        ui.add(texts, Label::new("Wi-Fi").text_style(type_scale::STRONG));
        let status = ui.add(
            texts,
            Label::new("Conectado a Biblioteca Popular · 192.168.0.14").text_style(type_scale::SMALL).color(Tok::TextSecondary),
        );
        self.ids.wifi_status = Some(status);
        self.ids.wifi_switch = Some(ui.add(card, Switch::new(true)));

        let area = ui.add(content, Frame::new().with_style(col().gap(8.0).grow(1.0).min_h(96.0)));
        let head = ui.add(area, Frame::row().with_style(row().gap(8.0)));
        let l = ui.add(head, Label::new("Redes disponibles").text_style(type_scale::LABEL));
        ui.update_style(l, |s| s.flex_grow = 1.0);
        ui.add(head, Label::new("6 encontradas").text_style(type_scale::SMALL).color(Tok::TextTertiary));
        let list_frame = ui.add(
            area,
            Frame::new().fill(Tok::Surface).border(Tok::Border).radius(8.0).with_style(col().pad(4.0).grow(1.0).min_h(0.0)),
        );
        let list = ui.add(list_frame, VirtualList::new(network_rows()).with_style(col().grow(1.0).min_h(36.0)));
        ui.with::<VirtualList, _>(list, |l| l.set_selected(Some(0)));
        self.ids.networks = Some(list);
        self.ids.networks_area = Some(area);

        let actions = ui.add(content, Frame::row().with_style(row().gap(8.0).wrap()));
        ui.add(actions, Button::secondary("Agregar red oculta"));
        let sp = ui.add(actions, Frame::new());
        ui.update_style(sp, |s| s.flex_grow = 1.0);
        ui.add(actions, Button::primary("Conectar"));
    }

    fn build_list(&mut self, ui: &mut Ui, parent: Id) {
        let page = ui.add(parent, Frame::new().with_style(col().grow(1.0).gap(12.0).pad4(16.0, 28.0, 20.0, 28.0)));
        ui.set_responsive(
            page,
            col().grow(1.0).gap(12.0).pad4(16.0, 28.0, 20.0, 28.0),
            col().grow(1.0).gap(10.0).pad4(12.0, 16.0, 12.0, 16.0),
        );
        let head = ui.add(page, Frame::row().with_style(row().gap(12.0).wrap()));
        let f = ui.add(head, TextInput::search("Esc").placeholder("Filtrar paquetes"));
        ui.update_style(f, |s| *s = s.clone().w(320.0).shrink(1.0));
        let count = ui.add(
            head,
            Label::new(format!("{} paquetes", fmt_thousands(PACKAGES))).text_style(type_scale::SMALL).color(Tok::TextTertiary),
        );
        let frame = ui.add(
            page,
            Frame::new().fill(Tok::Surface).border(Tok::Border).radius(8.0).with_style(col().pad(4.0).grow(1.0).min_h(0.0)),
        );
        let list = ui.add(frame, VirtualList::new(FnModel(PACKAGES, package_row)));
        ui.update_style(list, |s| s.min_size.height = taffy::LengthPercentageAuto::length(0.0));
        self.ids.filter = Some(f);
        self.ids.packages = Some(list);
        self.ids.packages_count = Some(count);
    }

    fn build_dialog(&mut self, ui: &mut Ui) {
        let d = compose::dialog(
            ui,
            Icon::Shield,
            "Se necesita autorización",
            "Para instalar «gimp» y 14 dependencias, ingresá tu contraseña de usuario.",
        );
        let f = compose::field(ui, d.form, "Contraseña", TextInput::password(), None);
        self.ids.dialog_password = Some(f.input);
        let help = ui.add(d.form, Label::new("org.reliquia.paquetes.instalar").text_style(type_scale::MONO).color(Tok::TextTertiary));
        self.ids.dialog_help = Some(help);
        self.ids.dialog_cancel = Some(ui.add(d.footer, Button::secondary("Cancelar")));
        self.ids.dialog_ok = Some(ui.add(d.footer, Button::primary("Autorizar")));
        self.ids.dialog = Some(d);
    }

    fn build_notification(&mut self, ui: &mut Ui) {
        let n = compose::notification(
            ui,
            Icon::Headphones,
            "Auriculares USB conectados",
            "ahora",
            "El audio pasó a los auriculares. Firefox y mpv siguen sonando sin reiniciarse.",
        );
        self.ids.notification_back = Some(ui.add(n.actions, Button::secondary("Volver a los parlantes").small()));
        self.ids.notification = Some(n.root);
    }

    fn build_popover(&mut self, ui: &mut Ui) {
        let p = compose::popover(ui, 300.0);
        let head = ui.add(p, Frame::row().with_style(row().gap(8.0).pad_xy(8.0, 6.0)));
        let l = ui.add(head, Label::new("Wi-Fi").text_style(type_scale::STRONG));
        ui.update_style(l, |s| s.flex_grow = 1.0);
        self.ids.popover_switch = Some(ui.add(head, Switch::new(true)));
        ui.add(p, Divider::horizontal());
        let list = ui.add(p, VirtualList::new(network_rows()).with_style(col().h(4.0 * 36.0).shrink(0.0)));
        ui.with::<VirtualList, _>(list, |l| l.set_selected(Some(0)));
        self.ids.popover_list = Some(list);
        ui.add(p, Divider::horizontal());
        let more = ui.add(p, Button::ghost("Configuración de red…"));
        ui.update_style(more, |s| s.justify_content = Justify::START);
        self.ids.popover = Some(p);

        // Menú de secciones para el modo compacto.
        let m = compose::popover(ui, 260.0);
        let sections = vec![
            ListRow::new("Internet y red").leading(Icon::WifiStrong),
            ListRow::new("Sonido").leading(Icon::Volume),
            ListRow::new("Pantalla y apariencia").leading(Icon::Eye),
            ListRow::new("Dispositivos y energía").leading(Icon::Headphones),
            ListRow::new("Software").leading(Icon::Shield).detail("3"),
            ListRow::new("Sistema").leading(Icon::Info),
        ];
        let nav = ui.add(m, VirtualList::new(sections).with_style(col().h(6.0 * 36.0).shrink(0.0)));
        ui.with::<VirtualList, _>(nav, |l| l.set_selected(Some(0)));
        self.ids.menu_popover = Some(m);
    }

    fn apply_filter(&mut self, ui: &mut Ui, query: &str) {
        let Some(list) = self.ids.packages else { return };
        let q = query.trim().to_lowercase();
        let shown = if q.is_empty() {
            ui.with::<VirtualList, _>(list, |l| l.set_model(FnModel(PACKAGES, package_row)));
            PACKAGES
        } else {
            let hits: Vec<u32> = (0..PACKAGES).filter(|i| package_name(*i).contains(&q)).map(|i| i as u32).collect();
            let n = hits.len();
            ui.with::<VirtualList, _>(list, move |l| {
                l.set_model(FnModel(n, move |i| package_row(hits[i] as usize)));
                l.set_selected(None);
            });
            n
        };
        if let Some(c) = self.ids.packages_count {
            let text = if q.is_empty() {
                format!("{} paquetes", fmt_thousands(PACKAGES))
            } else {
                format!("{} de {}", fmt_thousands(shown), fmt_thousands(PACKAGES))
            };
            ui.with::<Label, _>(c, |l| l.set_text(&text));
        }
    }

    fn ensure_page_built(&mut self, ui: &mut Ui, page: usize) {
        if page >= self.built_pages.len() || self.built_pages[page] {
            return;
        }
        let Some(&parent) = self.ids.pages.get(page) else { return };
        self.built_pages[page] = true;
        match page {
            0 => self.build_components(ui, parent),
            1 => self.build_network(ui, parent),
            2 => self.build_list(ui, parent),
            _ => {}
        }
    }

    fn show_page(&mut self, ui: &mut Ui, page: usize) {
        self.ensure_page_built(ui, page);
        for (i, p) in self.ids.pages.iter().enumerate() {
            ui.set_visible(*p, i == page);
        }
    }
}

fn fmt_thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('\u{202F}');
        }
        out.push(c);
    }
    out
}

impl App for Demo {
    fn build(&mut self, ui: &mut Ui) {
        let root = ui.root();
        let header = ui.add(root, Frame::row().fill(Tok::Surface).border_side(Tok::Border, Sides::Bottom));
        ui.set_responsive(header, row().gap(16.0).pad4(14.0, 28.0, 0.0, 28.0).wrap(), row().gap(8.0).pad4(10.0, 16.0, 0.0, 16.0).wrap());
        let titles = ui.add(header, Frame::new().with_style(col().gap(2.0).grow(1.0).min_w(0.0)));
        ui.add(titles, Label::new("reliquia-ui").text_style(type_scale::SUBTITLE));
        ui.add(titles, Label::new("Catálogo de componentes · Fase 2").text_style(type_scale::SMALL).color(Tok::TextTertiary));
        let mode = if ui.theme().mode == ThemeMode::Dark { 1 } else { 0 };
        self.ids.theme = Some(ui.add(header, Segmented::new(&["Claro", "Oscuro"], mode)));
        let tabs_row = ui.add(header, Frame::row());
        ui.update_style(tabs_row, |s| *s = row().w_pct(100.0).margin_top(4.0));
        self.ids.tabs = Some(ui.add(tabs_row, Tabs::new(&["Componentes", "Red", "Lista virtual"], self.initial_page)));

        let pages = ui.add(root, Frame::new().with_style(col().grow(1.0).min_h(0.0)));
        for _ in 0..3 {
            let p = ui.add(pages, Frame::new().with_style(col().grow(1.0).min_h(0.0)));
            self.ids.pages.push(p);
        }
        // Solo se arma la página visible al arrancar; las demás y las capas flotantes se construyen a demanda.
        self.show_page(ui, self.initial_page);
    }

    fn action(&mut self, ui: &mut Ui, a: Action) {
        if self.trace_actions {
            let tag = self.widget_tag(a.id);
            match &a.kind {
                ActionKind::TextChanged(t) => println!("qa:action={tag}:TextChanged:{t}"),
                ActionKind::Submitted(t) => println!("qa:action={tag}:Submitted:{t}"),
                ActionKind::ValueChanged(v) => println!("qa:action={tag}:ValueChanged:{v:.0}"),
                ActionKind::Selected(i) => println!("qa:action={tag}:Selected:{i}"),
                ActionKind::Toggled(b) => println!("qa:action={tag}:Toggled:{b}"),
                ActionKind::Clicked => println!("qa:action={tag}:Clicked"),
                ActionKind::Activated(i) => println!("qa:action={tag}:Activated:{i}"),
                ActionKind::Dismissed => println!("qa:action={tag}:Dismissed"),
            }
            let _ = std::io::stdout().flush();
        }
        let id = Some(a.id);
        match a.kind {
            ActionKind::Selected(i) if id == self.ids.theme => {
                ui.set_theme(if i == 1 { ThemeMode::Dark } else { ThemeMode::Light });
            }
            ActionKind::Selected(i) if id == self.ids.tabs => self.show_page(ui, i),
            ActionKind::ValueChanged(v) if id == self.ids.slider => {
                if let Some(l) = self.ids.slider_label {
                    ui.with::<Label, _>(l, |l| l.set_text(&format!("{v:.0} %")));
                }
                if let Some(p) = self.ids.progress {
                    ui.with::<Progress, _>(p, |p| p.set_value(v / 100.0));
                }
            }
            ActionKind::TextChanged(t) if id == self.ids.name_field => {
                let bad = t.contains(char::is_whitespace);
                if let Some(f) = self.ids.name_field {
                    ui.with::<TextInput, _>(f, |i| i.set_error(bad));
                }
                if let Some(h) = self.ids.name_help {
                    ui.with::<Label, _>(h, |l| l.set_color(if bad { Tok::Danger } else { Tok::TextTertiary }));
                }
            }
            ActionKind::TextChanged(t) if id == self.ids.filter => self.apply_filter(ui, &t),
            ActionKind::Clicked if id == self.ids.open_dialog => {
                if self.ids.dialog.is_none() {
                    self.build_dialog(ui);
                }
                if let (Some(d), Some(pw)) = (&self.ids.dialog, self.ids.dialog_password) {
                    let root = d.root;
                    ui.with::<TextInput, _>(pw, |t| {
                        t.set_text("");
                        t.set_error(false);
                    });
                    ui.open_dialog(root);
                }
            }
            ActionKind::Clicked if id == self.ids.dialog_cancel => {
                if let Some(d) = &self.ids.dialog {
                    let root = d.root;
                    ui.close(root);
                }
            }
            ActionKind::Clicked | ActionKind::Submitted(_)
                if id == self.ids.dialog_ok || (id == self.ids.dialog_password && matches!(a.kind, ActionKind::Submitted(_))) =>
            {
                let (Some(pw), Some(help), Some(d)) = (self.ids.dialog_password, self.ids.dialog_help, &self.ids.dialog) else {
                    return;
                };
                let root = d.root;
                let empty = ui.get::<TextInput>(pw).is_some_and(|t| t.text().is_empty());
                if empty {
                    ui.with::<TextInput, _>(pw, |t| t.set_error(true));
                    ui.with::<Label, _>(help, |l| {
                        l.set_text("Escribí la contraseña para continuar.");
                        l.set_color(Tok::Danger);
                    });
                    ui.set_focus(Some(pw), true);
                } else {
                    ui.close(root);
                    ui.with::<Label, _>(help, |l| {
                        l.set_text("org.reliquia.paquetes.instalar");
                        l.set_color(Tok::TextTertiary);
                    });
                }
            }
            ActionKind::TextChanged(_) if id == self.ids.dialog_password => {
                if let Some(pw) = self.ids.dialog_password {
                    ui.with::<TextInput, _>(pw, |t| t.set_error(false));
                }
            }
            ActionKind::Clicked if id == self.ids.open_notification => {
                if self.ids.notification.is_none() {
                    self.build_notification(ui);
                }
                if let Some(n) = self.ids.notification {
                    if !ui.is_open(n) {
                        ui.open_corner(n);
                    }
                }
            }
            ActionKind::Clicked if id == self.ids.notification_back => {
                if let Some(n) = self.ids.notification {
                    ui.close(n);
                }
            }
            ActionKind::Clicked if id == self.ids.open_popover => {
                if self.ids.popover.is_none() {
                    self.build_popover(ui);
                }
                if let (Some(p), Some(anchor)) = (self.ids.popover, self.ids.open_popover) {
                    ui.open_popover(anchor, p);
                }
            }
            ActionKind::Clicked if id == self.ids.menu_button => {
                if self.ids.menu_popover.is_none() {
                    self.build_popover(ui);
                }
                if let (Some(p), Some(anchor)) = (self.ids.menu_popover, self.ids.menu_button) {
                    ui.open_popover(anchor, p);
                }
            }
            ActionKind::Toggled(on) if id == self.ids.wifi_switch => {
                if let Some(s) = self.ids.wifi_status {
                    let t = if on { "Conectado a Biblioteca Popular · 192.168.0.14" } else { "Apagado" };
                    ui.with::<Label, _>(s, |l| l.set_text(t));
                }
                if let Some(area) = self.ids.networks_area {
                    ui.set_visible(area, on);
                }
            }
            ActionKind::Toggled(on) if id == self.ids.popover_switch => {
                if let Some(l) = self.ids.popover_list {
                    ui.set_visible(l, on);
                }
            }
            _ => {}
        }
    }

    fn tick(&mut self, ui: &mut Ui, _now: Instant) -> Option<Instant> {
        if self.trace_actions {
            if !self.traced_layout {
                self.traced_layout = true;
                println!("qa:mono_font={}", ui.text_system().mono_family().unwrap_or("none"));
                for (name, opt_id) in [
                    ("theme", self.ids.theme),
                    ("tabs", self.ids.tabs),
                    ("scroll", self.ids.scroll),
                    ("name_field", self.ids.name_field),
                    ("slider", self.ids.slider),
                ] {
                    if let Some(id) = opt_id {
                        let r = ui.rect(id);
                        println!("qa:rect={name}:{:.0},{:.0},{:.0},{:.0}", r.x, r.y, r.w, r.h);
                    }
                }
                let _ = std::io::stdout().flush();
            }
            if let Some(s) = self.ids.scroll {
                let off = ui.get::<ScrollView>(s).map_or(0.0, ScrollView::offset);
                if (off - self.last_scroll_y).abs() > 0.5 {
                    self.last_scroll_y = off;
                    println!("qa:scroll={off:.1}");
                    for (name, opt_id) in [("name_field", self.ids.name_field), ("slider", self.ids.slider)] {
                        if let Some(id) = opt_id {
                            let r = ui.rect(id);
                            println!("qa:rect={name}:{:.0},{:.0},{:.0},{:.0}", r.x, r.y, r.w, r.h);
                        }
                    }
                    let _ = std::io::stdout().flush();
                }
            }
            let focused = ui.focused();
            if focused != self.last_focused {
                self.last_focused = focused;
                if let Some(f) = focused {
                    println!("qa:focus={}", self.widget_tag(f));
                    let _ = std::io::stdout().flush();
                }
            }
        }
        None
    }
}

fn parse_size(s: &str) -> Option<(u32, u32)> {
    let (w, h) = s.split_once(['x', '×'])?;
    Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
}

fn page_index(s: &str) -> usize {
    match s {
        "red" | "network" => 1,
        "lista" | "list" => 2,
        _ => 0,
    }
}

/// Capturas en todas las resoluciones certificadas del plan y en ambos temas.
fn run_qa(dir: PathBuf) -> i32 {
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("reliquia ui-demo: no se pudo crear {}: {e}", dir.display());
        return 1;
    }
    let sizes = [(640, 480), (800, 600), (1024, 600), (1366, 768), (1920, 1080)];
    let mut problems = 0;
    for (w, h) in sizes {
        for (mode, mode_name) in [(ThemeMode::Light, "claro"), (ThemeMode::Dark, "oscuro")] {
            for (page, page_name) in [(0, "componentes"), (1, "red"), (2, "lista")] {
                let cfg = WindowConfig::new("reliquia-ui", "reliquia-ui-demo").size(w, h).theme(mode);
                let mut demo = Demo::new(page);
                let (mut ui, png) = render_headless(&cfg, &mut demo);
                let path = dir.join(format!("{page_name}-{mode_name}-{w}x{h}.png"));
                if let Err(e) = std::fs::write(&path, &png) {
                    eprintln!("no se pudo escribir {}: {e}", path.display());
                    return 1;
                }
                let report = ui.overflow_report();
                if report.is_empty() {
                    println!("ok   {}", path.display());
                } else {
                    problems += report.len();
                    println!("FALLA {} ({} problemas)", path.display(), report.len());
                    for r in report.iter().take(6) {
                        println!("      {r}");
                    }
                }
            }
        }
    }
    if problems == 0 {
        println!("reliquia ui-demo: QA sin desbordes en {} capturas", sizes.len() * 6);
        0
    } else {
        println!("reliquia ui-demo: {problems} problemas de desborde");
        1
    }
}

pub fn run(args: &[String]) -> i32 {
    mark_process_start();
    let mut cfg = WindowConfig::new("reliquia-ui · demo", "reliquia-ui-demo");
    let mut screenshot: Option<PathBuf> = None;
    let mut page = 0;
    let mut trace_actions = std::env::var_os("RELIQUIA_TRACE_ACTIONS").is_some();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-h" | "--help" => {
                println!(
                    "Uso: reliquia ui-demo [--size AxB] [--theme claro|oscuro] [--scale N] [--page componentes|red|lista]\n\
                     \x20                     [--screenshot archivo.png] [--qa carpeta] [--bench] [--exit-after-first-frame] [--trace-actions]"
                );
                return 0;
            }
            "--size" => match it.next().and_then(|s| parse_size(s)) {
                Some((w, h)) => cfg = cfg.size(w, h),
                None => {
                    eprintln!("--size espera ANCHOxALTO, p. ej. 640x480");
                    return 2;
                }
            },
            "--theme" => match it.next().and_then(|s| ThemeMode::parse(s)) {
                Some(m) => cfg.theme = m,
                None => {
                    eprintln!("--theme espera claro u oscuro");
                    return 2;
                }
            },
            "--scale" => cfg.scale = it.next().and_then(|s| s.parse().ok()),
            "--page" => page = it.next().map_or(0, |s| page_index(s)),
            "--screenshot" => screenshot = it.next().map(PathBuf::from),
            "--qa" => return run_qa(it.next().map_or_else(|| PathBuf::from("out/ui-qa"), PathBuf::from)),
            "--bench" => cfg.bench = true,
            "--exit-after-first-frame" => cfg.exit_after_first_frame = true,
            "--trace-actions" => trace_actions = true,
            other => {
                eprintln!("reliquia ui-demo: opción desconocida '{other}'");
                return 2;
            }
        }
    }
    if let Some(path) = screenshot {
        let mut demo = Demo::new(page);
        let (mut ui, png) = render_headless(&cfg, &mut demo);
        if let Err(e) = std::fs::write(&path, png) {
            eprintln!("no se pudo escribir {}: {e}", path.display());
            return 1;
        }
        for r in ui.overflow_report() {
            eprintln!("desborde: {r}");
        }
        println!("{}", path.display());
        return 0;
    }
    match crate::app::run(cfg, Demo::new(page).with_trace_actions(trace_actions)) {
        Ok(_) => 0,
        Err(e) => {
            eprintln!("reliquia ui-demo: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_names_are_unique_enough() {
        assert_eq!(package_name(0), "libacl");
        assert_eq!(package_name(17), "python3-bz2");
        assert_ne!(package_name(512), package_name(0));
        assert_eq!(fmt_thousands(50_000), "50\u{202F}000");
    }

    #[test]
    fn demo_builds_and_has_no_overflow_at_certified_sizes() {
        for (w, h) in [(640, 480), (800, 600), (1024, 600), (1366, 768)] {
            for page in 0..3 {
                let cfg = WindowConfig::new("t", "t").size(w, h);
                let mut demo = Demo::new(page);
                let (mut ui, png) = render_headless(&cfg, &mut demo);
                assert!(png.len() > 1000);
                let report = ui.overflow_report();
                assert!(report.is_empty(), "{w}×{h} página {page}: {report:#?}");
            }
        }
    }

    #[test]
    fn virtual_list_only_shapes_visible_rows() {
        let cfg = WindowConfig::new("t", "t").size(800, 600);
        let mut demo = Demo::new(2);
        let (mut ui, _) = render_headless(&cfg, &mut demo);
        let list = demo.ids.packages.unwrap();
        let cached = ui.get::<VirtualList>(list).unwrap().cached_rows();
        assert!(cached > 5 && cached < 30, "filas moldeadas: {cached}");
        assert_eq!(ui.get::<VirtualList>(list).unwrap().len(), PACKAGES);
        let _ = ui.render_png();
    }
}
