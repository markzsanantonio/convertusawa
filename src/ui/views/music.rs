//! The Music Player: the audio library on the left, the song playing on the
//! right. The player itself lives in the app rather than the screen, so music
//! keeps playing on the other screens.

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use egui::{
    Align, CursorIcon, Layout, Rect, Sense, Stroke, TextureHandle, Ui, UiBuilder, pos2, vec2,
};

use super::library::{Library, Row, one_line, picture, texture};
use super::{View, ViewCx, note};
use crate::engine::audio::AudioOut;
use crate::engine::media::{self, MediaItem, MediaKind};
use crate::engine::settings;
use crate::theme::tokens::{Icon, tk};
use crate::ui::text;
use crate::ui::widgets::{Panel, glyph_button, glyph_button_sized};

const PAGE: &str = "music_player";
const ROW_HEIGHT: f32 = 58.0;
const THUMB: f32 = 44.0;
/// Previous within this much of the start goes back a song; later, it
/// starts the song again.
const RESTART_AFTER: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat {
    Off,
    All,
    One,
}

impl Repeat {
    fn key(self) -> &'static str {
        match self {
            Repeat::Off => "off",
            Repeat::All => "all",
            Repeat::One => "one",
        }
    }

    fn from_key(key: &str) -> Self {
        match key {
            "all" => Repeat::All,
            "one" => Repeat::One,
            _ => Repeat::Off,
        }
    }
}

/// Everything about the music that outlives the screen.
pub struct Music {
    pub library: Library,
    out: AudioOut,
    /// The list the song was picked from, in its shown order.
    order: Vec<PathBuf>,
    /// `order`, shuffled when shuffle is on - what plays next.
    queue: Vec<PathBuf>,
    at: usize,
    current: Option<MediaItem>,
    cover: Option<TextureHandle>,
    shuffle: bool,
    repeat: Repeat,
    /// The volume before Mute, to go back to.
    unmuted: Option<f32>,
    /// Where the seek bar is being dragged to.
    seeking: Option<f32>,
    error: Option<String>,
    seed: u64,
}

impl Music {
    pub fn new() -> Self {
        let mut out = AudioOut::new();
        if let Some(v) = settings::get(PAGE, "volume").and_then(|v| v.as_f64()) {
            out.set_volume(v as f32);
        }
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0x9e37_79b9, |d| d.as_nanos() as u64)
            | 1;

        Music {
            library: Library::new(MediaKind::Audio),
            out,
            order: Vec::new(),
            queue: Vec::new(),
            at: 0,
            current: None,
            cover: None,
            shuffle: settings::get_bool(PAGE, "shuffle", false),
            repeat: Repeat::from_key(&settings::get_str(PAGE, "repeat").unwrap_or_default()),
            unmuted: None,
            seeking: None,
            error: None,
            seed,
        }
    }

    /// A song is loaded (playing or paused).
    pub fn active(&self) -> bool {
        self.out.is_loaded()
    }

    pub fn playing(&self) -> bool {
        self.out.is_loaded() && !self.out.is_paused()
    }

    pub fn title(&self) -> Option<&str> {
        self.current.as_ref().map(|c| c.title.as_str())
    }

    pub fn toggle_pause(&mut self) {
        if self.out.is_loaded() {
            self.out.set_paused(!self.out.is_paused());
        } else if !self.queue.is_empty() {
            self.play_at(self.at);
        }
    }

    /// Call every frame: moves on when a song ends, and keeps the clock
    /// running while one plays.
    pub fn tick(&mut self, ctx: &egui::Context) {
        if self.out.finished() {
            self.advance(true);
        }
        if self.playing() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    /// Plays `paths[start]`, with the rest of `paths` queued behind it.
    fn play_list(&mut self, paths: Vec<PathBuf>, start: usize) {
        self.order = paths;
        self.build_queue(start);
        self.play_at(self.at);
    }

    /// Fills the queue from `order`, `order[first]` up front when shuffled.
    /// Plays `paths` from the top - or anywhere in them, shuffled.
    fn play_all(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let first = if self.shuffle {
            self.random() as usize % paths.len()
        } else {
            0
        };
        self.play_list(paths, first);
    }

    fn build_queue(&mut self, first: usize) {
        self.queue = self.order.clone();
        if self.shuffle && !self.queue.is_empty() {
            self.queue.swap(0, first);
            for i in (2..self.queue.len()).rev() {
                let j = 1 + (self.random() % i as u64) as usize;
                self.queue.swap(i, j);
            }
            self.at = 0;
        } else {
            self.at = first.min(self.queue.len().saturating_sub(1));
        }
    }

    fn random(&mut self) -> u64 {
        // xorshift64 - plenty for a shuffle.
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        self.seed
    }

    fn play_at(&mut self, at: usize) {
        let Some(path) = self.queue.get(at).cloned() else {
            return;
        };
        self.at = at;
        self.seeking = None;

        let item = self.library.find(&path).map(|e| e.item.clone());
        let duration = item.as_ref().and_then(|i| i.duration);
        self.current = Some(item.unwrap_or_else(|| {
            MediaItem {
                path: path.clone(),
                title: path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                artist: None,
                album: None,
                duration: None,
                size: 0,
                modified: SystemTime::UNIX_EPOCH,
                thumb: None,
            }
        }));
        self.cover = None;

        match self.out.load(&path, duration) {
            Ok(()) => self.error = None,
            Err(e) => self.error = Some(e),
        }
    }

    fn load_cover(&mut self, ctx: &egui::Context) {
        if self.cover.is_some() {
            return;
        }
        if let Some(cur) = &self.current
            && let Some(pic) = media::read_cover(&cur.path)
        {
            self.cover = Some(texture(ctx, &cur.path, &pic));
        }
    }

    /// Next song. `auto` is a song ending by itself, which stops at the end
    /// of the list unless Repeat is on.
    fn advance(&mut self, auto: bool) {
        if self.queue.is_empty() {
            self.out.stop();
            return;
        }
        if auto && self.repeat == Repeat::One {
            self.play_at(self.at);
            return;
        }
        let next = self.at + 1;
        if next < self.queue.len() {
            self.play_at(next);
        } else if !auto || self.repeat == Repeat::All {
            if self.shuffle && self.queue.len() > 2 {
                let first = self.random() as usize % self.order.len();
                self.build_queue(first);
            }
            self.play_at(0);
        } else {
            self.out.stop();
            self.at = 0;
        }
    }

    fn previous(&mut self) {
        if self.out.is_loaded() && self.out.position() > RESTART_AFTER {
            let _ = self.out.seek(Duration::ZERO);
        } else if !self.queue.is_empty() {
            let at = if self.at == 0 {
                self.queue.len() - 1
            } else {
                self.at - 1
            };
            self.play_at(at);
        }
    }

    fn set_shuffle(&mut self, on: bool) {
        self.shuffle = on;
        settings::set(PAGE, "shuffle", on);
        if let Some(path) = self.queue.get(self.at).cloned() {
            let first = self.order.iter().position(|p| *p == path).unwrap_or(0);
            self.build_queue(first);
        }
    }

    fn set_repeat(&mut self, repeat: Repeat) {
        self.repeat = repeat;
        settings::set(PAGE, "repeat", repeat.key());
    }

    fn save_volume(&self) {
        settings::set(PAGE, "volume", self.out.volume() as f64);
    }

    fn toggle_mute(&mut self) {
        match self.unmuted.take() {
            Some(v) => self.out.set_volume(v),
            None => {
                self.unmuted = Some(self.out.volume().max(0.05));
                self.out.set_volume(0.0);
            }
        }
    }
}

impl Default for Music {
    fn default() -> Self {
        Self::new()
    }
}

pub struct MusicView {
    scanned: bool,
}

impl MusicView {
    pub fn new(_cx: &mut ViewCx) -> Self {
        MusicView { scanned: false }
    }
}

impl View for MusicView {
    fn shows_log(&self) -> bool {
        false
    }

    fn ui(&mut self, ui: &mut Ui, cx: &mut ViewCx) {
        let music = &mut cx.media.music;
        if !self.scanned {
            self.scanned = true;
            music.library.refresh(ui.ctx());
        }
        music.library.pump(ui.ctx());
        music.load_cover(ui.ctx());

        let area = ui.available_rect_before_wrap();
        let gap = 20.0;
        let right_w = (area.width() * 0.38).clamp(300.0, 420.0);
        let left = Rect::from_min_max(area.min, pos2(area.max.x - right_w - gap, area.max.y));
        let right = Rect::from_min_max(pos2(area.max.x - right_w, area.min.y), area.max);

        ui.scope_builder(
            UiBuilder::new().max_rect(left).id_salt("music-library"),
            |ui| {
                Panel::new()
                    .fill_height(true)
                    .show(ui, |ui| library_ui(ui, music));
            },
        );
        ui.scope_builder(
            UiBuilder::new().max_rect(right).id_salt("music-now"),
            |ui| {
                Panel::new()
                    .fill_height(true)
                    .show(ui, |ui| now_playing(ui, music));
            },
        );
        ui.allocate_rect(area, Sense::hover());
    }
}

fn library_ui(ui: &mut Ui, music: &mut Music) {
    let t = tk();
    if music.library.toolbar(ui, "music") {
        music.library.refresh(ui.ctx());
    }
    if music.library.show_folders && music.library.folders_panel(ui) {
        music.library.refresh(ui.ctx());
    }
    music.library.summary(ui, "song");

    // Inside a folder: Back, and where we are.
    if music.library.location().is_some() && music.library.search.trim().is_empty() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if glyph_button(ui, Icon::Back, "Up a folder").clicked() {
                music.library.go_up();
            }
            let w = ui.available_width();
            let (r, _) = ui.allocate_exact_size(vec2(w, 38.0), Sense::hover());
            let names = music.library.trail_names();
            one_line(ui, r, &names, &t.font_card_title, t.color_text.to_egui());
        });
    }

    let rows = music.library.browse();
    if rows.is_empty() {
        let line = if !music.library.search.trim().is_empty() {
            "No songs match the search."
        } else if music.library.location().is_some() {
            "This folder has no songs."
        } else if music.library.scanning() {
            ""
        } else {
            "No songs here yet. Download some with YouTube to Audio, or add a folder with the folder button above."
        };
        note(ui, line);
        return;
    }

    // The songs listed here (not those in subfolders) are what plays on.
    let songs: Vec<usize> = rows
        .iter()
        .filter_map(|r| match r {
            Row::Item(i) => Some(*i),
            Row::Folder(_) => None,
        })
        .collect();
    let playing = music.current.as_ref().map(|c| c.path.clone());
    let mut clicked = None;
    let mut open = None;
    let mut play_folder = None;
    egui::ScrollArea::vertical()
        .id_salt("music-rows")
        .auto_shrink([false, false])
        .show_rows(ui, ROW_HEIGHT, rows.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for row in &rows[range] {
                let w = ui.available_width();
                let (rect, resp) = ui.allocate_exact_size(vec2(w, ROW_HEIGHT), Sense::click());
                let thumb = Rect::from_min_size(
                    pos2(rect.min.x + 8.0, rect.center().y - THUMB / 2.0),
                    vec2(THUMB, THUMB),
                );
                let x = thumb.max.x + 12.0;

                let (current, title, detail, art, icon) = match row {
                    Row::Folder(f) => {
                        let inside = playing.as_deref().is_some_and(|p| p.starts_with(&f.path));
                        let plural = if f.count == 1 { "" } else { "s" };
                        (
                            inside,
                            f.name.clone(),
                            format!("Folder  \u{00b7}  {} song{plural}", f.count),
                            None,
                            Icon::Folder,
                        )
                    }
                    Row::Item(i) => {
                        let entry = &music.library.entries[*i];
                        let it = &entry.item;
                        let mut detail = vec![it.artist.clone().unwrap_or_else(|| it.format())];
                        if let Some(d) = it.duration {
                            detail.push(media::clock(d));
                        }
                        let current = playing.as_deref() == Some(it.path.as_path());
                        (
                            current,
                            it.title.clone(),
                            detail.join("  \u{00b7}  "),
                            entry.thumb.as_ref(),
                            Icon::Music,
                        )
                    }
                };

                // A folder's Play button, which plays everything in it.
                let button = Rect::from_min_size(
                    pos2(rect.max.x - 38.0 - 8.0, rect.center().y - 19.0),
                    vec2(38.0, 38.0),
                );
                let is_folder = matches!(row, Row::Folder(_));
                let on_button = is_folder
                    && ui
                        .ctx()
                        .pointer_hover_pos()
                        .is_some_and(|p| button.contains(p));

                let hover = resp.hovered();
                let highlight = current && !is_folder;
                if highlight || hover {
                    let fill = if highlight {
                        t.color_tint_deep
                    } else {
                        t.color_tint
                    };
                    ui.painter()
                        .rect_filled(rect.shrink2(vec2(0.0, 2.0)), 10.0, fill.to_egui());
                }
                picture(ui, thumb, art, icon, 8.0);

                let text_right = if is_folder {
                    button.min.x - 10.0
                } else {
                    rect.max.x - 10.0
                };
                let text_w = text_right - x;
                let title_color = if current {
                    t.color_primary
                } else {
                    t.color_text
                };
                one_line(
                    ui,
                    Rect::from_min_size(pos2(x, rect.min.y + 8.0), vec2(text_w, 22.0)),
                    &title,
                    &t.font_card_title,
                    title_color.to_egui(),
                );
                one_line(
                    ui,
                    Rect::from_min_size(pos2(x, rect.min.y + 30.0), vec2(text_w, 20.0)),
                    &detail,
                    &t.font_card_desc,
                    t.color_text_muted.to_egui(),
                );

                let row_click =
                    !on_button && resp.on_hover_cursor(CursorIcon::PointingHand).clicked();
                match row {
                    Row::Folder(f) => {
                        let mut child = ui.new_child(UiBuilder::new().max_rect(button));
                        if glyph_button(&mut child, Icon::Play, "Play this folder").clicked() {
                            play_folder = Some(f.path.clone());
                        }
                        if row_click {
                            open = Some(f.path.clone());
                        }
                    }
                    Row::Item(i) => {
                        if row_click {
                            clicked = songs.iter().position(|s| s == i);
                        }
                    }
                }
            }
        });

    if let Some(folder) = open {
        music.library.enter(folder);
    }
    if let Some(folder) = play_folder {
        let paths = music.library.paths_under(Some(&folder));
        music.play_all(paths);
    }
    if let Some(at) = clicked {
        let paths = songs
            .iter()
            .map(|&i| music.library.entries[i].item.path.clone())
            .collect();
        music.play_list(paths, at);
    }
}

fn now_playing(ui: &mut Ui, music: &mut Music) {
    let t = tk();
    ui.spacing_mut().item_spacing.y = 10.0;
    let w = ui.available_width();

    let controls_h = 250.0;
    let side = w.min(ui.available_height() - controls_h).max(120.0);
    let (slot, _) = ui.allocate_exact_size(vec2(w, side), Sense::hover());
    let cover = Rect::from_center_size(slot.center(), vec2(side, side));
    let thumb = music
        .current
        .as_ref()
        .and_then(|c| music.library.find(&c.path))
        .and_then(|e| e.thumb.clone());
    picture(
        ui,
        cover,
        music.cover.as_ref().or(thumb.as_ref()),
        Icon::Headphones,
        16.0,
    );

    let (title, detail) = match &music.current {
        Some(c) => {
            let parts: Vec<String> = [c.artist.clone(), c.album.clone()]
                .into_iter()
                .flatten()
                .collect();
            (
                c.title.clone(),
                if parts.is_empty() {
                    c.format()
                } else {
                    parts.join("  \u{00b7}  ")
                },
            )
        }
        None => (
            "Nothing playing".to_owned(),
            "Pick a song from the list".to_owned(),
        ),
    };
    let (r, _) = ui.allocate_exact_size(vec2(w, 26.0), Sense::hover());
    one_line(ui, r, &title, &t.font_heading, t.color_text.to_egui());
    let (r, _) = ui.allocate_exact_size(vec2(w, 18.0), Sense::hover());
    one_line(
        ui,
        r,
        &detail,
        &t.font_card_desc,
        t.color_text_muted.to_egui(),
    );

    // The seek bar: dragging moves the marker, letting go seeks.
    let total = music
        .current
        .as_ref()
        .and_then(|c| c.duration)
        .filter(|_| music.out.is_loaded());
    let pos = music.out.position();
    let shown = match (music.seeking, total) {
        (Some(f), Some(total)) => total.mul_f32(f),
        _ => pos,
    };
    let fraction = total.map_or(0.0, |t| {
        (shown.as_secs_f32() / t.as_secs_f32().max(0.001)).min(1.0)
    });
    let (resp, pointer) = ui
        .add_enabled_ui(total.is_some(), |ui| slider(ui, fraction, w))
        .inner;
    if let Some(f) = pointer.filter(|_| total.is_some()) {
        music.seeking = Some(f);
    }
    if let (Some(total), true) = (total, resp.drag_stopped() || resp.clicked()) {
        if let Some(f) = music.seeking.take()
            && let Err(e) = music.out.seek(total.mul_f32(f))
        {
            music.error = Some(format!("Could not seek: {e}"));
        }
    } else if !resp.is_pointer_button_down_on() {
        music.seeking = None;
    }
    let (r, _) = ui.allocate_exact_size(vec2(w, 16.0), Sense::hover());
    let font = &t.font_label;
    let muted = t.color_text_muted.to_egui();
    let elapsed = if music.out.is_loaded() {
        media::clock(shown)
    } else {
        "0:00".to_owned()
    };
    let painter = ui.painter();
    painter.galley(
        r.left_center() - vec2(0.0, 8.0),
        text::galley(painter, &elapsed, font, muted, None),
        muted,
    );
    let end = total
        .map(media::clock)
        .unwrap_or_else(|| "--:--".to_owned());
    let g = text::galley(painter, &end, font, muted, None);
    painter.galley(pos2(r.max.x - g.size().x, r.center().y - 8.0), g, muted);

    // Shuffle, previous, play/pause, next, repeat - centred.
    let big = 58.0;
    let row_w = 4.0 * 42.0 + big + 4.0 * 14.0;
    // The row is as tall as the big button from the start, so the buttons
    // before it are centred on the same line as the ones after.
    ui.allocate_ui_with_layout(vec2(w, big), Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_height(big);
        ui.spacing_mut().item_spacing.x = 14.0;
        ui.add_space(((w - row_w) / 2.0).max(0.0));
        let has_songs = !music.queue.is_empty() || !music.library.entries.is_empty();

        let resp = glyph_button_sized(
            ui,
            Icon::Shuffle,
            if music.shuffle {
                "Shuffle is on"
            } else {
                "Shuffle is off"
            },
            42.0,
        );
        on_dot(ui, &resp, music.shuffle);
        if resp.clicked() {
            music.set_shuffle(!music.shuffle);
        }

        if ui
            .add_enabled_ui(!music.queue.is_empty(), |ui| {
                glyph_button_sized(ui, Icon::Previous, "Previous", 42.0)
            })
            .inner
            .clicked()
        {
            music.previous();
        }

        let (icon, tip) = if music.playing() {
            (Icon::Pause, "Pause")
        } else {
            (Icon::Play, "Play")
        };
        let resp = ui
            .add_enabled_ui(has_songs, |ui| glyph_button_sized(ui, icon, tip, big))
            .inner;
        if resp.clicked() {
            if music.queue.is_empty() {
                let paths = music.library.paths_under(music.library.location());
                music.play_all(paths);
            } else {
                music.toggle_pause();
            }
        }

        if ui
            .add_enabled_ui(!music.queue.is_empty(), |ui| {
                glyph_button_sized(ui, Icon::Next, "Next", 42.0)
            })
            .inner
            .clicked()
        {
            music.advance(false);
        }

        let (icon, tip, next) = match music.repeat {
            Repeat::Off => (Icon::Repeat, "Repeat is off", Repeat::All),
            Repeat::All => (Icon::Repeat, "Repeating the list", Repeat::One),
            Repeat::One => (Icon::RepeatOne, "Repeating this song", Repeat::Off),
        };
        let resp = glyph_button_sized(ui, icon, tip, 42.0);
        on_dot(ui, &resp, music.repeat != Repeat::Off);
        if resp.clicked() {
            music.set_repeat(next);
        }
    });

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let muted = music.unmuted.is_some() || music.out.volume() == 0.0;
        let (icon, tip) = if muted {
            (Icon::Mute, "Unmute")
        } else {
            (Icon::Volume, "Mute")
        };
        if glyph_button(ui, icon, tip).clicked() {
            music.toggle_mute();
        }
        let sw = ui.available_width() - 6.0;
        ui.vertical(|ui| {
            ui.add_space(9.0);
            let (resp, pointer) = slider(ui, music.out.volume(), sw);
            if let Some(f) = pointer {
                music.out.set_volume(f);
                music.unmuted = None;
            }
            if resp.drag_stopped() || resp.clicked() {
                music.save_volume();
            }
            resp.on_hover_text(format!("Volume {:.0}%", music.out.volume() * 100.0));
        });
    });

    if let Some(e) = &music.error {
        text::wrapped(ui, e, &t.font_card_desc, t.color_error.to_egui());
    }
}

/// A little dot under a toggle that is on.
fn on_dot(ui: &Ui, resp: &egui::Response, on: bool) {
    if on {
        let at = resp.rect.center_bottom() + vec2(0.0, 4.0);
        ui.painter()
            .circle_filled(at, 2.8, tk().color_primary.to_egui());
    }
}

/// A rounded track with a knob, `width` wide, filled to `value` (0-1).
/// Returns where the pointer is along it (0-1) while pressed on it.
fn slider(ui: &mut Ui, value: f32, width: f32) -> (egui::Response, Option<f32>) {
    let t = tk();
    let height = 20.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
    let enabled = ui.is_enabled();
    let knob_r = 8.0;
    let track = Rect::from_min_max(
        pos2(rect.min.x + knob_r, rect.center().y - 4.0),
        pos2(rect.max.x - knob_r, rect.center().y + 4.0),
    );

    let pointer =
        if enabled && (resp.is_pointer_button_down_on() || resp.drag_stopped() || resp.clicked()) {
            resp.interact_pointer_pos()
                .map(|p| ((p.x - track.min.x) / track.width().max(1.0)).clamp(0.0, 1.0))
        } else {
            None
        };
    let value = pointer.unwrap_or(value).clamp(0.0, 1.0);

    let p = ui.painter();
    let alpha = if enabled { 1.0 } else { 0.45 };
    p.rect(
        track,
        4.0,
        t.color_tint.to_egui().gamma_multiply(alpha),
        Stroke::new(1.0, t.color_outline.to_egui().gamma_multiply(alpha)),
        egui::StrokeKind::Inside,
    );
    let x = track.min.x + track.width() * value;
    if value > 0.0 {
        p.rect_filled(
            Rect::from_min_max(track.min, pos2(x, track.max.y)),
            4.0,
            t.color_primary.to_egui().gamma_multiply(alpha),
        );
    }
    if enabled {
        let hot = resp.hovered() || resp.is_pointer_button_down_on();
        p.circle(
            pos2(x, track.center().y),
            if hot { knob_r + 1.0 } else { knob_r },
            t.color_surface.to_egui(),
            Stroke::new(2.5, t.color_primary.to_egui()),
        );
    }
    let resp = if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    };
    (resp, pointer)
}
