//! The screens. Home is the tile grid; every other screen is a `View` the
//! shell builds when its tile (or a toolbar button) is clicked and drops
//! when Back is pressed - which cancels whatever job it was running.

pub mod home;

pub mod images;
pub mod library;
pub mod music;
pub mod updates;
pub mod videos;
pub mod youtube;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use egui::{Align, Layout, Ui, vec2};

use crate::engine::log_lines::{LogMsg, LogSink};
use crate::engine::utilities::{Event, Progress, ProgressInfo};
use crate::theme::tokens::{Icon, tk};
use crate::ui::text;
use crate::ui::widgets::{Dropdown, ghost_button_w, input};

/// What the background check found about a newer Convertusawa.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum UpdateState {
    #[default]
    Checking,
    UpToDate,
    Available(String),
    Failed(String),
}

pub type SharedUpdate = Arc<Mutex<UpdateState>>;

/// Checks GitHub for a newer release on a thread, writing into `state`.
pub fn check_for_update(state: &SharedUpdate, ctx: &egui::Context) {
    *state.lock().unwrap() = UpdateState::Checking;
    let (state, ctx) = (state.clone(), ctx.clone());

    std::thread::spawn(move || {
        let found = match crate::engine::selfupdate::check() {
            Ok(Some(version)) => UpdateState::Available(version),
            Ok(None) => UpdateState::UpToDate,
            Err(e) => UpdateState::Failed(e),
        };
        *state.lock().unwrap() = found;
        ctx.request_repaint();
    });
}

/// The players' state, kept by the app so music plays on across screens and
/// the libraries are not read again on every visit.
pub struct Media {
    pub music: music::Music,
    pub videos: library::Library,
}

impl Media {
    pub fn new() -> Self {
        Media {
            music: music::Music::new(),
            videos: library::Library::new(crate::engine::media::MediaKind::Video),
        }
    }
}

/// What a screen may ask of the window round it.
pub struct ViewCx<'a> {
    /// The console. Thread-safe - clone it into workers. Messages are written
    /// verbatim, so a line needs its own "\n".
    pub log: LogSink,
    pub(crate) title: &'a mut String,
    pub(crate) restart: &'a mut bool,
    pub update: &'a SharedUpdate,
    pub media: &'a mut Media,
}

impl ViewCx<'_> {
    pub fn write(&self, text: impl Into<String>) {
        (self.log)(LogMsg::Text(text.into()));
    }

    pub fn clear_log(&self) {
        (self.log)(LogMsg::Clear);
    }

    /// Names the screen beside the Back arrow.
    pub fn set_title(&mut self, text: &str) {
        text.clone_into(self.title);
    }

    /// Closes the app and starts it again (after an update).
    pub fn request_restart(&mut self) {
        *self.restart = true;
    }
}

pub trait View {
    /// False hands the console's column back to the screen.
    fn shows_log(&self) -> bool {
        true
    }

    /// True while the screen has work running - the console's busy bar.
    fn busy(&self) -> bool {
        false
    }

    fn ui(&mut self, ui: &mut Ui, cx: &mut ViewCx);
}

/// A tool as the menu lists it.
pub struct Tool {
    pub text: &'static str,
    pub icon: Icon,
    pub desc: &'static str,
    /// Builds the screen. It may log, and name itself, straight away.
    pub open: fn(&mut ViewCx) -> Box<dyn View>,
}

/// Each entry owns its own view; the home grid lays itself out from this list.
pub const MENU: &[Tool] = &[
    Tool {
        text: "Convert Images",
        icon: Icon::Image,
        desc: "Convert pictures and whole folders between PNG, JPEG, WebP, BMP, TIFF, GIF and ICO.",
        open: |cx| Box::new(images::ImagesView::new(cx)),
    },
    Tool {
        text: "YouTube to Audio",
        icon: Icon::Music,
        desc: "Download videos or whole playlists as high-quality MP3 (or M4A, OPUS, FLAC...).",
        open: |cx| Box::new(youtube::YoutubeView::new(cx, youtube::Kind::Audio)),
    },
    Tool {
        text: "YouTube Video",
        icon: Icon::Video,
        desc: "Download videos or whole playlists at up to 4K.",
        open: |cx| Box::new(youtube::YoutubeView::new(cx, youtube::Kind::Video)),
    },
    Tool {
        text: "Music Player",
        icon: Icon::Headphones,
        desc: "Play the songs you downloaded, with shuffle and repeat. Music keeps playing on the other screens.",
        open: |cx| Box::new(music::MusicView::new(cx)),
    },
    Tool {
        text: "Video Player",
        icon: Icon::Film,
        desc: "Browse the videos you downloaded and play them in your video player.",
        open: |cx| Box::new(videos::VideoView::new(cx)),
    },
];

/// Check Updates sits in the home toolbar: it acts on the app itself.
pub const UPDATES: Tool = Tool {
    text: "Check Updates",
    icon: Icon::Update,
    desc: "",
    open: |cx| Box::new(updates::UpdatesView::new(cx)),
};

/// Work a screen runs on a thread, with its Cancel flag and progress. Dropping
/// it (Back) cancels the work.
pub struct Job {
    handle: Option<JoinHandle<()>>,
    cancel: Arc<Event>,
    pub progress: Progress,
}

impl Job {
    pub fn new() -> Self {
        Job {
            handle: None,
            cancel: Arc::new(Event::new()),
            progress: Progress::new(),
        }
    }

    /// Starts `work` unless something is already running.
    pub fn start(
        &mut self,
        ctx: &egui::Context,
        work: impl FnOnce(&Event, &Progress) + Send + 'static,
    ) {
        if self.running() {
            return;
        }

        self.cancel = Arc::new(Event::new());
        self.progress = Progress::new();
        self.progress.set(None, "Starting...");
        let (cancel, progress, ctx) = (self.cancel.clone(), self.progress.clone(), ctx.clone());

        self.handle = Some(std::thread::spawn(move || {
            work(&cancel, &progress);
            ctx.request_repaint();
        }));
    }

    pub fn running(&self) -> bool {
        self.handle.as_ref().is_some_and(|h| !h.is_finished())
    }

    /// Whether anything has run on this screen yet.
    pub fn started(&self) -> bool {
        self.handle.is_some()
    }

    pub fn cancel(&self) {
        self.cancel.set();
    }

    pub fn cancelling(&self) -> bool {
        self.running() && self.cancel.is_set()
    }

    /// The progress to draw, asking for the next frame while running.
    pub fn poll(&self, ui: &Ui) -> ProgressInfo {
        if self.running() {
            ui.ctx().request_repaint_after(Duration::from_millis(120));
        }
        self.progress.get()
    }
}

/// How long leaving a screen (or closing the app) waits for its job to stop -
/// long enough for yt-dlp and FFmpeg to be ended rather than orphaned.
const STOP_WAIT: Duration = Duration::from_secs(5);

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.set();
        let deadline = std::time::Instant::now() + STOP_WAIT;
        while self.running() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// A caption over a control.
pub fn caption(ui: &mut Ui, label: &str) {
    let t = tk();
    text::label(ui, label, &t.font_label, t.color_text.to_egui());
}

/// A muted, wrapping line of explanation.
pub fn note(ui: &mut Ui, line: &str) {
    let t = tk();
    text::wrapped(ui, line, &t.font_card_desc, t.color_text_muted.to_egui());
}

/// A captioned dropdown in a column `width` wide. Returns the picked value.
pub fn labelled_dropdown(
    ui: &mut Ui,
    width: f32,
    label: &str,
    dropdown: &mut Dropdown,
    id: &str,
) -> Option<String> {
    ui.allocate_ui_with_layout(vec2(width, 0.0), Layout::top_down(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        caption(ui, label);
        dropdown.show(ui, id, Some(width))
    })
    .inner
}

/// A caption, a folder box, Browse... and Open. Returns true when the folder
/// changed.
pub fn folder_row(ui: &mut Ui, label: &str, folder: &mut String) -> bool {
    let mut changed = false;
    caption(ui, label);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let w = (ui.available_width() - 2.0 * (100.0 + 10.0)).max(120.0);
        changed |= input(ui, folder, "Pick a folder", Some(w)).changed();

        if ghost_button_w(ui, "Browse...", 100.0).clicked() {
            let mut dialog = rfd::FileDialog::new();
            if Path::new(folder.as_str()).is_dir() {
                dialog = dialog.set_directory(folder.as_str());
            }
            if let Some(dir) = dialog.pick_folder() {
                *folder = dir.display().to_string();
                changed = true;
            }
        }

        if ghost_button_w(ui, "Open", 100.0).clicked() {
            let dir = PathBuf::from(folder.as_str());
            let _ = std::fs::create_dir_all(&dir);
            crate::engine::utilities::open_folder(&dir);
        }
    });
    changed
}

/// The width of each of `n` controls side by side, 12 apart.
pub fn column(ui: &Ui, n: usize) -> f32 {
    ((ui.available_width() - 12.0 * (n as f32 - 1.0)) / n as f32)
        .floor()
        .max(60.0)
}
