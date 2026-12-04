//! The paint code for the theme. The Sakura skin draws every hand-made
//! surface - window, panels, tiles, glyphs, controls - behind the `Skin`
//! trait; widgets call `skin()`.
//!
//! Every paint function draws into a `Canvas` in the widget's own local
//! coordinates (origin at its top-left), exactly as the Qt paintEvents did.

pub mod sakura;

use chrono::{DateTime, Local};

use super::canvas::{Canvas, Rect};
use super::color::Color;
use super::fonts::FontSpec;
use super::tokens::Icon;

/// Which caption button a title-bar button is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WindowButton {
    Min,
    Max,
    Close,
}

/// What a card is: a whole screen, a group inside one, or a framed list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PanelKind {
    Panel,
    Section,
    List,
}

/// What the skin needs to know about a card (make_ui.Panel's attributes).
#[derive(Clone, Debug)]
pub struct PanelStyle {
    pub kind: PanelKind,
    /// The fill, its alpha already applied (Python: `qcolor(fill, alpha)`).
    pub fill: Color,
    pub radius: f64,
    pub title: Option<String>,
    pub title_font: FontSpec,
    /// Height of the band along the bottom (the home banner's), 0 for none.
    pub band: f64,
    pub line: f32,
    /// The body's padding (`panel.body.contentsMargins().left()`); the title
    /// lines up with it.
    pub padding: f64,
}

/// The padding make_ui gives each kind of card when none is passed.
pub fn default_padding(kind: PanelKind) -> f64 {
    match kind {
        PanelKind::Panel => 22.0,
        PanelKind::Section => 16.0,
        PanelKind::List => 12.0,
    }
}

/// Panel layout constants from make_ui.py.
pub const PANEL_SHADOW: f64 = 5.0;
pub const PANEL_INSET: f64 = 2.0;
pub const PANEL_TITLE_HEIGHT: f64 = 40.0;

pub trait Skin: Sync {
    /// (left, top, right, bottom) between the body's edge and the content.
    fn content_margins(&self) -> [f64; 4];
    /// Optional banner art file names, looked up in `art\` beside the exe.
    fn banner_art(&self) -> &'static [&'static str];
    fn banner_text_width(&self) -> f64;
    fn logo_size(&self) -> (f64, f64);

    /// Paints the window body once per size. The body is the whole window -
    /// Windows rounds its corners and draws its shadow and border.
    fn paint_backdrop(&self, c: &mut Canvas, body: Rect);
    fn paint_window_button(&self, c: &mut Canvas, kind: WindowButton, hover: bool, r: Rect);
    fn paint_logo(&self, c: &mut Canvas, r: Rect);
    fn paint_glyph_button(
        &self,
        c: &mut Canvas,
        r: Rect,
        icon: Icon,
        hover: bool,
        down: bool,
        enabled: bool,
    );
    fn paint_checkbox(&self, c: &mut Canvas, bx: Rect, checked: bool, hover: bool, enabled: bool);
    fn paint_radio(&self, c: &mut Canvas, r: Rect, checked: bool, hover: bool);
    fn paint_chevron(&self, c: &mut Canvas, cx: f64, cy: f64);
    fn paint_choice_frame(&self, c: &mut Canvas, r: Rect, checked: bool, hover: bool);
    fn paint_toast(&self, c: &mut Canvas, r: Rect, tone: Color);
    fn paint_panel(&self, c: &mut Canvas, panel: &PanelStyle, r: Rect);
    #[allow(clippy::too_many_arguments)]
    fn paint_tile(
        &self,
        c: &mut Canvas,
        base: Rect,
        lift: f64,
        hover: bool,
        icon: Icon,
        text: &str,
        width: f64,
        height: f64,
    );
    fn paint_tools_heading(&self, c: &mut Canvas, r: Rect, title: &str);
    fn paint_banner(&self, c: &mut Canvas, r: Rect, now: &DateTime<Local>, band: f64);
    fn paint_banner_scene(&self, c: &mut Canvas, w: f64, h: f64);
    fn paint_busy(&self, c: &mut Canvas, w: f64, h: f64, busy: bool, tick: u64);
    fn paint_glyph(&self, c: &mut Canvas, icon: Icon, r: Rect);
}

/// The running theme's skin.
pub fn skin() -> &'static dyn Skin {
    &sakura::Sakura
}
