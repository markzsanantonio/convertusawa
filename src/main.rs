// No console window behind the app in a release build.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(dead_code)]

mod engine;
mod theme;
mod ui;

use egui::ViewportBuilder;

/// The window opens at its minimum size - big enough for the content and the
/// console side by side - and is resized from there.
const WINDOW_WIDTH_MIN: f32 = 1140.0;
const WINDOW_HEIGHT_MIN: f32 = 760.0;
const ICON_SIZE: u32 = 64;

/// The blossom the .exe file carries too, drawn rather than loaded.
fn app_icon() -> egui::IconData {
    egui::IconData {
        width: ICON_SIZE,
        height: ICON_SIZE,
        rgba: theme::skins::sakura::app_icon_rgba(ICON_SIZE),
    }
}

fn main() -> eframe::Result {
    // Notes the exe's path and removes what the last update left behind.
    engine::selfupdate::cleanup();

    let mut viewport = ViewportBuilder::default()
        .with_title(theme::tokens::APP_NAME)
        .with_app_id(theme::tokens::APP_NAME)
        .with_decorations(false)
        .with_drag_and_drop(true)
        .with_min_inner_size([WINDOW_WIDTH_MIN, WINDOW_HEIGHT_MIN])
        .with_icon(app_icon());
    // Centred on the main screen's work area, and never bigger than it.
    let mut centered = true;
    match ui::chrome::work_area() {
        Some(area) => {
            let size = egui::vec2(
                WINDOW_WIDTH_MIN.min(area.width()),
                WINDOW_HEIGHT_MIN.min(area.height()),
            );
            viewport = viewport
                .with_inner_size(size)
                .with_position((area.min + (area.size() - size) / 2.0).floor());
            centered = false;
        }
        None => viewport = viewport.with_inner_size([WINDOW_WIDTH_MIN, WINDOW_HEIGHT_MIN]),
    }
    let options = eframe::NativeOptions {
        viewport,
        centered,
        ..Default::default()
    };
    eframe::run_native(
        theme::tokens::APP_NAME,
        options,
        Box::new(|cc| Ok(Box::new(ui::app::ConvertusawaApp::new(cc)))),
    )
}
