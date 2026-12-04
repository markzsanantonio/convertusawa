//! YouTube to Audio and YouTube Video: paste links (videos, playlists,
//! channels), pick the options, download. The tools bar shows the yt-dlp /
//! Deno / FFmpeg the downloads run on; anything missing is installed by the
//! first download.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use egui::{Align, Layout, Ui, vec2};

use super::{Job, View, ViewCx, column, folder_row, labelled_dropdown, note};
use crate::engine::paths::converted_dir;
use crate::engine::settings;
use crate::engine::tools::{self, ToolStatus};
use crate::engine::utilities::put_line;
use crate::engine::ytdlp::{
    self, AudioFormat, BITRATES, Container, DEFAULT_BITRATE, DEFAULT_PARALLEL, DEFAULT_QUALITY,
    JobOptions, MAX_PARALLEL, Mode, QUALITIES, quality_label,
};
use crate::theme::tokens::tk;
use crate::ui::text;
use crate::ui::widgets::{Dropdown, Panel, button_w, checkbox, ghost_button_w, progress_bar};

const LINKS_HEIGHT: f32 = 150.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Audio,
    Video,
}

impl Kind {
    fn page(self) -> &'static str {
        match self {
            Kind::Audio => "youtube_audio",
            Kind::Video => "youtube_video",
        }
    }

    fn folder(self) -> &'static str {
        match self {
            Kind::Audio => "audio",
            Kind::Video => "video",
        }
    }

    /// Where downloads of this kind are saved - the folder picked on the
    /// page, or converted\audio / converted\video.
    pub fn save_folder(self) -> PathBuf {
        settings::get_str(self.page(), "out_dir")
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| converted_dir(self.folder()))
    }
}

fn dropdown(values: Vec<String>, saved: Option<String>, default: &str) -> Dropdown {
    let mut d = Dropdown::new(values);
    d.set(default);
    if let Some(saved) = saved {
        d.set(&saved);
    }
    d
}

pub struct YoutubeView {
    kind: Kind,
    links: String,
    // Audio
    format: Dropdown,
    bitrate: Dropdown,
    // Video
    quality: Dropdown,
    container: Dropdown,
    subtitles: bool,
    // Both
    cover_art: bool,
    metadata: bool,
    parallel: Dropdown,
    skip_existing: bool,
    playlist_folders: bool,
    out_dir: String,
    status: Arc<Mutex<Option<ToolStatus>>>,
    was_busy: bool,
    job: Job,
}

impl YoutubeView {
    pub fn new(cx: &mut ViewCx, kind: Kind) -> Self {
        let page = kind.page();
        let saved = |key: &str| settings::get_str(page, key);

        let format = dropdown(
            AudioFormat::ALL
                .iter()
                .map(|f| f.label().to_owned())
                .collect(),
            saved("format"),
            "MP3",
        );
        let bitrate = dropdown(
            BITRATES.iter().map(|b| format!("{b} kbps")).collect(),
            saved("bitrate"),
            &format!("{DEFAULT_BITRATE} kbps"),
        );
        let quality = dropdown(
            QUALITIES.iter().map(|q| quality_label(*q)).collect(),
            saved("quality"),
            &quality_label(DEFAULT_QUALITY),
        );
        let container = dropdown(
            Container::ALL
                .iter()
                .map(|c| c.label().to_owned())
                .collect(),
            saved("container"),
            "MP4",
        );
        let parallel = dropdown(
            (1..=MAX_PARALLEL).map(|n| n.to_string()).collect(),
            saved("parallel"),
            &DEFAULT_PARALLEL.to_string(),
        );
        let out_dir = kind.save_folder().display().to_string();

        cx.write("Paste YouTube links - one per line. Videos, playlists and channels all work.\n");
        cx.write("yt-dlp, Deno and FFmpeg are downloaded on first use and yt-dlp is kept up to date automatically.\n\n");

        let view = YoutubeView {
            kind,
            links: String::new(),
            format,
            bitrate,
            quality,
            container,
            subtitles: settings::get_bool(page, "subtitles", false),
            cover_art: settings::get_bool(page, "cover_art", true),
            metadata: settings::get_bool(page, "metadata", true),
            parallel,
            skip_existing: settings::get_bool(page, "skip_existing", true),
            playlist_folders: settings::get_bool(page, "playlist_folders", true),
            out_dir,
            status: Arc::new(Mutex::new(None)),
            was_busy: false,
            job: Job::new(),
        };
        view.detect_tools();
        view
    }

    fn detect_tools(&self) {
        let status = self.status.clone();
        *status.lock().unwrap() = None;
        std::thread::spawn(move || {
            let found = ToolStatus::detect();
            *status.lock().unwrap() = Some(found);
        });
    }

    fn audio_format(&self) -> AudioFormat {
        AudioFormat::from_label(&self.format.get()).unwrap_or(AudioFormat::Mp3)
    }

    fn container(&self) -> Container {
        Container::from_label(&self.container.get()).unwrap_or(Container::Mp4)
    }

    fn mode(&self) -> Mode {
        match self.kind {
            Kind::Audio => Mode::Audio {
                format: self.audio_format(),
                bitrate: self
                    .bitrate
                    .get()
                    .split_whitespace()
                    .next()
                    .and_then(|b| b.parse().ok())
                    .unwrap_or(DEFAULT_BITRATE),
                cover_art: self.cover_art,
                metadata: self.metadata,
            },
            Kind::Video => Mode::Video {
                quality: QUALITIES
                    .iter()
                    .copied()
                    .find(|q| quality_label(*q) == self.quality.get())
                    .unwrap_or(DEFAULT_QUALITY),
                container: self.container(),
                cover_art: self.cover_art,
                metadata: self.metadata,
                subtitles: self.subtitles,
            },
        }
    }

    fn start(&mut self, ui: &Ui, cx: &mut ViewCx, links: Vec<String>) {
        settings::set(self.kind.page(), "out_dir", self.out_dir.clone());
        cx.clear_log();
        let opts = JobOptions {
            mode: self.mode(),
            out_dir: PathBuf::from(self.out_dir.trim()),
            skip_existing: self.skip_existing,
            playlist_folders: self.playlist_folders,
            parallel: self.parallel.get().parse().unwrap_or(DEFAULT_PARALLEL),
        };
        let log = cx.log.clone();

        self.job.start(ui.ctx(), move |cancel, progress| {
            progress.set(None, "Getting the downloaders ready...");
            match tools::prepare_for_youtube(&log, cancel, progress) {
                Ok(tools) => {
                    ytdlp::run(&tools, &opts, &links, &log, cancel, progress);
                }
                Err(e) => {
                    let e = if cancel.is_set() {
                        "Cancelled.".to_owned()
                    } else {
                        e
                    };
                    put_line(&log, format!("[ERROR] {e}"));
                    progress.set(Some(1.0), "Stopped");
                }
            }
        });
    }

    fn tools_bar(&mut self, ui: &mut Ui, cx: &mut ViewCx, busy: bool) {
        let t = tk();
        let status = self.status.lock().unwrap().clone();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let line = match &status {
                Some(s) => s.summary(),
                None => "Checking the downloaders...".to_owned(),
            };
            let ready = status.as_ref().is_some_and(ToolStatus::ready);
            let color = if status.is_none() || ready { t.color_text_muted } else { t.color_warning };
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 0.0), Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    if ghost_button_w(ui, "Locate FFmpeg...", 140.0)
                        .on_hover_text("Use an FFmpeg you already have - pick the folder holding ffmpeg.exe and ffprobe.exe")
                        .clicked()
                        && let Some(dir) = rfd::FileDialog::new().pick_folder()
                    {
                        let dir = if dir.join("bin").join("ffmpeg.exe").is_file() { dir.join("bin") } else { dir };
                        if dir.join("ffmpeg.exe").is_file() && dir.join("ffprobe.exe").is_file() {
                            tools::set_custom_ffmpeg_dir(Some(&dir));
                            cx.write(format!("[SUCCESS] Using FFmpeg in {}\n", dir.display()));
                            self.detect_tools();
                        } else {
                            cx.write(format!("[ERROR] {} does not hold ffmpeg.exe and ffprobe.exe\n", dir.display()));
                        }
                    }
                });
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    text::label(ui, &line, &t.font_label, color.to_egui());
                });
            });
        });
    }

    fn options(&mut self, ui: &mut Ui) {
        let page = self.kind.page();
        Panel::section(Some("Options")).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                let w = column(ui, 3);
                match self.kind {
                    Kind::Audio => {
                        if let Some(v) = labelled_dropdown(ui, w, "Format", &mut self.format, "yt-format") {
                            settings::set(page, "format", v);
                        }
                        let lossless = self.audio_format().is_lossless();
                        self.bitrate.enabled = !lossless;
                        let label = if lossless { "Bitrate (lossless)" } else { "Bitrate" };
                        if let Some(v) = labelled_dropdown(ui, w, label, &mut self.bitrate, "yt-bitrate") {
                            settings::set(page, "bitrate", v);
                        }
                    }
                    Kind::Video => {
                        if let Some(v) = labelled_dropdown(ui, w, "Quality (up to)", &mut self.quality, "yt-quality") {
                            settings::set(page, "quality", v);
                        }
                        if let Some(v) = labelled_dropdown(ui, w, "Container", &mut self.container, "yt-container") {
                            settings::set(page, "container", v);
                        }
                    }
                }
                if let Some(v) = labelled_dropdown(ui, w, "Downloads at once", &mut self.parallel, "yt-parallel") {
                    settings::set(page, "parallel", v);
                }
            });

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 24.0;
                let extras = match self.kind {
                    Kind::Audio => self.audio_format().takes_cover(),
                    Kind::Video => self.container().takes_extras(),
                };
                ui.add_enabled_ui(extras, |ui| {
                    if checkbox(ui, &mut self.cover_art, "Embed cover art").changed() {
                        settings::set(page, "cover_art", self.cover_art);
                    }
                });
                if checkbox(ui, &mut self.metadata, "Embed title and artist").changed() {
                    settings::set(page, "metadata", self.metadata);
                }
                if self.kind == Kind::Video {
                    ui.add_enabled_ui(extras, |ui| {
                        if checkbox(ui, &mut self.subtitles, "English subtitles").changed() {
                            settings::set(page, "subtitles", self.subtitles);
                        }
                    });
                }
                if checkbox(ui, &mut self.skip_existing, "Skip ones already downloaded")
                    .on_hover_text("Remembers what was downloaded to this folder, so re-running a playlist only fetches new videos")
                    .changed()
                {
                    settings::set(page, "skip_existing", self.skip_existing);
                }
                if checkbox(ui, &mut self.playlist_folders, "Playlists in their own folder")
                    .on_hover_text("Saves a playlist's videos in a folder named after the playlist, inside the Save to folder")
                    .changed()
                {
                    settings::set(page, "playlist_folders", self.playlist_folders);
                }
            });

            folder_row(ui, "Save to", &mut self.out_dir);
        });
    }
}

impl View for YoutubeView {
    fn busy(&self) -> bool {
        self.job.running()
    }

    fn ui(&mut self, ui: &mut Ui, cx: &mut ViewCx) {
        let busy = self.job.running();
        // A finished job may have installed or updated the tools.
        if self.was_busy && !busy {
            self.detect_tools();
        }
        self.was_busy = busy;

        if self.status.lock().unwrap().is_none() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(250));
        }

        let t = tk();
        Panel::new().fill_height(true).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 14.0;
                self.tools_bar(ui, cx, busy);

                let links = ytdlp::parse_links(&self.links);
                let title = match links.len() {
                    0 => "Links".to_owned(),
                    1 => "Links (1)".to_owned(),
                    n => format!("Links ({n})"),
                };
                Panel::section(Some(&title)).show(ui, |ui| {
                    ui.add_enabled_ui(!busy, |ui| {
                        egui::ScrollArea::vertical().id_salt("links").max_height(LINKS_HEIGHT).show(ui, |ui| {
                            let font = text::font_id(&t.font_body);
                            ui.add(
                                egui::TextEdit::multiline(&mut self.links)
                                    .font(font)
                                    .desired_rows(6)
                                    .desired_width(f32::INFINITY)
                                    .hint_text("https://www.youtube.com/watch?v=...\nhttps://www.youtube.com/playlist?list=...\n(one per line)"),
                            );
                        });
                    });
                });

                ui.add_enabled_ui(!busy, |ui| self.options(ui));

                ui.horizontal(|ui| {
                    if busy {
                        let label = if self.job.cancelling() { "Cancelling..." } else { "Cancel" };
                        if ghost_button_w(ui, label, ui.available_width()).clicked() {
                            self.job.cancel();
                        }
                    } else {
                        let ready = !links.is_empty() && !self.out_dir.trim().is_empty();
                        let w = ui.available_width();
                        let clicked = ui.add_enabled_ui(ready, |ui| button_w(ui, "Download", w)).inner.clicked();
                        if clicked {
                            self.start(ui, cx, links.clone());
                        }
                    }
                });

                if self.job.started() {
                    let info = self.job.poll(ui);
                    progress_bar(ui, info.fraction, &info.status);
                }

                note(ui, "Only download what you have the right to. If downloads start failing, open Check Updates on the home screen and update yt-dlp.");
            });
        });
    }
}
