//! The window's contents: the title bar, the screen being shown, and the log
//! console beside it. Worker threads only ever write to the log channel; this
//! drains it once a frame, on the UI thread.

use std::sync::{Arc, Mutex};

use crossbeam_channel::{Receiver, Sender};
use egui::{Rect, Ui, UiBuilder, pos2};

use super::chrome;
use super::log_console::LogConsole;
use super::views::home::HomeView;
use super::views::{
    MENU, Media, SharedUpdate, Tool, UPDATES, UpdateState, View, ViewCx, check_for_update,
};
use super::widgets::{apply_style, glyph_button};
use super::{paint, text};
use crate::engine::log_lines::{LogMsg, LogSink};
use crate::engine::selfupdate;
use crate::theme::tokens::{APP_NAME, Icon, tk};

/// How the width is shared between the content and the console beside it.
const CONTENT_STRETCH: f32 = 2.0;
const LOG_STRETCH: f32 = 1.0;
const COLUMN_GAP: f32 = 20.0;

enum Screen {
    Home(HomeView),
    Tool(Box<dyn View>),
}

pub struct ConvertusawaApp {
    screen: Screen,
    title: String,
    console: LogConsole,
    log_rx: Receiver<LogMsg>,
    log: LogSink,
    /// Whether a newer Convertusawa is out - checked once at startup, so the
    /// home toolbar can flag it.
    update: SharedUpdate,
    restart: bool,
    styled_minimise: bool,
    media: Media,
}

impl ConvertusawaApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = cc.egui_ctx.clone();
        text::install_fonts(&ctx);
        apply_style(&ctx);

        let (tx, log_rx): (Sender<LogMsg>, Receiver<LogMsg>) = crossbeam_channel::unbounded();
        let repaint = ctx.clone();
        let log: LogSink = Arc::new(move |msg| {
            let _ = tx.send(msg);
            repaint.request_repaint();
        });

        let mut console = LogConsole::new();
        console.write_text("Ready.\n\n");

        let update: SharedUpdate = Arc::new(Mutex::new(UpdateState::Checking));
        check_for_update(&update, &ctx);

        ConvertusawaApp {
            screen: Screen::Home(HomeView::new()),
            title: APP_NAME.to_owned(),
            console,
            log_rx,
            log,
            update,
            restart: false,
            styled_minimise: false,
            media: Media::new(),
        }
    }

    /// Drops what is still queued too, or the previous screen's trailing
    /// messages would reappear right after the console is cleared.
    fn clear_log(&mut self) {
        while self.log_rx.try_recv().is_ok() {}
        self.console.clear();
    }

    fn pump_log(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.log_rx.try_recv() {
            match msg {
                LogMsg::Clear => self.console.clear(),
                msg => self.console.write(msg),
            }
        }
        let view_busy = matches!(&self.screen, Screen::Tool(view) if view.busy());
        let busy = self.console.has_running_steps() || view_busy;
        self.console.set_busy(ctx, busy);
    }

    fn show_home(&mut self) {
        self.clear_log();
        self.title = APP_NAME.to_owned();
        self.screen = Screen::Home(HomeView::new());
    }

    fn open_tool(&mut self, tool: &Tool) {
        // The screen being left is dropped first, cancelling its work.
        self.screen = Screen::Home(HomeView::new());
        self.clear_log();
        self.title = tool.text.to_owned();
        let mut cx = ViewCx {
            log: self.log.clone(),
            title: &mut self.title,
            restart: &mut self.restart,
            update: &self.update,
            media: &mut self.media,
        };
        self.screen = Screen::Tool((tool.open)(&mut cx));
    }
}

impl eframe::App for ConvertusawaApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        // Shows for a frame while a resize outruns the repaint.
        tk().color_canvas.to_egui().to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if !self.styled_minimise {
            chrome::allow_taskbar_minimise(frame);
            chrome::use_native_frame(frame);
            self.styled_minimise = true;
        }
        self.pump_log(&ctx);
        self.media.music.tick(&ctx);

        let home = matches!(self.screen, Screen::Home(_));
        let mut open_updates = false;
        let title = self.title.clone();
        let state = self.update.lock().unwrap().clone();
        let music = &mut self.media.music;
        let chrome = chrome::window(ui, home, &title, |ui| {
            // While a song is loaded, pause/play it from home too.
            if music.active() {
                let name = music.title().unwrap_or_default().to_owned();
                let (icon, tip) = if music.playing() {
                    (Icon::Pause, format!("Pause {name}"))
                } else {
                    (Icon::Play, format!("Play {name}"))
                };
                if glyph_button(ui, icon, &tip).clicked() {
                    music.toggle_pause();
                }
            }
            let tip = match &state {
                UpdateState::Available(v) => format!("Check Updates - v{v} is available"),
                _ => "Check Updates".to_owned(),
            };
            let resp = glyph_button(ui, Icon::Update, &tip);
            if matches!(state, UpdateState::Available(_)) {
                let t = tk();
                let dot = resp.rect.right_top() + egui::vec2(-7.0, 7.0);
                ui.painter().circle(
                    dot,
                    5.0,
                    t.color_accent.to_egui(),
                    egui::Stroke::new(1.5, t.color_surface.to_egui()),
                );
            }
            open_updates = resp.clicked();
        });

        // Content and console side by side, 2:1 at any width. Home is only the
        // menu, so it has the whole width; the console belongs to the tools.
        let area = chrome.content;
        let shows_log = match &self.screen {
            Screen::Home(_) => false,
            Screen::Tool(view) => view.shows_log(),
        };
        let (content, log) = if shows_log {
            let unit = (area.width() - COLUMN_GAP) / (CONTENT_STRETCH + LOG_STRETCH);
            let split = area.min.x + unit * CONTENT_STRETCH;
            (
                Rect::from_min_max(area.min, pos2(split, area.max.y)),
                Some(Rect::from_min_max(
                    pos2(split + COLUMN_GAP, area.min.y),
                    area.max,
                )),
            )
        } else {
            (area, None)
        };

        let mut opened = None;
        ui.scope_builder(UiBuilder::new().max_rect(content).id_salt("screen"), |ui| {
            ui.set_clip_rect(content.intersect(ui.clip_rect()));
            match &mut self.screen {
                Screen::Home(view) => opened = view.ui(ui),
                Screen::Tool(view) => {
                    let mut cx = ViewCx {
                        log: self.log.clone(),
                        title: &mut self.title,
                        restart: &mut self.restart,
                        update: &self.update,
                        media: &mut self.media,
                    };
                    view.ui(ui, &mut cx);
                }
            }
        });
        if let Some(rect) = log {
            ui.scope_builder(UiBuilder::new().max_rect(rect).id_salt("log"), |ui| {
                self.console.show(ui)
            });
        }

        if chrome.back {
            self.show_home();
        } else if let Some(pos) = opened {
            self.open_tool(&MENU[pos]);
        } else if open_updates {
            self.open_tool(&UPDATES);
        }
        if self.restart {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        paint::end_frame();
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Leaving the screen cancels its job and ends the processes it ran.
        self.screen = Screen::Home(HomeView::new());
        if self.restart {
            let _ = selfupdate::restart();
        }
    }
}
