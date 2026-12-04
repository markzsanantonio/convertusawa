//! The make_ui.py building blocks in egui: the stylesheet's buttons, inputs
//! and dropdowns, and the hand-drawn widgets the skin paints - glyph keys,
//! tick boxes, radios, cards, tiles, the progress bar and the toast.

use std::hash::Hash;

use egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Id, InnerResponse,
    LayerId, Layout, Margin, Order, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui,
    UiBuilder, Vec2, pos2, vec2,
};

use super::paint::{self, local};
use super::text;
use crate::theme::canvas::{Canvas, Path};
use crate::theme::color::Color;
use crate::theme::fonts::FontSpec;
use crate::theme::palettes::Fill;
use crate::theme::skins::{
    PANEL_INSET, PANEL_SHADOW, PANEL_TITLE_HEIGHT, PanelKind, PanelStyle, skin,
};
use crate::theme::tokens::{ICON_STEP_DONE, Icon, tk};

/// Hand-drawn widgets when disabled (HoverButton._painter).
pub const DISABLED_OPACITY: f32 = 0.45;

fn c32(c: Color) -> Color32 {
    c.to_egui()
}

/// The stylesheet's share that egui draws itself: text colour, selection,
/// tooltips, popups and scrollbars, and the body font.
pub fn apply_style(ctx: &egui::Context) {
    let t = tk();
    ctx.all_styles_mut(|s| {
        let v = &mut s.visuals;
        v.dark_mode = t.color_text.r < 128;
        v.override_text_color = Some(c32(t.color_text));
        v.weak_text_color = Some(c32(t.color_text_muted));
        v.hyperlink_color = c32(t.color_accent);
        v.selection.bg_fill = c32(t.color_primary);
        v.selection.stroke = Stroke::new(1.0, c32(t.color_on_primary));
        v.extreme_bg_color = Color32::TRANSPARENT;
        v.text_edit_bg_color = Some(Color32::TRANSPARENT);
        v.panel_fill = Color32::TRANSPARENT;
        v.window_fill = c32(t.color_surface);
        v.window_stroke = Stroke::new(t.border_control.max(1.0), c32(t.color_outline));
        v.window_corner_radius = CornerRadius::ZERO;
        v.menu_corner_radius = CornerRadius::ZERO;
        v.window_shadow = egui::Shadow::NONE;
        v.popup_shadow = egui::Shadow::NONE;
        v.text_cursor.stroke = Stroke::new(1.5, c32(t.color_text));

        let scroll = CornerRadius::same(t.radius_scroll.round().clamp(0.0, 255.0) as u8);
        for (w, fill) in [
            (&mut v.widgets.inactive, t.color_tint),
            (&mut v.widgets.hovered, t.color_primary),
            (&mut v.widgets.active, t.color_primary),
        ] {
            w.bg_fill = c32(fill);
            w.weak_bg_fill = c32(fill);
            w.corner_radius = scroll;
            w.fg_stroke.color = c32(t.color_text);
        }

        s.spacing.scroll = egui::style::ScrollStyle {
            bar_width: 8.0,
            bar_inner_margin: 2.0,
            bar_outer_margin: 2.0,
            handle_min_length: 30.0,
            ..egui::style::ScrollStyle::solid()
        };
        s.spacing.menu_margin = Margin::symmetric(8, 4);
        s.spacing.item_spacing = vec2(12.0, 12.0);
        s.interaction.tooltip_delay = 0.5;
        s.interaction.selectable_labels = false;

        let body = text::font_id(&t.font_body);
        for style in [
            egui::TextStyle::Body,
            egui::TextStyle::Button,
            egui::TextStyle::Small,
        ] {
            s.text_styles.insert(style, body.clone());
        }
        s.text_styles
            .insert(egui::TextStyle::Monospace, text::font_id(&t.font_mono));
    });
}

// --- stylesheet buttons -----------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum ButtonKind {
    Primary,
    Ghost,
    Pill { checked: bool },
}

/// A QSS box: outline colour behind, the fill inset by the border widths,
/// the bottom one thicker for the sticker edge.
fn paint_box(
    c: &mut Canvas,
    r: kurbo::Rect,
    fill: Fill,
    border: Color,
    width: f64,
    bottom: f64,
    radius: f64,
) {
    if width > 0.0 || bottom > 0.0 {
        let mut outer = Path::new();
        outer.add_rounded_rect(r, radius, radius);
        c.fill_path(&outer, border);
    }
    let inner_r = kurbo::Rect::new(r.x0 + width, r.y0 + width, r.x1 - width, r.y1 - bottom);
    if inner_r.width() > 0.0 && inner_r.height() > 0.0 {
        let rad = (radius - width).max(0.0);
        let mut inner = Path::new();
        inner.add_rounded_rect(inner_r, rad, rad);
        c.fill_path(&inner, fill.brush(inner_r));
    }
}

fn push_button(ui: &mut Ui, label: &str, kind: ButtonKind, min_width: f32) -> Response {
    let t = tk();
    let enabled = ui.is_enabled();
    let pill = matches!(kind, ButtonKind::Pill { .. });
    let font = if pill {
        t.font_body.with_bold(t.button_bold)
    } else {
        t.font_button.with_bold(t.button_bold)
    };
    let (pad_x, pad_y) = if pill { (12.0, 5.0) } else { (18.0, 6.0) };
    let bc = t.border_control;
    let raised = if pill { bc } else { t.border_raised };

    let measure = text::galley(ui.painter(), label, &font, Color32::WHITE, None);
    let size = vec2(
        (measure.size().x + 2.0 * (pad_x + bc))
            .max(min_width)
            .ceil(),
        (measure.size().y + 2.0 * pad_y + bc + raised).ceil(),
    );
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hover = enabled && resp.hovered();
    let down = enabled && resp.is_pointer_button_down_on();

    let (fill, fg, border) = if !enabled {
        (
            Fill::Solid(t.color_disabled_fill),
            t.color_disabled_text,
            t.color_disabled_outline,
        )
    } else {
        match kind {
            ButtonKind::Primary if down => (
                Fill::Solid(t.color_primary_pressed),
                t.color_on_primary,
                t.color_outline,
            ),
            ButtonKind::Primary if hover => {
                (t.brush_primary_hover, t.color_on_primary, t.color_outline)
            }
            ButtonKind::Primary => (t.brush_primary, t.color_on_primary, t.color_outline),
            ButtonKind::Pill { checked: true } => {
                (t.brush_primary, t.color_on_primary, t.color_outline)
            }
            _ if hover || down => (Fill::Solid(t.color_quiet), t.color_text, t.color_outline),
            _ => (Fill::Solid(t.color_surface), t.color_text, t.color_outline),
        }
    };
    // Pressing flattens the sticker edge; a filled button also sinks.
    let pressed = down && !pill;
    let shift = if pressed { t.press_shift } else { 0.0 };
    let bottom = if pressed || pill { bc } else { raised };
    let r = local(0.0, shift, size.x, size.y - shift);
    paint::paint(
        ui.painter(),
        rect,
        (
            "btn",
            kind,
            hover,
            down,
            enabled,
            fill.base(),
            shift.to_bits(),
        ),
        |c| {
            paint_box(
                c,
                r,
                fill,
                border,
                bc as f64,
                bottom as f64,
                t.radius_control_for(pill) as f64,
            )
        },
    );

    let g = text::galley(ui.painter(), label, &font, c32(fg), None);
    let inner = Rect::from_min_max(
        pos2(rect.min.x + bc, rect.min.y + bc + shift),
        pos2(rect.max.x - bc, rect.max.y - bottom),
    );
    let pos = inner.center() - g.size() / 2.0;
    ui.painter().galley(pos, g, c32(fg));
    if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

trait RadiusFor {
    fn radius_control_for(&self, pill: bool) -> f32;
}

impl RadiusFor for crate::theme::palettes::Palette {
    fn radius_control_for(&self, pill: bool) -> f32 {
        if pill {
            self.radius_pill
        } else {
            self.radius_control
        }
    }
}

/// The filled button - the one primary action in a row.
pub fn button(ui: &mut Ui, label: &str) -> Response {
    push_button(ui, label, ButtonKind::Primary, 0.0)
}

pub fn button_w(ui: &mut Ui, label: &str, min_width: f32) -> Response {
    push_button(ui, label, ButtonKind::Primary, min_width)
}

/// Outlined rather than filled - the secondary action beside a `button`.
pub fn ghost_button(ui: &mut Ui, label: &str) -> Response {
    push_button(ui, label, ButtonKind::Ghost, 0.0)
}

pub fn ghost_button_w(ui: &mut Ui, label: &str, min_width: f32) -> Response {
    push_button(ui, label, ButtonKind::Ghost, min_width)
}

/// A device chip.
pub fn pill(ui: &mut Ui, label: &str, checked: bool) -> Response {
    push_button(ui, label, ButtonKind::Pill { checked }, 0.0)
}

// --- inputs -----------------------------------------------------------------

/// Height of a line edit or dropdown: 22 of text, 4 padding each side, borders.
pub fn field_height() -> f32 {
    22.0 + 8.0 + 2.0 * tk().border_control
}

fn field_frame(painter: &egui::Painter, rect: Rect, enabled: bool, focus: bool) -> Shape {
    let t = tk();
    let (fill, border) = if !enabled {
        (t.color_disabled_fill, t.color_disabled_outline)
    } else {
        (
            t.color_surface,
            if focus {
                t.color_accent
            } else {
                t.color_outline
            },
        )
    };
    let _ = painter;
    Shape::Rect(egui::epaint::RectShape::new(
        rect,
        CornerRadius::same(t.radius_input.round().clamp(0.0, 255.0) as u8),
        c32(fill),
        Stroke::new(t.border_control, c32(border)),
        StrokeKind::Inside,
    ))
}

/// A one-line text box. `width` of None takes the row's width.
pub fn input(ui: &mut Ui, value: &mut String, placeholder: &str, width: Option<f32>) -> Response {
    let t = tk();
    let enabled = ui.is_enabled();
    let slot = ui.painter().add(Shape::Noop);
    let w = width.unwrap_or_else(|| ui.available_width());
    let bc = t.border_control;
    let font = text::font_id(&t.font_body);
    // A custom frame makes egui ignore `.margin()`, so the padding lives on the frame.
    let edit = egui::TextEdit::singleline(value)
        .frame(
            egui::Frame::NONE.inner_margin(Margin::symmetric((10.0 + bc) as i8, (4.0 + bc) as i8)),
        )
        .font(font.clone())
        .text_color(c32(if enabled {
            t.color_text
        } else {
            t.color_disabled_text
        }))
        .hint_text(
            egui::RichText::new(placeholder)
                .font(font)
                .color(c32(t.color_text_muted)),
        )
        .align(Align2::LEFT_CENTER)
        .min_size(vec2(w, field_height()))
        .desired_width(w);
    let resp = ui.add(edit);
    let frame = field_frame(ui.painter(), resp.rect, enabled, resp.has_focus());
    ui.painter().set(slot, frame);
    resp
}

/// A read-only list with a painted chevron. `show` returns the value the
/// user picked this frame - never one set from code.
#[derive(Clone, Debug, Default)]
pub struct Dropdown {
    pub values: Vec<String>,
    pub index: Option<usize>,
    pub enabled: bool,
}

impl Dropdown {
    pub fn new(values: Vec<String>) -> Self {
        let index = if values.is_empty() { None } else { Some(0) };
        Dropdown {
            values,
            index,
            enabled: true,
        }
    }

    /// `enabled` of None leaves the current state as it is.
    pub fn set_values(&mut self, values: Vec<String>, enabled: Option<bool>) {
        self.index = if values.is_empty() { None } else { Some(0) };
        self.values = values;
        if let Some(e) = enabled {
            self.enabled = e;
        }
    }

    pub fn get(&self) -> String {
        self.index
            .and_then(|i| self.values.get(i))
            .cloned()
            .unwrap_or_default()
    }

    pub fn set(&mut self, value: &str) {
        if let Some(i) = self.values.iter().position(|v| v == value) {
            self.index = Some(i);
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        id_salt: impl Hash + std::fmt::Debug,
        width: Option<f32>,
    ) -> Option<String> {
        let t = tk();
        let w = width.unwrap_or_else(|| ui.available_width());
        let mut picked = None;
        ui.add_enabled_ui(self.enabled, |ui| {
            let enabled = ui.is_enabled();
            let (rect, _) = ui.allocate_exact_size(vec2(w, field_height()), Sense::hover());
            let resp = ui.interact(
                rect,
                ui.scope_id().with(&id_salt).with("dropdown"),
                Sense::click(),
            );
            let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
            ui.painter()
                .add(field_frame(ui.painter(), rect, enabled, open));
            let fg = if enabled {
                t.color_text
            } else {
                t.color_disabled_text
            };
            let text_rect = Rect::from_min_max(
                rect.min + vec2(10.0 + t.border_control, 0.0),
                rect.max - vec2(30.0, 0.0),
            );
            let g = text::galley(ui.painter(), &self.get(), &t.font_body, c32(fg), None);
            ui.painter().with_clip_rect(text_rect).galley(
                pos2(text_rect.min.x, rect.center().y - g.size().y / 2.0),
                g,
                c32(fg),
            );
            let chevron = Rect::from_min_size(
                pos2(rect.max.x - 30.0, rect.min.y),
                vec2(30.0, rect.height()),
            );
            let op = if enabled { 1.0 } else { DISABLED_OPACITY };
            paint::paint_with(ui.painter(), chevron, ("chevron", enabled), op, |c| {
                skin().paint_chevron(c, 12.0, chevron.height() as f64 / 2.0)
            });
            let resp = if enabled {
                resp.on_hover_cursor(CursorIcon::PointingHand)
            } else {
                resp
            };

            let frame = egui::Frame::new()
                .fill(c32(t.color_surface))
                .stroke(Stroke::new(t.border_control.max(1.0), c32(t.color_outline)))
                .inner_margin(Margin::same(4));
            egui::Popup::menu(&resp)
                .width(w)
                .frame(frame)
                .gap(2.0)
                .show(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let row_w = w - 8.0 - 2.0 * t.border_control.max(1.0);
                    for (i, v) in self.values.iter().enumerate() {
                        let (r, row) = ui.allocate_exact_size(vec2(row_w, 26.0), Sense::click());
                        if row.hovered() {
                            ui.painter().rect_filled(r, 0.0, c32(t.color_tint));
                        }
                        let g =
                            text::galley(ui.painter(), v, &t.font_body, c32(t.color_text), None);
                        ui.painter().galley(
                            pos2(r.min.x + 6.0, r.center().y - g.size().y / 2.0),
                            g,
                            c32(t.color_text),
                        );
                        if row.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            self.index = Some(i);
                            picked = Some(v.clone());
                            ui.close();
                        }
                    }
                });
        });
        picked
    }
}

// --- hand-drawn buttons -----------------------------------------------------

/// A small key carrying one painted icon. Every one carries a tooltip.
pub fn glyph_button(ui: &mut Ui, icon: Icon, tooltip: &str) -> Response {
    glyph_button_sized(ui, icon, tooltip, 38.0)
}

pub fn glyph_button_sized(ui: &mut Ui, icon: Icon, tooltip: &str, size: f32) -> Response {
    let enabled = ui.is_enabled();
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let hover = enabled && resp.hovered();
    let down = enabled && resp.is_pointer_button_down_on();
    let op = if enabled { 1.0 } else { DISABLED_OPACITY };
    paint::paint_with(
        ui.painter(),
        rect,
        ("glyph-btn", icon, hover, down, enabled),
        op,
        |c| skin().paint_glyph_button(c, local(0.0, 0.0, size, size), icon, hover, down, enabled),
    );
    let resp = resp.on_hover_text(tooltip).on_disabled_hover_text(tooltip);
    if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

fn check_like(
    ui: &mut Ui,
    label: &str,
    on: bool,
    boxed: f32,
    x: f32,
    paint_mark: impl Fn(&mut Canvas, kurbo::Rect, bool, bool),
) -> (Response, bool, bool) {
    let t = tk();
    let enabled = ui.is_enabled();
    let g = text::galley(ui.painter(), label, &t.font_body, c32(t.color_text), None);
    let gap = 10.0;
    let size = vec2(
        boxed + gap + g.size().x + 6.0 + x,
        (boxed + 6.0).max(g.size().y + 6.0),
    )
    .ceil();
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hover = enabled && resp.hovered();
    let op = if enabled { 1.0 } else { DISABLED_OPACITY };
    let top = (size.y - boxed) / 2.0;
    let mark = Rect::from_min_size(rect.min, vec2(x + boxed + 2.0, size.y));
    paint::paint_with(
        ui.painter(),
        mark,
        ("check-like", boxed as u32, on, hover, enabled),
        op,
        |c| paint_mark(c, local(x, top, boxed, boxed), hover, enabled),
    );
    let color = if enabled {
        c32(t.color_text)
    } else {
        c32(t.color_text).gamma_multiply(DISABLED_OPACITY)
    };
    ui.painter().galley(
        pos2(
            rect.min.x + x + boxed + gap,
            rect.center().y - g.size().y / 2.0,
        ),
        g,
        color,
    );
    let resp = if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    };
    (resp, hover, enabled)
}

/// A tick box with its text beside it. Flips `checked` on click.
pub fn checkbox(ui: &mut Ui, checked: &mut bool, label: &str) -> Response {
    let on = *checked;
    let (mut resp, _, _) = check_like(ui, label, on, 20.0, 2.0, |c, bx, hover, enabled| {
        skin().paint_checkbox(c, bx, on, hover, enabled)
    });
    if resp.clicked() {
        *checked = !*checked;
        resp.mark_changed();
    }
    resp
}

/// A radio button with its text beside it - one choice of several.
pub fn radio_option(ui: &mut Ui, selected: bool, label: &str) -> Response {
    let (resp, _, _) = check_like(ui, label, selected, 24.0, 1.0, |c, r, hover, _| {
        skin().paint_radio(c, r, selected, hover)
    });
    resp
}

/// A bare radio dot, 26 x 26.
pub fn radio_dot(ui: &mut Ui, selected: bool) -> Response {
    let enabled = ui.is_enabled();
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
    let hover = enabled && resp.hovered();
    let op = if enabled { 1.0 } else { DISABLED_OPACITY };
    paint::paint_with(
        ui.painter(),
        rect,
        ("radio-dot", selected, hover),
        op,
        |c| skin().paint_radio(c, local(0.0, 0.0, 26.0, 26.0), selected, hover),
    );
    if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

// --- panels -----------------------------------------------------------------

/// A card, drawn by the skin - every screen is one, and so are the sections
/// inside them. Children go in a padded column clear of the outline, the
/// shadow and the painted title.
#[derive(Clone, Debug)]
pub struct Panel {
    pub kind: PanelKind,
    pub fill: Color,
    pub alpha: i32,
    pub radius: f32,
    pub title: Option<String>,
    pub title_font: FontSpec,
    pub padding: f32,
    pub band: f32,
    pub line: f32,
    /// Take all the height on offer rather than the content's.
    pub fill_height: bool,
    /// Paint nothing (an unframed list).
    pub hidden: bool,
    /// Margins set outright rather than from `padding`.
    pub body: Option<[f32; 4]>,
}

impl Default for Panel {
    fn default() -> Self {
        let t = tk();
        Panel {
            kind: PanelKind::Panel,
            fill: t.color_surface,
            alpha: t.alpha_panel,
            radius: t.radius_panel,
            title: None,
            title_font: t.font_heading,
            padding: 22.0,
            band: 0.0,
            line: t.outline_width,
            fill_height: false,
            hidden: false,
            body: None,
        }
    }
}

impl Panel {
    pub fn new() -> Self {
        Self::default()
    }

    /// A smaller card inside a screen - a group of related controls.
    pub fn section(title: Option<&str>) -> Self {
        let t = tk();
        Panel {
            kind: PanelKind::Section,
            alpha: t.alpha_section,
            radius: t.radius_section,
            title: title.map(str::to_owned),
            title_font: t.font_card_title,
            padding: 16.0,
            line: t.section_line,
            ..Self::default()
        }
    }

    /// The card round a tick list.
    pub fn list(title: Option<&str>, framed: bool) -> Self {
        let t = tk();
        if !framed {
            return Panel {
                alpha: 0,
                padding: 0.0,
                line: 0.0,
                hidden: true,
                ..Self::default()
            };
        }
        Panel {
            kind: PanelKind::List,
            fill: t.color_quiet,
            alpha: t.alpha_section,
            radius: t.radius_section,
            title: title.map(str::to_owned),
            title_font: t.font_card_title,
            padding: 12.0,
            line: t.section_line,
            ..Self::default()
        }
    }

    pub fn title(mut self, title: &str) -> Self {
        self.title = Some(title.to_owned());
        self
    }

    pub fn fill_height(mut self, on: bool) -> Self {
        self.fill_height = on;
        self
    }

    pub fn band(mut self, band: f32) -> Self {
        self.band = band;
        self
    }

    /// Replaces the padding-derived margins, as `body.setContentsMargins`
    /// does in make_ui (the home cards).
    pub fn body(mut self, margins: [f32; 4]) -> Self {
        self.body = Some(margins);
        self
    }

    fn style(&self) -> PanelStyle {
        PanelStyle {
            kind: self.kind,
            fill: self.fill.alpha(self.alpha),
            radius: self.radius as f64,
            title: self.title.clone(),
            title_font: self.title_font,
            band: self.band as f64,
            line: self.line,
            padding: self.body.map_or(self.padding, |b| b[0]) as f64,
        }
    }

    /// (left, top, right, bottom) between the card's edge and its children.
    pub fn margins(&self) -> [f32; 4] {
        if self.hidden {
            return [0.0; 4];
        }
        if let Some(body) = self.body {
            return body;
        }
        let top = self.padding
            + if self.title.is_some() {
                PANEL_TITLE_HEIGHT as f32
            } else {
                0.0
            };
        [
            self.padding,
            top,
            self.padding,
            self.padding + PANEL_SHADOW as f32,
        ]
    }

    pub fn show<R>(self, ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        self.show_extra(ui, (), |_, _| {}, add)
    }

    /// `show`, with `extra` painting on top of the card (the banner's clock
    /// and stars) - `extra_key` must capture what it draws.
    pub fn show_extra<R>(
        self,
        ui: &mut Ui,
        extra_key: impl Hash,
        extra: impl FnOnce(&mut Canvas, kurbo::Rect),
        add: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        let slot = ui.painter().add(Shape::Noop);
        let avail = ui.available_rect_before_wrap();
        let [l, t, r, b] = self.margins();
        let inner_max = Rect::from_min_max(avail.min + vec2(l, t), avail.max - vec2(r, b));
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(inner_max)
                .layout(Layout::top_down(Align::Min)),
        );
        child.spacing_mut().item_spacing.y = 12.0;
        let inner = add(&mut child);
        let content = child.min_rect();
        let bottom = if self.fill_height {
            avail.max.y
        } else {
            content.max.y + b
        };
        let outer = Rect::from_min_max(
            avail.min,
            pos2(avail.max.x, bottom.max(avail.min.y + t + b)),
        );
        let response = ui.allocate_rect(outer, Sense::hover());

        if !self.hidden {
            let style = self.style();
            let inset = PANEL_INSET as f32;
            let pr = local(
                inset,
                inset,
                outer.width() - 2.0 * inset,
                outer.height() - 2.0 * inset - PANEL_SHADOW as f32,
            );
            let key = (
                "panel",
                self.kind,
                style.fill,
                self.radius.to_bits(),
                &self.title,
                self.title_font.hash_key(),
                self.band.to_bits(),
                self.line.to_bits(),
                style.padding.to_bits(),
                extra_key,
            );
            if let Some(shape) = paint::shape(ui.ctx(), outer, key, 1.0, |c| {
                skin().paint_panel(c, &style, pr);
                extra(c, pr);
            }) {
                ui.painter().set(slot, shape);
            }
        }
        InnerResponse::new(inner, response)
    }
}

/// A titled card holding a scrolling column of rows - the tick lists. Takes
/// all the height on offer.
pub fn scroll_list<R>(
    ui: &mut Ui,
    id_salt: impl Hash + std::fmt::Debug,
    title: Option<&str>,
    framed: bool,
    rows: impl FnOnce(&mut Ui) -> R,
) -> R {
    Panel::list(title, framed)
        .fill_height(true)
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt(id_salt)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Frame::new()
                        .inner_margin(Margin {
                            left: 6,
                            right: 6,
                            top: 2,
                            bottom: 2,
                        })
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = if framed { 8.0 } else { 14.0 };
                            ui.set_width(ui.available_width());
                            rows(ui)
                        })
                        .inner
                })
                .inner
        })
        .inner
}

// --- tiles ------------------------------------------------------------------

pub const TILE_WIDTH: f32 = 120.0;
pub const TILE_HEIGHT: f32 = 150.0;
pub const TILE_SIZE: f32 = 86.0;
pub const TILE_LIFT: f32 = 6.0;

/// A tool on the home screen: the skin's key for it with its name
/// underneath. Hops up under the pointer; the description is its tooltip.
pub fn tool_tile(ui: &mut Ui, icon: Icon, title: &str, description: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(TILE_WIDTH, TILE_HEIGHT), Sense::click());
    let hover = resp.hovered();
    let lift = ui.ctx().animate_bool_with_time_and_easing(
        resp.id.with("lift"),
        hover,
        0.22,
        egui::emath::easing::back_out,
    );
    let lift_key = (lift * 1000.0).round() as i32;
    let base = local((TILE_WIDTH - TILE_SIZE) / 2.0, 12.0, TILE_SIZE, TILE_SIZE);
    paint::paint(
        ui.painter(),
        rect,
        ("tile", icon, title, hover, lift_key),
        |c| {
            skin().paint_tile(
                c,
                base,
                (lift * TILE_LIFT) as f64,
                hover,
                icon,
                title,
                TILE_WIDTH as f64,
                TILE_HEIGHT as f64,
            )
        },
    );
    resp.on_hover_text(description)
        .on_hover_cursor(CursorIcon::PointingHand)
}

// --- progress ---------------------------------------------------------------

pub const PROGRESS_HEIGHT: f32 = 12.0;

/// A status line over a rounded bar. `fraction` None is "working, amount
/// unknown": a short segment sweeps along the track.
pub fn progress_bar(ui: &mut Ui, fraction: Option<f32>, status: &str) {
    let t = tk();
    let width = ui.available_width();

    if !status.is_empty() {
        let (rect, _) = ui.allocate_exact_size(vec2(width, 22.0), Sense::hover());
        let percent = fraction
            .map(|f| format!("{:.0}%", f * 100.0))
            .unwrap_or_default();
        text_in(
            ui.painter(),
            rect,
            status,
            &t.font_label,
            t.color_text_muted,
            Align2::LEFT_CENTER,
        );
        text_in(
            ui.painter(),
            rect,
            &percent,
            &t.font_label,
            t.color_text_muted,
            Align2::RIGHT_CENTER,
        );
    }

    let (track, _) = ui.allocate_exact_size(vec2(width, PROGRESS_HEIGHT), Sense::hover());
    let radius = PROGRESS_HEIGHT / 2.0;
    let p = ui.painter();
    p.rect(
        track,
        radius,
        c32(t.color_tint),
        Stroke::new(1.0, c32(t.color_outline)),
        StrokeKind::Inside,
    );

    let (start, end) = match fraction {
        Some(f) => (0.0, f.clamp(0.0, 1.0)),
        None => {
            ui.ctx().request_repaint();
            let phase = (ui.input(|i| i.time) * 0.6).fract() as f32;
            (phase * 1.25 - 0.25, phase * 1.25)
        }
    };
    let (start, end) = (start.max(0.0), end.min(1.0));

    if end > start {
        let x0 = track.min.x + track.width() * start;
        let x1 = (track.min.x + track.width() * end).max(x0 + PROGRESS_HEIGHT);
        let fill = Rect::from_min_max(
            pos2(x0, track.min.y),
            pos2(x1.min(track.max.x), track.max.y),
        );
        p.rect_filled(fill, radius, c32(t.color_primary));
    }
}

// --- toast ------------------------------------------------------------------

/// A note that pops up over a screen, says one thing - "Settings saved" -
/// and fades away on its own. Clicks pass straight through it.
#[derive(Clone, Debug, Default)]
pub struct Toast {
    text: String,
    tone: Color,
    mark: char,
    /// The y the note's bottom edge sits on; None for near the parent's bottom.
    anchor_top: Option<f32>,
    /// When the current animation began, and the level it began from.
    started: f64,
    from: f32,
    shown: bool,
}

impl Toast {
    const HEIGHT: f32 = 56.0;
    const MARGIN: f32 = 14.0;
    const RISE: f32 = 14.0;
    const PADDING: f32 = 24.0;
    const MARK_SIZE_PX: f32 = 18.0 * 96.0 / 72.0;
    const MARK_GAP: f32 = 12.0;
    const SHOW: f64 = 2.6;
    const IN: f64 = 0.32;
    const OUT: f64 = 0.26;

    /// Pops the note up, centred across the parent and just above
    /// `anchor_top` - the top of the button that caused it. `tone` is a
    /// colour token, `mark` one of the ICON_STEP_* glyphs.
    pub fn show_message(
        &mut self,
        ctx: &egui::Context,
        text: &str,
        tone: Color,
        mark: Option<char>,
        anchor_top: Option<f32>,
    ) {
        let now = ctx.input(|i| i.time);
        let level = if self.shown { self.level(now) } else { 0.0 };
        self.text = text.to_owned();
        self.tone = tone;
        self.mark = mark.unwrap_or(ICON_STEP_DONE);
        self.anchor_top = anchor_top;
        self.from = level;
        self.started = now;
        self.shown = true;
        ctx.request_repaint();
    }

    fn level(&self, now: f64) -> f32 {
        let dt = now - self.started;
        if dt < Self::IN {
            let p = (dt / Self::IN) as f32;
            self.from + (1.0 - self.from) * egui::emath::easing::back_out(p)
        } else if dt < Self::SHOW {
            1.0
        } else {
            let p = (((dt - Self::SHOW) / Self::OUT) as f32).min(1.0);
            1.0 - egui::emath::easing::cubic_in(p)
        }
    }

    /// Draws the note, if one is up, over `parent`.
    pub fn paint(&mut self, ctx: &egui::Context, parent: Rect) {
        if !self.shown {
            return;
        }
        let now = ctx.input(|i| i.time);
        if now - self.started >= Self::SHOW + Self::OUT {
            self.shown = false;
            return;
        }
        ctx.request_repaint();
        let level = self.level(now);
        let alpha = level.clamp(0.0, 1.0);
        let t = tk();

        let painter = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("toast")));
        let text_g = text::galley(
            &painter,
            &self.text,
            &t.font_card_title,
            c32(t.color_text).gamma_multiply(alpha),
            None,
        );
        let mark_font = FontId::new(Self::MARK_SIZE_PX, FontFamily::Name("segmdl2.ttf".into()));
        let mark_g = painter.layout_no_wrap(
            self.mark.to_string(),
            mark_font,
            c32(self.tone).gamma_multiply(alpha),
        );

        let width = 2.0 * (Self::MARGIN + Self::PADDING)
            + mark_g.size().x
            + Self::MARK_GAP
            + text_g.size().x;
        let height = Self::HEIGHT + 2.0 * Self::MARGIN + Self::RISE;
        let bottom = self
            .anchor_top
            .map(|a| a - 4.0)
            .unwrap_or(parent.max.y - 24.0);
        let x = (parent.min.x + (parent.width() - width) / 2.0).floor();
        let y = (bottom - height + Self::MARGIN).floor();
        let shift = (1.0 - level) * Self::RISE;

        let outer = Rect::from_min_size(pos2(x, y + shift), vec2(width.ceil(), height));
        let fw = width - 2.0 * Self::MARGIN;
        let tone = self.tone;
        if let Some(shape) = paint::tinted(
            ctx,
            outer,
            ("toast", tone),
            1.0,
            Color32::from_white_alpha((alpha * 255.0) as u8),
            |c| skin().paint_toast(c, local(Self::MARGIN, Self::MARGIN, fw, Self::HEIGHT), tone),
        ) {
            painter.add(shape);
        }
        let frame = Rect::from_min_size(
            outer.min + vec2(Self::MARGIN, Self::MARGIN),
            vec2(fw, Self::HEIGHT),
        );
        let mark_x = frame.min.x + Self::PADDING;
        painter.galley(
            pos2(mark_x, frame.center().y - mark_g.size().y / 2.0),
            mark_g.clone(),
            Color32::WHITE,
        );
        let text_x = mark_x + mark_g.size().x + Self::MARK_GAP;
        painter.galley(
            pos2(text_x, frame.center().y - text_g.size().y / 2.0),
            text_g,
            Color32::WHITE,
        );
    }
}

/// Text in a font token, laid out left and vertically centred in `rect`.
pub fn text_in(
    painter: &egui::Painter,
    rect: Rect,
    label: &str,
    spec: &FontSpec,
    color: Color,
    align: Align2,
) {
    let g = text::galley(painter, label, spec, c32(color), None);
    let pos = align.align_size_within_rect(g.size(), rect).min;
    painter.galley(pos, g, c32(color));
}
