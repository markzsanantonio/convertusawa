//! The Video Player: the video library as a list with thumbnails. A video
//! opens in the player Windows has for it, which handles every format and
//! goes full screen far better than anything built in here would.

use egui::{CursorIcon, Rect, Sense, Ui, pos2, vec2};

use super::library::{Library, one_line, picture};
use super::{View, ViewCx, note};
use crate::engine::media;
use crate::engine::utilities::human_size;
use crate::theme::tokens::{Icon, tk};
use crate::ui::widgets::{Panel, glyph_button};

const ROW_HEIGHT: f32 = 88.0;
const THUMB: egui::Vec2 = vec2(128.0, 72.0);

pub struct VideoView {
    scanned: bool,
    error: Option<String>,
}

impl VideoView {
    pub fn new(_cx: &mut ViewCx) -> Self {
        VideoView {
            scanned: false,
            error: None,
        }
    }
}

impl View for VideoView {
    fn shows_log(&self) -> bool {
        false
    }

    fn ui(&mut self, ui: &mut Ui, cx: &mut ViewCx) {
        let library = &mut cx.media.videos;
        if !self.scanned {
            self.scanned = true;
            library.refresh(ui.ctx());
        }
        library.pump(ui.ctx());

        let error = &mut self.error;
        Panel::new().fill_height(true).show(ui, |ui| {
            if library.toolbar(ui, "videos") {
                library.refresh(ui.ctx());
            }
            if library.show_folders && library.folders_panel(ui) {
                library.refresh(ui.ctx());
            }
            library.summary(ui, "video");
            if let Some(e) = error.as_deref() {
                let t = tk();
                crate::ui::text::wrapped(ui, e, &t.font_card_desc, t.color_error.to_egui());
            }
            if let Some(opened) = rows(ui, library) {
                *error = opened.err();
            }
        });
    }
}

/// The list. Returns how opening a video went, if one was clicked.
fn rows(ui: &mut Ui, library: &Library) -> Option<Result<(), String>> {
    let t = tk();
    let shown = library.visible();
    if shown.is_empty() {
        let line = if !library.entries.is_empty() {
            "No videos match the search."
        } else if library.scanning() {
            ""
        } else {
            "No videos here yet. Download some with YouTube Video, or add a folder with the folder button above."
        };
        note(ui, line);
        return None;
    }

    let mut open = None;
    let mut reveal = None;
    egui::ScrollArea::vertical()
        .id_salt("video-rows")
        .auto_shrink([false, false])
        .show_rows(ui, ROW_HEIGHT, shown.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for row in range {
                let entry = &library.entries[shown[row]];
                let it = &entry.item;
                let w = ui.available_width();
                let (rect, resp) = ui.allocate_exact_size(vec2(w, ROW_HEIGHT), Sense::click());

                let buttons = 2.0 * 38.0 + 10.0;
                let play_rect = Rect::from_min_size(
                    pos2(rect.max.x - buttons - 8.0, rect.center().y - 19.0),
                    vec2(38.0, 38.0),
                );
                let folder_rect = play_rect.translate(vec2(48.0, 0.0));
                let on_buttons = ui
                    .ctx()
                    .pointer_hover_pos()
                    .is_some_and(|p| play_rect.union(folder_rect).contains(p));

                if resp.hovered() {
                    ui.painter().rect_filled(
                        rect.shrink2(vec2(0.0, 3.0)),
                        12.0,
                        t.color_tint.to_egui(),
                    );
                }

                let thumb = Rect::from_min_size(
                    pos2(rect.min.x + 8.0, rect.center().y - THUMB.y / 2.0),
                    THUMB,
                );
                picture(ui, thumb, entry.thumb.as_ref(), Icon::Film, 10.0);

                let x = thumb.max.x + 14.0;
                let text_w = play_rect.min.x - x - 12.0;
                one_line(
                    ui,
                    Rect::from_min_size(pos2(x, rect.min.y + 18.0), vec2(text_w, 24.0)),
                    &it.title,
                    &t.font_card_title,
                    t.color_text.to_egui(),
                );
                let mut detail = vec![it.format(), human_size(it.size as f64)];
                if let Some(d) = it.duration {
                    detail.push(media::clock(d));
                }
                let date: chrono::DateTime<chrono::Local> = it.modified.into();
                detail.push(date.format("%b %-d, %Y").to_string());
                one_line(
                    ui,
                    Rect::from_min_size(pos2(x, rect.min.y + 46.0), vec2(text_w, 20.0)),
                    &detail.join("  \u{00b7}  "),
                    &t.font_card_desc,
                    t.color_text_muted.to_egui(),
                );

                // Children placed by hand leave the list's own layout alone.
                let mut button = |r: Rect, icon: Icon, tip: &str| {
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
                    glyph_button(&mut child, icon, tip)
                };
                let play = button(play_rect, Icon::Play, "Play");
                let folder = button(folder_rect, Icon::Folder, "Show in folder");

                let row_click = !on_buttons
                    && resp
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text("Play in your video player")
                        .clicked();
                if play.clicked() || row_click {
                    open = Some(it.path.clone());
                }
                if folder.clicked() {
                    reveal = Some(it.path.clone());
                }
            }
        });

    if let Some(path) = reveal {
        media::show_in_folder(&path);
    }
    open.map(|path| media::open_with_default(&path))
}
