//! The Sakura palette - colours, fonts, opacities and the shape of the stock
//! widgets. Ported from NucleusTool; this app wears only this theme.

use super::color::{Color, hex};
use super::fonts::FontSpec;

/// A primary-button background: a plain colour or a two-stop gradient.
#[derive(Clone, Copy, Debug)]
pub enum Fill {
    Solid(Color),
    /// Top to bottom.
    Vertical(Color, Color),
    /// Left to right.
    Horizontal(Color, Color),
}

impl Fill {
    pub fn base(&self) -> Color {
        match *self {
            Fill::Solid(c) | Fill::Vertical(c, _) | Fill::Horizontal(c, _) => c,
        }
    }

    /// The fill as a brush spanning `r`, as a Qt stylesheet gradient would.
    pub fn brush(&self, r: kurbo::Rect) -> super::canvas::Brush {
        use super::canvas::{linear_gradient, pt};
        match *self {
            Fill::Solid(c) => c.into(),
            Fill::Vertical(a, b) => {
                linear_gradient(pt(r.x0, r.y0), pt(r.x0, r.y1), &[(0.0, a), (1.0, b)])
            }
            Fill::Horizontal(a, b) => {
                linear_gradient(pt(r.x0, r.y0), pt(r.x1, r.y0), &[(0.0, a), (1.0, b)])
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct Palette {
    pub color_outline: Color,
    pub color_text: Color,
    pub color_text_muted: Color,
    pub color_tint: Color,
    pub color_tint_deep: Color,
    pub color_quiet: Color,
    pub color_surface: Color,
    pub color_primary: Color,
    pub color_primary_hover: Color,
    pub color_primary_pressed: Color,
    pub color_on_primary: Color,
    pub color_accent: Color,
    pub color_highlight: Color,
    pub color_canvas: Color,
    pub color_disabled_fill: Color,
    pub color_disabled_text: Color,
    pub color_disabled_outline: Color,
    pub color_success: Color,
    pub color_error: Color,
    pub color_warning: Color,
    pub color_action: Color,

    pub brush_primary: Fill,
    pub brush_primary_hover: Fill,

    pub alpha_panel: i32,
    pub alpha_tools: i32,
    pub alpha_section: i32,
    pub alpha_shadow: i32,

    pub radius_panel: f32,
    pub radius_section: f32,
    pub outline_width: f32,
    pub section_line: f32,

    pub radius_control: f32,
    pub radius_input: f32,
    pub radius_pill: f32,
    pub radius_scroll: f32,
    pub border_control: f32,
    pub border_raised: f32,
    pub press_shift: f32,
    pub button_bold: bool,

    pub font_family: &'static str,
    pub font_family_mono: &'static str,

    pub font_title: FontSpec,
    pub font_heading: FontSpec,
    pub font_label: FontSpec,
    pub font_button: FontSpec,
    pub font_body: FontSpec,
    pub font_mono: FontSpec,
    pub font_card_title: FontSpec,
    pub font_card_desc: FontSpec,
    pub font_tile: FontSpec,
    pub font_clock: FontSpec,
    pub font_day: FontSpec,
    pub font_bubble: FontSpec,
}

impl Palette {
    pub fn color_header(&self) -> Color {
        self.color_accent
    }

    pub fn color_pending(&self) -> Color {
        self.color_text_muted
    }
}

const fn f(family: &'static str, pt: f32) -> FontSpec {
    FontSpec {
        family,
        pt,
        bold: false,
        spacing: 0.0,
        caps: false,
    }
}

const fn fb(family: &'static str, pt: f32) -> FontSpec {
    FontSpec {
        family,
        pt,
        bold: true,
        spacing: 0.0,
        caps: false,
    }
}

const fn fs(family: &'static str, pt: f32, bold: bool, spacing: f32, caps: bool) -> FontSpec {
    FontSpec {
        family,
        pt,
        bold,
        spacing,
        caps,
    }
}

pub static SAKURA: Palette = Palette {
    color_outline: hex(0xF1C9D5),
    color_text: hex(0x5B3C4D),
    color_text_muted: hex(0xA0808E),
    color_tint: hex(0xFCE3EA),
    color_tint_deep: hex(0xF8C6D4),
    color_quiet: hex(0xFEF3F6),
    color_surface: hex(0xFFFBFC),
    color_primary: hex(0xEE7093),
    color_primary_hover: hex(0xF48AA8),
    color_primary_pressed: hex(0xDD5C80),
    color_on_primary: hex(0xFFFFFF),
    color_accent: hex(0xE8668B),
    color_highlight: hex(0xC6B3EC),
    color_canvas: hex(0xFDF0F4),
    color_disabled_fill: hex(0xF8EFF2),
    color_disabled_text: hex(0xC9B2BC),
    color_disabled_outline: hex(0xEEDCE2),
    color_success: hex(0x3C9A7B),
    color_error: hex(0xD23F57),
    color_warning: hex(0xCC872C),
    color_action: hex(0x9277D3),
    brush_primary: Fill::Vertical(hex(0xF48AA8), hex(0xEA6A8E)),
    brush_primary_hover: Fill::Vertical(hex(0xF7A3BB), hex(0xEE7A9B)),
    alpha_panel: 238,
    alpha_tools: 215,
    alpha_section: 245,
    alpha_shadow: 60,
    radius_panel: 26.0,
    radius_section: 20.0,
    outline_width: 1.4,
    section_line: 1.2,
    radius_control: 14.0,
    radius_input: 14.0,
    radius_pill: 13.0,
    radius_scroll: 5.0,
    border_control: 1.0,
    border_raised: 1.0,
    press_shift: 0.0,
    button_bold: false,
    font_family: "Segoe UI",
    font_family_mono: "Consolas",
    font_title: f("Segoe UI Semibold", 15.0),
    font_heading: f("Segoe UI Semibold", 16.0),
    font_label: f("Segoe UI Semibold", 10.0),
    font_button: f("Segoe UI Semibold", 10.0),
    font_body: f("Segoe UI", 10.5),
    font_mono: f("Consolas", 10.0),
    font_card_title: f("Segoe UI Semibold", 12.0),
    font_card_desc: f("Segoe UI", 9.5),
    font_tile: f("Segoe UI Semibold", 10.5),
    font_clock: f("Segoe UI Black", 42.0),
    font_day: f("Segoe UI Semibold", 18.0),
    font_bubble: f("Segoe UI Semibold", 10.5),
};
