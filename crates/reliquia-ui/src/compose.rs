//! Piezas compuestas del diseño (diálogo, notificación, popover, campo con etiqueta)
//! armadas con los widgets base. Devuelven los ids de sus ranuras para completarlas.

use crate::icons::Icon;
use crate::layout::{Align, Justify, StyleExt, col, row};
use crate::paint::Radii;
use crate::text::TextStyle;
use crate::theme::{Tok, metrics, type_scale};
use crate::ui::Ui;
use crate::widget::{Id, Widget};
use crate::widgets::{Frame, IconView, Label, Sides};

/// Cuadrado de 32 px con un ícono: el «sello» de diálogos y notificaciones.
pub fn seal(ui: &mut Ui, parent: Id, icon: Icon) -> Id {
    let s = ui.add(
        parent,
        Frame::new()
            .fill(Tok::Subtle)
            .border(Tok::Border)
            .radius(metrics::RADIUS_MD)
            .with_style(row().w(32.0).h(32.0).shrink(0.0).justify(Justify::CENTER)),
    );
    ui.add(s, IconView::new(icon));
    s
}

pub struct DialogParts {
    pub root: Id,
    /// Ranura para campos (sangrada para alinearse con el título).
    pub form: Id,
    /// Pie con fondo sutil: los botones van acá, el primario al final.
    pub footer: Id,
}

/// Diálogo de 400 px (o el ancho de la ventana menos 32 en pantallas chicas).
/// Abrilo con [`Ui::open_dialog`]`(parts.root)`.
pub fn dialog(ui: &mut Ui, icon: Icon, title: &str, description: &str) -> DialogParts {
    let vw = ui.viewport().width as f32;
    let compact = vw < 480.0;
    let w = 400f32.min(vw - 32.0);
    let root = ui.create(
        Frame::new()
            .fill(Tok::Surface)
            .border(Tok::Border)
            .radius(metrics::RADIUS_XL)
            .shadow()
            .with_style(col().w(w)),
    );
    let body = ui.add(root, Frame::new().with_style(col().pad(20.0).gap(16.0)));
    let head = ui.add(body, Frame::row().with_style(row().gap(12.0).align(Align::START)));
    seal(ui, head, icon);
    let texts = ui.add(head, Frame::new().with_style(col().gap(4.0).grow(1.0).shrink(1.0).min_w(0.0)));
    ui.add(texts, Label::new(title).text_style(type_scale::TITLE).wrap().color(Tok::Text));
    if !description.is_empty() {
        ui.add(texts, Label::paragraph(description));
    }
    let indent = if compact { 0.0 } else { 44.0 };
    let form = ui.add(body, Frame::new().with_style(col().gap(10.0).pad4(0.0, 0.0, 0.0, indent)));
    let footer = ui.add(
        root,
        Frame::row()
            .fill(Tok::Subtle)
            .border_side(Tok::Border, Sides::Top)
            .radii(Radii(0.0, 0.0, metrics::RADIUS_XL, metrics::RADIUS_XL))
            .with_style(row().gap(8.0).pad_xy(20.0, 12.0).justify(Justify::FLEX_END).wrap()),
    );
    DialogParts { root, form, footer }
}

pub struct NotificationParts {
    pub root: Id,
    pub title: Id,
    pub body: Id,
    /// Fila de acciones (botones chicos).
    pub actions: Id,
}

/// Notificación de 340 px. Abrila con [`Ui::open_corner`] o ponela en un contenedor.
pub fn notification(ui: &mut Ui, icon: Icon, title: &str, time: &str, body: &str) -> NotificationParts {
    let vw = ui.viewport().width as f32;
    let root = ui.create(
        Frame::row()
            .fill(Tok::Surface)
            .border(Tok::Border)
            .radius(metrics::RADIUS_LG)
            .shadow()
            .with_style(row().gap(12.0).pad(12.0).align(Align::START).w(340f32.min(vw - 32.0))),
    );
    seal(ui, root, icon);
    let content = ui.add(root, Frame::new().with_style(col().gap(2.0).grow(1.0).shrink(1.0).min_w(0.0)));
    let head = ui.add(content, Frame::row().with_style(row().gap(8.0)));
    let title = ui.add(head, Label::new(title).text_style(type_scale::STRONG));
    ui.update_style(title, |s| s.flex_grow = 1.0);
    ui.add(head, Label::new(time).text_style(type_scale::SMALL).color(Tok::TextTertiary));
    let body = ui.add(content, Label::paragraph(body));
    let actions = ui.add(content, Frame::row().with_style(row().gap(4.0).pad4(6.0, 0.0, 0.0, 0.0)));
    NotificationParts { root, title, body, actions }
}

/// Panel flotante para popovers de bandeja (Wi‑Fi, sonido). Abrilo con [`Ui::open_popover`].
pub fn popover(ui: &mut Ui, width: f32) -> Id {
    let vw = ui.viewport().width as f32;
    ui.create(
        Frame::new()
            .fill(Tok::Surface)
            .border(Tok::Border)
            .radius(metrics::RADIUS_LG)
            .shadow()
            .with_style(col().pad(6.0).gap(2.0).w(width.min(vw - 16.0))),
    )
}

pub struct FieldParts {
    pub root: Id,
    pub input: Id,
    pub help: Option<Id>,
}

/// Etiqueta arriba, control y (opcional) ayuda o error abajo. El error siempre lleva
/// texto: el color solo no alcanza.
pub fn field(ui: &mut Ui, parent: Id, label: &str, control: impl Widget, help: Option<&str>) -> FieldParts {
    let root = ui.add(parent, Frame::new().with_style(col().gap(6.0)));
    ui.add(root, Label::new(label).text_style(type_scale::LABEL));
    let input = ui.add(root, control);
    let help = help.map(|h| ui.add(root, Label::new(h).text_style(type_scale::SMALL).color(Tok::TextTertiary).wrap()));
    FieldParts { root, input, help }
}

/// Encabezado de sección: título y nota opcional.
pub fn heading(ui: &mut Ui, parent: Id, title: &str, style: TextStyle, note: Option<&str>) -> Id {
    let root = ui.add(parent, Frame::new().with_style(col().gap(4.0)));
    ui.add(root, Label::new(title).text_style(style).wrap());
    if let Some(n) = note {
        ui.add(root, Label::new(n).text_style(type_scale::BODY).color(Tok::TextSecondary).wrap());
    }
    root
}
