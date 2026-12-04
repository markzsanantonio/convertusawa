//! The running theme (Sakura, the only one), the icon keys and the log
//! console's colour roles.

use super::color::Color;
use super::palettes::{Palette, SAKURA};

/// What the app calls itself, in the window title and on the home screen.
pub const APP_NAME: &str = "Convertusawa";

/// The theme's tokens.
pub fn tk() -> &'static Palette {
    &SAKURA
}

/// Icons drawn in code by the skins. The values are only keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    Image,
    Music,
    Video,
    Folder,
    Log,
    Back,
    Settings,
    Add,
    Remove,
    Update,
    Sync,
    Headphones,
    Film,
    Play,
    Pause,
    Previous,
    Next,
    Shuffle,
    Repeat,
    RepeatOne,
    Volume,
    Mute,
}

/// Marks at the head of a step line in the log console - font glyphs from
/// Segoe MDL2 Assets, since they sit inside running text.
pub const FONT_SIZE_LOG_ICON: f32 = 9.5;
pub const ICON_STEP_RUNNING: char = '\u{ea3a}';
pub const ICON_STEP_DONE: char = '\u{e930}';
pub const ICON_STEP_FAILED: char = '\u{ea39}';
/// A ring with a bar. OurTools uses U+E733, which only Segoe Fluent Icons has;
/// Qt fell back to that font, but egui does not, so it drew as a box.
pub const ICON_STEP_SKIPPED: char = '\u{ece4}';
pub const ICON_STEP_STOPPED: char = '\u{e7e8}';
pub const ICON_STEP_STARTED: char = '\u{e768}';

/// The colour classes of the log console (Python's LOG_COLORS keys).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogTag {
    Success,
    Error,
    Warning,
    Action,
    Header,
    Pending,
}

pub fn log_color(tag: Option<LogTag>) -> Color {
    let t = tk();
    match tag {
        None => t.color_text,
        Some(LogTag::Success) => t.color_success,
        Some(LogTag::Error) => t.color_error,
        Some(LogTag::Warning) => t.color_warning,
        Some(LogTag::Action) => t.color_action,
        Some(LogTag::Header) => t.color_header(),
        Some(LogTag::Pending) => t.color_pending(),
    }
}
