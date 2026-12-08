//! El árbol de la interfaz: widgets en nodos de `taffy`, foco, hover, capas flotantes
//! y la región sucia que decide qué píxeles se vuelven a pintar.

use std::time::{Duration, Instant};

use taffy::{AvailableSpace, Dimension, Display, Size as TSize, Style, TaffyTree};
use tiny_skia::PixmapMut;

use crate::event::{CursorShape, Event, Key, KeyEvent, Modifiers, PointerButton};
use crate::geom::{DirtyRegion, IRect, Rect};
use crate::paint::{PaintCx, Resources};
use crate::text::TextSystem;
use crate::theme::{Theme, Tok};
use crate::widget::{Action, ActionKind, ClipboardOp, EventCx, Id, State, Widget, downcast_mut, downcast_ref};
use crate::widgets::{Frame, Radio, TooltipBubble};
use crate::{COMPACT_BREAKPOINT_PX, ThemeMode, Viewport};

/// Demora antes de mostrar una ayuda emergente.
const TOOLTIP_DELAY: Duration = Duration::from_millis(600);
/// Separación entre un popover y su ancla.
const POPOVER_GAP: f32 = 6.0;
/// Margen mínimo a los bordes de la ventana para capas flotantes.
const EDGE: f32 = 8.0;

pub(crate) struct Node {
    widget: Box<dyn Widget>,
    abs: Rect,
    clip: Option<Rect>,
    visible: bool,
    shown_display: Display,
    responsive: Option<Box<(Style, Style)>>,
    tooltip: Option<String>,
}

impl Node {
    fn new(widget: Box<dyn Widget>) -> Self {
        Self {
            widget,
            abs: Rect::ZERO,
            clip: None,
            visible: false,
            shown_display: Display::Flex,
            responsive: None,
            tooltip: None,
        }
    }

    /// Lo que mancha al pintarse, recortado por sus ancestros.
    fn dirty_bounds(&self) -> Option<Rect> {
        let b = self.widget.paint_bounds(self.abs);
        match self.clip {
            Some(c) => b.intersect(&c),
            None => Some(b),
        }
    }
}

/// Tipo de capa flotante.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayKind {
    /// Anclado a un widget; se cierra con Escape o clic afuera.
    Popover,
    /// Centrado, con velo; bloquea el resto de la ventana.
    Dialog,
    /// Abajo a la derecha (notificaciones dentro de la ventana).
    Corner,
    Tooltip,
}

struct Overlay {
    root: Id,
    kind: OverlayKind,
    anchor: Option<Id>,
}

#[derive(Default, Clone, Copy)]
struct Interaction {
    hover: Option<Id>,
    pressed: Option<Id>,
    focus: Option<Id>,
    focus_visible: bool,
}

impl Interaction {
    fn state(&self, id: Id) -> State {
        State {
            hovered: self.hover == Some(id),
            pressed: self.pressed == Some(id),
            focused: self.focus == Some(id),
            focus_visible: self.focus_visible,
        }
    }
}

/// Estadísticas del último cuadro, para el banco de pruebas.
#[derive(Debug, Default, Clone, Copy)]
pub struct FrameStats {
    pub rects: usize,
    pub pixels: i64,
    pub full: bool,
    pub paint: Duration,
    pub layout: Duration,
}

pub struct Ui {
    tree: TaffyTree<Node>,
    root: Id,
    overlays: Vec<Overlay>,
    theme: Theme,
    res: Resources,
    /// Tamaño en píxeles físicos.
    physical: (u32, u32),
    compact: bool,
    ix: Interaction,
    pointer: Option<(f32, f32)>,
    mods: Modifiers,
    dirty: DirtyRegion,
    needs_layout: bool,
    needs_place: bool,
    actions: Vec<Action>,
    clipboard_ops: Vec<ClipboardOp>,
    responsive_nodes: Vec<Id>,
    tooltip_pending: Option<(Id, Instant)>,
    tooltip_shown: Option<Id>,
    scratch: Vec<u8>,
    pub stats: FrameStats,
}

impl Ui {
    /// Crea un árbol vacío para una ventana de `width`×`height` píxeles físicos.
    pub fn new(mode: ThemeMode, scale: f32, width: u32, height: u32) -> Self {
        let mut tree: TaffyTree<Node> = TaffyTree::new();
        let root_widget = Frame::new().fill(Tok::Canvas);
        let root = tree
            .new_leaf_with_context(root_widget.style(), Node::new(Box::new(root_widget)))
            .expect("taffy: nodo raíz");
        let mut ui = Self {
            tree,
            root,
            overlays: Vec::new(),
            theme: Theme::new(mode),
            res: Resources::new(scale.max(0.5)),
            physical: (0, 0),
            compact: false,
            ix: Interaction::default(),
            pointer: None,
            mods: Modifiers::default(),
            dirty: DirtyRegion::default(),
            needs_layout: true,
            needs_place: true,
            actions: Vec::new(),
            clipboard_ops: Vec::new(),
            responsive_nodes: Vec::new(),
            tooltip_pending: None,
            tooltip_shown: None,
            scratch: Vec::new(),
            stats: FrameStats::default(),
        };
        ui.resize(width, height);
        ui
    }

    // -----------------------------------------------------------------------------------------
    // Construcción del árbol
    // -----------------------------------------------------------------------------------------

    pub fn root(&self) -> Id {
        self.root
    }

    /// Agrega `widget` como último hijo de `parent`.
    pub fn add(&mut self, parent: Id, widget: impl Widget) -> Id {
        let mut style = widget.style();
        if let Some(p) = self.tree.get_node_context(parent) {
            p.widget.adjust_child_style(&mut style);
        }
        let shown = style.display;
        let mut node = Node::new(Box::new(widget));
        node.shown_display = if shown == Display::None { Display::Flex } else { shown };
        let id = self.tree.new_leaf_with_context(style, node).expect("taffy: nuevo nodo");
        self.tree.add_child(parent, id).expect("taffy: agregar hijo");
        self.needs_layout = true;
        id
    }

    /// Crea un nodo suelto (contenido de un popover o diálogo, antes de abrirlo).
    pub fn create(&mut self, widget: impl Widget) -> Id {
        let style = widget.style();
        let id = self.tree.new_leaf_with_context(style, Node::new(Box::new(widget))).expect("taffy: nuevo nodo");
        id
    }

    pub fn children(&self, id: Id) -> Vec<Id> {
        self.tree.children(id).unwrap_or_default()
    }

    pub fn parent(&self, id: Id) -> Option<Id> {
        self.tree.parent(id)
    }

    /// Elimina un nodo y todo su subárbol.
    pub fn remove(&mut self, id: Id) {
        let mut stack = vec![id];
        let mut all = Vec::new();
        while let Some(n) = stack.pop() {
            stack.extend(self.children(n));
            all.push(n);
        }
        for n in &all {
            self.mark_repaint(*n);
            for slot in [&mut self.ix.hover, &mut self.ix.pressed, &mut self.ix.focus] {
                if *slot == Some(*n) {
                    *slot = None;
                }
            }
            if self.tooltip_pending.is_some_and(|(t, _)| t == *n) {
                self.tooltip_pending = None;
            }
        }
        self.responsive_nodes.retain(|r| !all.contains(r));
        self.overlays.retain(|o| o.root != id);
        if let Some(p) = self.tree.parent(id) {
            let _ = self.tree.remove_child(p, id);
        }
        for n in all.into_iter().rev() {
            let _ = self.tree.remove(n);
        }
        self.needs_layout = true;
    }

    pub fn clear_children(&mut self, id: Id) {
        for c in self.children(id) {
            self.remove(c);
        }
    }

    pub fn style(&self, id: Id) -> Style {
        self.tree.style(id).cloned().unwrap_or_default()
    }

    pub fn set_style(&mut self, id: Id, style: Style) {
        if let Some(n) = self.tree.get_node_context_mut(id) {
            if style.display != Display::None {
                n.shown_display = style.display;
            }
        }
        let _ = self.tree.set_style(id, style);
        self.needs_layout = true;
        self.mark_repaint(id);
    }

    /// Modifica el estilo de layout de un nodo.
    pub fn update_style(&mut self, id: Id, f: impl FnOnce(&mut Style)) {
        let mut s = self.style(id);
        f(&mut s);
        self.set_style(id, s);
    }

    /// Estilos distintos a cada lado del breakpoint de 720 px.
    pub fn set_responsive(&mut self, id: Id, wide: Style, compact: Style) {
        let chosen = if self.compact { compact.clone() } else { wide.clone() };
        if let Some(n) = self.tree.get_node_context_mut(id) {
            n.responsive = Some(Box::new((wide, compact)));
        }
        if !self.responsive_nodes.contains(&id) {
            self.responsive_nodes.push(id);
        }
        self.set_style(id, chosen);
    }

    pub fn set_visible(&mut self, id: Id, visible: bool) {
        let mut s = self.style(id);
        let shown = self.tree.get_node_context(id).map_or(Display::Flex, |n| n.shown_display);
        let want = if visible { shown } else { Display::None };
        if s.display != want {
            if !visible {
                self.mark_repaint(id);
            }
            s.display = want;
            let _ = self.tree.set_style(id, s);
            self.needs_layout = true;
        }
    }

    pub fn is_visible(&self, id: Id) -> bool {
        self.tree.get_node_context(id).is_some_and(|n| n.visible)
    }

    pub fn set_tooltip(&mut self, id: Id, text: impl Into<String>) {
        if let Some(n) = self.tree.get_node_context_mut(id) {
            n.tooltip = Some(text.into());
        }
    }

    /// Lectura tipada de un widget.
    pub fn get<T: Widget>(&self, id: Id) -> Option<&T> {
        self.tree.get_node_context(id).and_then(|n| downcast_ref::<T>(n.widget.as_ref()))
    }

    /// Modifica un widget; se repinta y se vuelve a medir.
    pub fn with<T: Widget, R>(&mut self, id: Id, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        let r = {
            let n = self.tree.get_node_context_mut(id)?;
            let w = downcast_mut::<T>(n.widget.as_mut())?;
            f(w)
        };
        let _ = self.tree.mark_dirty(id);
        self.needs_layout = true;
        self.mark_repaint(id);
        Some(r)
    }

    /// Rectángulo actual de un nodo (lógico, coordenadas de ventana).
    pub fn rect(&mut self, id: Id) -> Rect {
        self.update();
        self.tree.get_node_context(id).map_or(Rect::ZERO, |n| n.abs)
    }

    // -----------------------------------------------------------------------------------------
    // Ventana, tema y escala
    // -----------------------------------------------------------------------------------------

    pub fn scale(&self) -> f32 {
        self.res.scale()
    }

    pub fn viewport(&self) -> Viewport {
        let s = self.scale();
        Viewport { width: (self.physical.0 as f32 / s) as u32, height: (self.physical.1 as f32 / s) as u32 }
    }

    fn logical_size(&self) -> (f32, f32) {
        let s = self.scale();
        (self.physical.0 as f32 / s, self.physical.1 as f32 / s)
    }

    pub fn is_compact(&self) -> bool {
        self.compact
    }

    /// Nuevo tamaño en píxeles físicos. Devuelve `true` si se cruzó el breakpoint.
    pub fn resize(&mut self, width: u32, height: u32) -> bool {
        if (width, height) == self.physical {
            return false;
        }
        self.physical = (width.max(1), height.max(1));
        let (w, h) = self.logical_size();
        let _ = self.tree.set_style(self.root, Self::root_style(w, h));
        let compact = (w as u32) < COMPACT_BREAKPOINT_PX;
        let crossed = compact != self.compact;
        self.compact = compact;
        if crossed {
            for id in self.responsive_nodes.clone() {
                let chosen = self
                    .tree
                    .get_node_context(id)
                    .and_then(|n| n.responsive.as_ref())
                    .map(|r| if compact { r.1.clone() } else { r.0.clone() });
                if let Some(s) = chosen {
                    self.set_style(id, s);
                }
            }
        }
        self.needs_layout = true;
        self.invalidate_all();
        crossed
    }

    fn root_style(w: f32, h: f32) -> Style {
        Style {
            size: TSize { width: Dimension::length(w), height: Dimension::length(h) },
            flex_direction: taffy::FlexDirection::Column,
            ..Default::default()
        }
    }

    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    pub fn set_theme(&mut self, mode: ThemeMode) {
        if self.theme.mode != mode {
            self.theme = Theme::new(mode);
            self.invalidate_all();
        }
    }

    pub fn set_scale(&mut self, scale: f32) {
        if (scale - self.scale()).abs() > f32::EPSILON {
            self.res.set_scale(scale);
            for id in self.all_nodes() {
                let _ = self.tree.mark_dirty(id);
            }
            let (pw, ph) = self.physical;
            self.physical = (0, 0);
            self.resize(pw, ph);
        }
    }

    pub fn text_system(&mut self) -> &mut TextSystem {
        &mut self.res.text
    }

    pub fn resources(&mut self) -> &mut Resources {
        &mut self.res
    }

    /// Todo vuelve a pintarse en el próximo cuadro.
    pub fn invalidate_all(&mut self) {
        let (w, h) = self.physical;
        self.dirty.add(IRect::new(0, 0, w as i32, h as i32));
    }

    pub fn mark_repaint(&mut self, id: Id) {
        let s = self.scale();
        if let Some(n) = self.tree.get_node_context(id) {
            if n.visible {
                if let Some(b) = n.dirty_bounds() {
                    self.dirty.add(b.to_physical(s));
                }
            }
        }
    }

    pub fn take_actions(&mut self) -> Vec<Action> {
        std::mem::take(&mut self.actions)
    }

    pub fn has_pending_actions(&self) -> bool {
        !self.actions.is_empty()
    }

    pub fn take_clipboard_ops(&mut self) -> Vec<ClipboardOp> {
        std::mem::take(&mut self.clipboard_ops)
    }

    /// Entrega texto recibido del portapapeles al widget que lo pidió (o al que tiene el foco).
    pub fn deliver_paste(&mut self, widget: Id, text: String) {
        self.update();
        let target = if self.tree.get_node_context(widget).is_some() { Some(widget) } else { self.ix.focus };
        if let Some(id) = target {
            self.dispatch(id, &Event::Paste(text));
        }
    }

    pub fn cursor(&self) -> CursorShape {
        self.ix
            .hover
            .and_then(|h| self.tree.get_node_context(h))
            .map_or(CursorShape::Default, |n| n.widget.cursor())
    }

    pub fn focused(&self) -> Option<Id> {
        self.ix.focus
    }

    // -----------------------------------------------------------------------------------------
    // Capas flotantes
    // -----------------------------------------------------------------------------------------

    /// Abre `content` (creado con [`Ui::create`]) como popover anclado a `anchor`.
    pub fn open_popover(&mut self, anchor: Id, content: Id) {
        self.close_overlays_of_kind(OverlayKind::Popover);
        self.overlays.push(Overlay { root: content, kind: OverlayKind::Popover, anchor: Some(anchor) });
        self.needs_layout = true;
    }

    /// Abre `content` como diálogo modal centrado. El foco pasa al primer control.
    pub fn open_dialog(&mut self, content: Id) {
        self.hide_tooltip();
        self.close_overlays_of_kind(OverlayKind::Popover);
        self.overlays.push(Overlay { root: content, kind: OverlayKind::Dialog, anchor: None });
        self.needs_layout = true;
        self.invalidate_all();
        self.update();
        let first = self.focusables(content).into_iter().next();
        self.set_focus(first, true);
    }

    /// Muestra `content` abajo a la derecha (notificación dentro de la ventana).
    pub fn open_corner(&mut self, content: Id) {
        self.overlays.push(Overlay { root: content, kind: OverlayKind::Corner, anchor: None });
        self.needs_layout = true;
    }

    pub fn is_open(&self, content: Id) -> bool {
        self.overlays.iter().any(|o| o.root == content)
    }

    /// Cierra una capa. El nodo sigue existiendo (se puede volver a abrir).
    pub fn close(&mut self, content: Id) {
        let Some(pos) = self.overlays.iter().position(|o| o.root == content) else { return };
        let ov = self.overlays.remove(pos);
        if ov.kind == OverlayKind::Dialog {
            self.invalidate_all();
        }
        let mut stack = vec![ov.root];
        while let Some(n) = stack.pop() {
            self.mark_repaint(n);
            stack.extend(self.children(n));
            if let Some(node) = self.tree.get_node_context_mut(n) {
                node.visible = false;
            }
            for slot in [&mut self.ix.hover, &mut self.ix.pressed] {
                if *slot == Some(n) {
                    *slot = None;
                }
            }
            if self.ix.focus == Some(n) {
                self.ix.focus = None;
            }
        }
        if let Some(a) = ov.anchor {
            if ov.kind == OverlayKind::Popover && self.tree.get_node_context(a).is_some() {
                let vis = self.ix.focus_visible;
                self.set_focus(Some(a).filter(|a| self.is_focusable(*a)), vis);
            }
        }
        self.needs_place = true;
    }

    fn close_overlays_of_kind(&mut self, kind: OverlayKind) {
        let roots: Vec<Id> = self.overlays.iter().filter(|o| o.kind == kind).map(|o| o.root).collect();
        for r in roots {
            self.close(r);
        }
    }

    fn dismiss(&mut self, root: Id) {
        self.close(root);
        self.actions.push(Action { id: root, kind: ActionKind::Dismissed });
    }

    fn overlay_of(&self, id: Id) -> Option<Id> {
        let mut cur = id;
        while let Some(p) = self.tree.parent(cur) {
            cur = p;
        }
        self.overlays.iter().find(|o| o.root == cur).map(|o| o.root)
    }

    fn hide_tooltip(&mut self) {
        self.tooltip_pending = None;
        if let Some(t) = self.tooltip_shown.take() {
            self.close(t);
            self.remove(t);
        }
    }

    /// Próximo instante en que la interfaz necesita despertarse sola (ayudas emergentes).
    pub fn next_deadline(&self) -> Option<Instant> {
        self.tooltip_pending.map(|(_, t)| t)
    }

    /// Avanza los temporizadores.
    pub fn tick(&mut self, now: Instant) {
        if let Some((id, at)) = self.tooltip_pending {
            if now >= at {
                self.tooltip_pending = None;
                let text = self.tree.get_node_context(id).and_then(|n| n.tooltip.clone());
                if let (Some(text), true) = (text, self.ix.hover == Some(id)) {
                    let bubble = self.create(TooltipBubble::new(text));
                    self.overlays.push(Overlay { root: bubble, kind: OverlayKind::Tooltip, anchor: Some(id) });
                    self.tooltip_shown = Some(bubble);
                    self.needs_layout = true;
                }
            }
        }
    }

    // -----------------------------------------------------------------------------------------
    // Layout y posiciones absolutas
    // -----------------------------------------------------------------------------------------

    fn compute(tree: &mut TaffyTree<Node>, text: &mut TextSystem, root: Id, avail: TSize<AvailableSpace>) {
        let _ = tree.compute_layout_with_measure(root, avail, |input, _id, ctx, style| {
            taffy::compute_leaf_layout(input, style, |_, _| 0.0, |known, avail| match ctx {
                Some(n) if n.widget.has_measure() => n.widget.measure(text, known, avail),
                _ => TSize::ZERO,
            })
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn place(
        tree: &mut TaffyTree<Node>,
        dirty: &mut DirtyRegion,
        scale: f32,
        id: Id,
        ox: f32,
        oy: f32,
        clip: Option<Rect>,
        visible: bool,
    ) {
        let Ok(layout) = tree.layout(id).copied() else { return };
        let hidden = tree.style(id).is_ok_and(|s| s.display == Display::None);
        let children = tree.children(id).unwrap_or_default();
        let mut content = (0.0f32, 0.0f32);
        for c in &children {
            if let Ok(cl) = tree.layout(*c) {
                content.0 = content.0.max(cl.location.x + cl.size.width + layout.padding.right);
                content.1 = content.1.max(cl.location.y + cl.size.height + layout.padding.bottom);
            }
        }
        let abs = Rect::new(ox + layout.location.x, oy + layout.location.y, layout.size.width, layout.size.height);
        let vis = visible && !hidden;
        let Some(node) = tree.get_node_context_mut(id) else { return };
        if node.abs != abs || node.visible != vis || node.clip != clip {
            if node.visible {
                if let Some(b) = node.dirty_bounds() {
                    dirty.add(b.to_physical(scale));
                }
            }
            node.abs = abs;
            node.visible = vis;
            node.clip = clip;
            if vis {
                if let Some(b) = node.dirty_bounds() {
                    dirty.add(b.to_physical(scale));
                }
            }
        }
        node.widget.set_content_size(content, (abs.w, abs.h));
        let (sx, sy) = node.widget.scroll_offset();
        let child_clip = if node.widget.clips() {
            Some(clip.map_or(abs, |c| c.intersect(&abs).unwrap_or(Rect::ZERO)))
        } else {
            clip
        };
        for c in children {
            Self::place(tree, dirty, scale, c, abs.x - sx, abs.y - sy, child_clip, vis);
        }
    }

    /// Aplica layout y posiciones pendientes. Lo llaman `render` y los eventos.
    pub fn update(&mut self) {
        if !self.needs_layout && !self.needs_place {
            return;
        }
        let t0 = Instant::now();
        let (vw, vh) = self.logical_size();
        let scale = self.scale();
        if self.needs_layout {
            let avail = TSize { width: AvailableSpace::Definite(vw), height: AvailableSpace::Definite(vh) };
            Self::compute(&mut self.tree, &mut self.res.text, self.root, avail);
            for ov in &self.overlays {
                let s = self.tree.style(ov.root).cloned().unwrap_or_default();
                let width = if s.size.width.is_auto() {
                    AvailableSpace::MaxContent
                } else {
                    AvailableSpace::Definite(vw - 2.0 * EDGE)
                };
                let avail = TSize { width, height: AvailableSpace::MaxContent };
                Self::compute(&mut self.tree, &mut self.res.text, ov.root, avail);
            }
        }
        Self::place(&mut self.tree, &mut self.dirty, scale, self.root, 0.0, 0.0, None, true);
        let overlays: Vec<(Id, OverlayKind, Option<Id>)> =
            self.overlays.iter().map(|o| (o.root, o.kind, o.anchor)).collect();
        for (root, kind, anchor) in overlays {
            let size = self.tree.layout(root).map(|l| l.size).unwrap_or(TSize::ZERO);
            let anchor_rect = anchor.and_then(|a| self.tree.get_node_context(a)).map(|n| n.abs);
            let (x, y) = Self::overlay_position(kind, anchor_rect, (size.width, size.height), (vw, vh));
            Self::place(&mut self.tree, &mut self.dirty, scale, root, x.round(), y.round(), None, true);
        }
        self.needs_layout = false;
        self.needs_place = false;
        self.stats.layout = t0.elapsed();
    }

    fn overlay_position(kind: OverlayKind, anchor: Option<Rect>, size: (f32, f32), vp: (f32, f32)) -> (f32, f32) {
        let (w, h) = size;
        let (vw, vh) = vp;
        let clamp_x = |x: f32| x.min(vw - EDGE - w).max(EDGE);
        let centered = (((vw - w) / 2.0).max(EDGE), ((vh - h) / 2.0).max(EDGE));
        match (kind, anchor) {
            (OverlayKind::Corner, _) => ((vw - w - 16.0).max(EDGE), (vh - h - 16.0).max(EDGE)),
            (OverlayKind::Dialog, _) | (_, None) => centered,
            (OverlayKind::Tooltip, Some(a)) => {
                let below = a.bottom() + POPOVER_GAP;
                let y = if below + h > vh - EDGE { a.y - POPOVER_GAP - h } else { below };
                (clamp_x(a.x + (a.w - w) / 2.0), y)
            }
            (OverlayKind::Popover, Some(a)) => {
                let below = a.bottom() + POPOVER_GAP;
                let y = if below + h > vh - EDGE && a.y - POPOVER_GAP - h >= EDGE {
                    a.y - POPOVER_GAP - h
                } else {
                    below.min(vh - EDGE - h).max(EDGE)
                };
                (clamp_x(a.x), y)
            }
        }
    }

    fn all_nodes(&self) -> Vec<Id> {
        let mut out = Vec::new();
        let mut stack: Vec<Id> = vec![self.root];
        stack.extend(self.overlays.iter().map(|o| o.root));
        while let Some(n) = stack.pop() {
            out.push(n);
            stack.extend(self.children(n));
        }
        out
    }

    // -----------------------------------------------------------------------------------------
    // Pintado
    // -----------------------------------------------------------------------------------------

    fn paint_node(tree: &mut TaffyTree<Node>, id: Id, cx: &mut PaintCx<'_>, ix: &Interaction) {
        let children = tree.children(id).unwrap_or_default();
        let Some(node) = tree.get_node_context_mut(id) else { return };
        if !node.visible {
            return;
        }
        let abs = node.abs;
        let visible_area = cx.visible();
        let self_visible = node.widget.paint_bounds(abs).intersects(&visible_area);
        let st = ix.state(id);
        if self_visible {
            node.widget.paint(cx, abs, st);
        }
        if node.widget.clips() {
            if !abs.intersects(&visible_area) {
                return;
            }
            cx.with_clip(abs, |cx| {
                for c in &children {
                    Self::paint_node(tree, *c, cx, ix);
                }
            });
        } else {
            for c in &children {
                Self::paint_node(tree, *c, cx, ix);
            }
        }
        if self_visible {
            if let Some(node) = tree.get_node_context_mut(id) {
                node.widget.paint_after(cx, abs, st);
            }
        }
    }

    fn paint_scene(tree: &mut TaffyTree<Node>, root: Id, overlays: &[Overlay], ix: &Interaction, cx: &mut PaintCx<'_>) {
        Self::paint_node(tree, root, cx, ix);
        for ov in overlays {
            if ov.kind == OverlayKind::Dialog {
                let c = cx.color(Tok::Scrim);
                let v = cx.visible();
                cx.fill_rect(v, c);
            }
            Self::paint_node(tree, ov.root, cx, ix);
        }
    }

    /// `true` si hay algo pendiente de pintar.
    pub fn needs_paint(&mut self) -> bool {
        self.update();
        !self.dirty.is_empty()
    }

    /// Pinta lo sucio en `buf` (BGRX, `width`×`height` físicos, sin relleno de filas)
    /// y devuelve los rectángulos que cambiaron, para enviarlos al servidor X.
    pub fn render(&mut self, buf: &mut [u8], width: u32, height: u32) -> Vec<IRect> {
        self.update();
        let bounds = IRect::new(0, 0, width as i32, height as i32);
        self.dirty.clip_to(bounds);
        let rects = self.dirty.take();
        if rects.is_empty() {
            return rects;
        }
        let t0 = Instant::now();
        let area: i64 = rects.iter().map(IRect::area).sum();
        let full = area * 10 > bounds.area() * 6;
        let ix = self.ix;
        if full {
            if let Some(pm) = PixmapMut::from_bytes(&mut buf[..(width * height * 4) as usize], width, height) {
                let mut cx = PaintCx::new(pm, (0, 0), &mut self.res, &self.theme);
                Self::paint_scene(&mut self.tree, self.root, &self.overlays, &ix, &mut cx);
            }
            self.stats = FrameStats { rects: 1, pixels: bounds.area(), full: true, paint: t0.elapsed(), ..self.stats };
            return vec![bounds];
        }
        for r in &rects {
            let n = (r.w * r.h * 4) as usize;
            if self.scratch.len() < n {
                self.scratch.resize(n, 0);
            }
            let scratch = &mut self.scratch[..n];
            scratch.fill(0);
            if let Some(pm) = PixmapMut::from_bytes(scratch, r.w as u32, r.h as u32) {
                let mut cx = PaintCx::new(pm, (r.x, r.y), &mut self.res, &self.theme);
                Self::paint_scene(&mut self.tree, self.root, &self.overlays, &ix, &mut cx);
            }
            let row = (r.w * 4) as usize;
            for y in 0..r.h as usize {
                let src = &self.scratch[y * row..(y + 1) * row];
                let dst_start = (((r.y as usize + y) * width as usize) + r.x as usize) * 4;
                buf[dst_start..dst_start + row].copy_from_slice(src);
            }
        }
        // El búfer de trabajo no se guarda si quedó grande (p. ej. tras un diálogo).
        if self.scratch.len() > 256 * 1024 {
            self.scratch = Vec::new();
        }
        self.stats = FrameStats { rects: rects.len(), pixels: area, full: false, paint: t0.elapsed(), ..self.stats };
        rects
    }

    /// Pinta la ventana entera y la devuelve como PNG (capturas y QA sin servidor X).
    pub fn render_png(&mut self) -> Vec<u8> {
        let (w, h) = self.physical;
        let mut buf = vec![0u8; (w * h * 4) as usize];
        self.invalidate_all();
        self.render(&mut buf, w, h);
        crate::paint::encode_png_bgra(&buf, w, h).unwrap_or_default()
    }

    // -----------------------------------------------------------------------------------------
    // Eventos
    // -----------------------------------------------------------------------------------------

    fn dispatch(&mut self, id: Id, ev: &Event) -> bool {
        let before = self.actions.len();
        let (handled, req, toggled_radio) = {
            let Some(node) = self.tree.get_node_context_mut(id) else { return false };
            let mut cx = EventCx::new(
                id,
                node.abs,
                &mut self.res.text,
                &self.theme,
                self.mods,
                &mut self.actions,
                &mut self.clipboard_ops,
            );
            let handled = node.widget.event(ev, &mut cx);
            let req = cx.req;
            let radio = downcast_ref::<Radio>(node.widget.as_ref()).map(|r| r.group);
            (handled, req, radio)
        };
        if req.repaint {
            self.mark_repaint(id);
        }
        if req.relayout {
            let _ = self.tree.mark_dirty(id);
            self.needs_layout = true;
        }
        if req.reposition {
            self.needs_place = true;
        }
        if req.focus {
            let vis = self.ix.focus_visible;
            self.set_focus(Some(id), vis);
        }
        if req.capture {
            self.ix.pressed = Some(id);
        }
        if req.release && self.ix.pressed == Some(id) {
            self.ix.pressed = None;
        }
        if req.close_overlay {
            if let Some(root) = self.overlay_of(id) {
                self.close(root);
            }
        }
        if let Some(group) = toggled_radio {
            let turned_on = self.actions[before..].iter().any(|a| a.id == id && a.kind == ActionKind::Toggled(true));
            if turned_on {
                for other in self.all_nodes() {
                    if other == id {
                        continue;
                    }
                    let same = self.get::<Radio>(other).is_some_and(|r| r.group == group && r.checked);
                    if same {
                        self.with::<Radio, _>(other, |r| r.checked = false);
                    }
                }
            }
        }
        handled
    }

    fn hit_in(&self, id: Id, x: f32, y: f32) -> Option<Id> {
        let node = self.tree.get_node_context(id)?;
        if !node.visible {
            return None;
        }
        if let Some(c) = node.clip {
            if !c.contains(x, y) {
                return None;
            }
        }
        if node.widget.clips() && !node.abs.contains(x, y) {
            return None;
        }
        for c in self.children(id).into_iter().rev() {
            if let Some(h) = self.hit_in(c, x, y) {
                return Some(h);
            }
        }
        node.abs.contains(x, y).then_some(id)
    }

    /// Nodo más profundo bajo el punto, respetando capas y modales.
    pub fn hit(&self, x: f32, y: f32) -> Option<Id> {
        for ov in self.overlays.iter().rev() {
            if ov.kind == OverlayKind::Tooltip {
                continue;
            }
            if let Some(h) = self.hit_in(ov.root, x, y) {
                return Some(h);
            }
            if ov.kind == OverlayKind::Dialog {
                return None;
            }
        }
        self.hit_in(self.root, x, y)
    }

    fn hit_interactive(&self, x: f32, y: f32) -> Option<Id> {
        let mut cur = self.hit(x, y);
        while let Some(id) = cur {
            if self.tree.get_node_context(id).is_some_and(|n| n.widget.interactive()) {
                return Some(id);
            }
            cur = self.tree.parent(id);
        }
        None
    }

    fn is_focusable(&self, id: Id) -> bool {
        self.tree.get_node_context(id).is_some_and(|n| n.visible && n.widget.focusable())
    }

    fn focusables(&self, scope: Id) -> Vec<Id> {
        let mut out = Vec::new();
        let mut stack = vec![scope];
        while let Some(n) = stack.pop() {
            if self.is_focusable(n) {
                out.push(n);
            }
            let mut ch = self.children(n);
            ch.reverse();
            stack.extend(ch);
        }
        out
    }

    pub fn set_focus(&mut self, id: Option<Id>, visible: bool) {
        let changed_vis = self.ix.focus_visible != visible;
        self.ix.focus_visible = visible;
        if self.ix.focus == id {
            if changed_vis {
                if let Some(f) = id {
                    self.mark_repaint(f);
                }
            }
            return;
        }
        if let Some(old) = self.ix.focus.take() {
            self.dispatch(old, &Event::FocusOut);
            self.mark_repaint(old);
        }
        self.ix.focus = id;
        if let Some(new) = id {
            self.dispatch(new, &Event::FocusIn);
            self.mark_repaint(new);
        }
    }

    fn focus_scope(&self) -> Id {
        self.overlays
            .iter()
            .rev()
            .find(|o| matches!(o.kind, OverlayKind::Dialog | OverlayKind::Popover))
            .map_or(self.root, |o| o.root)
    }

    fn focus_step(&mut self, forward: bool) {
        self.update();
        let list = self.focusables(self.focus_scope());
        if list.is_empty() {
            return;
        }
        let pos = self.ix.focus.and_then(|f| list.iter().position(|x| *x == f));
        let next = match (pos, forward) {
            (None, true) => 0,
            (None, false) => list.len() - 1,
            (Some(i), true) => (i + 1) % list.len(),
            (Some(i), false) => (i + list.len() - 1) % list.len(),
        };
        self.set_focus(Some(list[next]), true);
    }

    pub fn set_modifiers(&mut self, mods: Modifiers) {
        self.mods = mods;
    }

    pub fn pointer_move(&mut self, x: f32, y: f32) {
        self.update();
        self.pointer = Some((x, y));
        if let Some(p) = self.ix.pressed {
            self.dispatch(p, &Event::PointerMove { x, y });
            return;
        }
        let target = self.hit_interactive(x, y);
        if target != self.ix.hover {
            self.hide_tooltip();
            if let Some(old) = self.ix.hover.take() {
                self.dispatch(old, &Event::PointerLeave);
                self.mark_repaint(old);
            }
            self.ix.hover = target;
            if let Some(new) = target {
                self.dispatch(new, &Event::PointerEnter);
                self.mark_repaint(new);
                if self.tree.get_node_context(new).is_some_and(|n| n.tooltip.is_some()) {
                    self.tooltip_pending = Some((new, Instant::now() + TOOLTIP_DELAY));
                }
            }
        }
        if let Some(h) = target {
            self.dispatch(h, &Event::PointerMove { x, y });
        }
    }

    pub fn pointer_leave(&mut self) {
        self.pointer = None;
        self.hide_tooltip();
        if self.ix.pressed.is_none() {
            if let Some(old) = self.ix.hover.take() {
                self.dispatch(old, &Event::PointerLeave);
                self.mark_repaint(old);
            }
        }
    }

    pub fn pointer_down(&mut self, x: f32, y: f32, button: PointerButton) {
        self.update();
        self.hide_tooltip();
        // Clic fuera de un popover: lo cierra y se consume.
        if let Some(top) = self.overlays.iter().rev().find(|o| o.kind == OverlayKind::Popover).map(|o| o.root) {
            let inside = self.hit_in(top, x, y).is_some();
            let on_anchor = self
                .overlays
                .iter()
                .find(|o| o.root == top)
                .and_then(|o| o.anchor)
                .and_then(|a| self.tree.get_node_context(a))
                .is_some_and(|n| n.abs.contains(x, y));
            if !inside {
                self.dismiss(top);
                if on_anchor {
                    // El clic en el ancla solo cierra (no vuelve a abrir).
                    return;
                }
                return;
            }
        }
        let target = self.hit_interactive(x, y);
        let focus = target.filter(|t| self.is_focusable(*t));
        self.set_focus(focus, false);
        if let Some(t) = target {
            self.ix.pressed = Some(t);
            self.mark_repaint(t);
            self.dispatch(t, &Event::PointerDown { x, y, button });
        }
    }

    pub fn pointer_up(&mut self, x: f32, y: f32, button: PointerButton) {
        if let Some(p) = self.ix.pressed.take() {
            self.mark_repaint(p);
            self.dispatch(p, &Event::PointerUp { x, y, button });
        }
        self.update();
        self.pointer_move(x, y);
    }

    pub fn scroll(&mut self, dx: f32, dy: f32) {
        self.update();
        self.hide_tooltip();
        let Some((x, y)) = self.pointer else { return };
        let mut cur = self.hit(x, y);
        while let Some(id) = cur {
            if self.dispatch(id, &Event::Scroll { x, y, dx, dy }) {
                break;
            }
            cur = self.tree.parent(id);
        }
        self.update();
        // El contenido se movió bajo el puntero: recalcular hover.
        self.pointer_move(x, y);
    }

    pub fn key(&mut self, ev: KeyEvent) {
        self.update();
        self.hide_tooltip();
        self.mods = ev.mods;
        if ev.key == Key::Tab && !ev.mods.ctrl && !ev.mods.alt {
            self.focus_step(!ev.mods.shift);
            return;
        }
        let handled = match self.ix.focus {
            Some(f) => {
                if !self.ix.focus_visible && matches!(ev.key, Key::Up | Key::Down | Key::Left | Key::Right) {
                    self.ix.focus_visible = true;
                    self.mark_repaint(f);
                }
                self.dispatch(f, &Event::Key(ev.clone()))
            }
            None => false,
        };
        if !handled && ev.key == Key::Escape {
            if let Some(top) = self
                .overlays
                .iter()
                .rev()
                .find(|o| matches!(o.kind, OverlayKind::Popover | OverlayKind::Dialog))
                .map(|o| o.root)
            {
                self.dismiss(top);
            }
        }
    }

    // -----------------------------------------------------------------------------------------
    // QA
    // -----------------------------------------------------------------------------------------

    /// Busca elementos cortados o desbordados (para las capturas automáticas en 640×480).
    pub fn overflow_report(&mut self) -> Vec<String> {
        self.update();
        let (vw, vh) = self.logical_size();
        let mut out = Vec::new();
        let mut stack: Vec<(Id, Option<Rect>)> = vec![(self.root, None)];
        stack.extend(self.overlays.iter().map(|o| (o.root, None)));
        while let Some((id, parent)) = stack.pop() {
            let children = self.children(id);
            let Some(node) = self.tree.get_node_context_mut(id) else { continue };
            if !node.visible || node.abs.is_empty() {
                continue;
            }
            let r = node.abs;
            let name = node.widget.name();
            let clipped = node.clip.is_some_and(|c| !c.intersects(&r) || c.intersect(&r) != Some(r));
            if !clipped {
                if r.right() > vw + 0.5 || r.bottom() > vh + 0.5 || r.x < -0.5 || r.y < -0.5 {
                    out.push(format!("{name} en {r:?} se sale de la ventana {vw}×{vh}"));
                }
                if let Some(p) = parent {
                    if r.x < p.x - 0.5 || r.y < p.y - 0.5 || r.right() > p.right() + 0.5 || r.bottom() > p.bottom() + 0.5
                    {
                        out.push(format!("{name} en {r:?} se sale de su contenedor {p:?}"));
                    }
                }
                if node.widget.overflows(&mut self.res.text, r) {
                    out.push(format!("{name} en {r:?}: el contenido no entra"));
                }
            }
            let clips = node.widget.clips();
            for c in children {
                stack.push((c, if clips { None } else { Some(r) }));
            }
        }
        out
    }
}
