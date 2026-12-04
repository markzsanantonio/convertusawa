//! The app drawer: a greeting, then one tile per tool, and nothing else to
//! read. The toolbar - dependency setup and Settings - lives in the title bar.

use std::time::Duration;

use chrono::{Local, Timelike};
use egui::{Rect, Sense, TextureHandle, TextureOptions, Ui, vec2};

use super::MENU;
use crate::engine::paths::app_dir;
use crate::theme::skins::skin;
use crate::theme::tokens::tk;
use crate::ui::paint;
use crate::ui::widgets::{Panel, TILE_WIDTH, tool_tile};

const BANNER_HEIGHT: f32 = 200.0;
const BANNER_BAND: f32 = 44.0;
const ART_DIR_NAME: &str = "art";
const SPACING: f32 = 18.0;

/// The picture on the right of the banner: the first of the skin's art names
/// found in art\ - something the user is allowed to use - or, when there is
/// none, a small drawn scene, so the banner never looks unfinished.
enum Art {
    Unloaded,
    Picture(TextureHandle),
    Missing(String),
}

pub struct HomeView {
    art: Art,
}

impl HomeView {
    pub fn new() -> Self {
        HomeView { art: Art::Unloaded }
    }

    fn load_art(&mut self, ctx: &egui::Context) {
        let names = skin().banner_art();
        let dir = app_dir().join(ART_DIR_NAME);
        for name in names {
            let Ok(img) = image::open(dir.join(name)) else {
                continue;
            };
            let rgba = img.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
            self.art = Art::Picture(ctx.load_texture(
                format!("banner-art-{name}"),
                color,
                TextureOptions::LINEAR,
            ));
            return;
        }
        let first = names.first().copied().unwrap_or("banner.png");
        self.art = Art::Missing(format!(
            "Put a picture at {} to show it here",
            dir.join(first).display()
        ));
    }

    /// Returns the menu position of a tile that was clicked.
    pub fn ui(&mut self, ui: &mut Ui) -> Option<usize> {
        if matches!(self.art, Art::Unloaded) {
            self.load_art(ui.ctx());
        }
        ui.spacing_mut().item_spacing.y = SPACING;
        self.banner(ui);
        tools_panel(ui)
    }

    /// The greeting - the time, the day and the date, laid out by the skin.
    fn banner(&mut self, ui: &mut Ui) {
        let sk = skin();
        let now = Local::now();
        // The clock only shows minutes, but the skins blink and glitch on the
        // second; ticking on the second also keeps the minute change prompt.
        ui.ctx().request_repaint_after(Duration::from_millis(
            1000 - (now.nanosecond() / 1_000_000).min(999) as u64,
        ));

        let body = [sk.banner_text_width() as f32, 12.0, 22.0, BANNER_BAND + 8.0];
        let inner_height = BANNER_HEIGHT - body[1] - body[3];
        Panel::new().band(BANNER_BAND).body(body).show_extra(
            ui,
            ("banner", now.timestamp()),
            |c, r| sk.paint_banner(c, r, &now, BANNER_BAND as f64),
            |ui| {
                let (slot, resp) = ui
                    .allocate_exact_size(vec2(ui.available_width(), inner_height), Sense::hover());
                match &self.art {
                    Art::Picture(tex) => {
                        let size = tex.resolution_vec2();
                        let scale = (slot.width() / size.x).min(slot.height() / size.y);
                        let shown = size * scale;
                        let rect = Rect::from_min_size(slot.max - shown, shown);
                        ui.painter().image(
                            tex.id(),
                            rect,
                            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            egui::Color32::WHITE,
                        );
                    }
                    Art::Missing(hint) => {
                        let (w, h) = (slot.width() as f64, slot.height() as f64);
                        paint::paint(ui.painter(), slot, "banner-scene", |c| {
                            sk.paint_banner_scene(c, w, h)
                        });
                        resp.on_hover_text(hint);
                    }
                    Art::Unloaded => {}
                }
            },
        );
    }
}

/// The tile grid, under a "Tools" heading, centred at any width.
fn tools_panel(ui: &mut Ui) -> Option<usize> {
    let mut opened = None;
    Panel {
        alpha: tk().alpha_tools,
        ..Panel::new()
    }
    .body([14.0, 54.0, 14.0, 22.0])
    .show_extra(
        ui,
        "tools",
        |c, r| skin().paint_tools_heading(c, r, "Tools"),
        |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 10.0);
            // As many columns as fit; more tools wrap onto the next row rather than shrinking the tiles.
            let columns =
                ((ui.available_width() / TILE_WIDTH) as usize).clamp(1, MENU.len().max(1));
            let block = TILE_WIDTH * columns as f32;
            let offset = ((ui.available_width() - block) / 2.0).max(0.0);
            for (row, tools) in MENU.chunks(columns).enumerate() {
                ui.horizontal(|ui| {
                    ui.add_space(offset);
                    for (col, tool) in tools.iter().enumerate() {
                        if tool_tile(ui, tool.icon, tool.text, tool.desc).clicked() {
                            opened = Some(row * columns + col);
                        }
                    }
                });
            }
        },
    );
    opened
}
