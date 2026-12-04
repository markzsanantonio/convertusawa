//! Check Updates: the app's own version against the latest GitHub release,
//! and the downloaders (yt-dlp, Deno, FFmpeg) the YouTube pages run on.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use egui::Ui;

use super::{Job, UpdateState, View, ViewCx, check_for_update, note};
use crate::engine::selfupdate;
use crate::engine::tools::{self, ToolStatus};
use crate::engine::utilities::put_line;
use crate::theme::tokens::tk;
use crate::ui::text;
use crate::ui::widgets::{Panel, button_w, ghost_button_w, progress_bar};

pub struct UpdatesView {
    status: Arc<Mutex<Option<ToolStatus>>>,
    was_busy: bool,
    restart_ready: Arc<AtomicBool>,
    job: Job,
}

impl UpdatesView {
    pub fn new(cx: &mut ViewCx) -> Self {
        cx.write(format!(
            "Convertusawa v{} - updates come from github.com/{}.\n\n",
            selfupdate::current_version(),
            selfupdate::REPO
        ));
        let view = UpdatesView {
            status: Arc::new(Mutex::new(None)),
            was_busy: false,
            restart_ready: Arc::new(AtomicBool::new(false)),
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

    fn app_section(&mut self, ui: &mut Ui, cx: &mut ViewCx, busy: bool) {
        let t = tk();
        let state = cx.update.lock().unwrap().clone();
        Panel::section(Some("Convertusawa")).show(ui, |ui| {
            let line = match &state {
                UpdateState::Checking => "Checking for a newer version...".to_owned(),
                UpdateState::UpToDate => format!(
                    "v{} - you have the latest version.",
                    selfupdate::current_version()
                ),
                UpdateState::Available(v) => format!(
                    "v{v} is available (you have v{}).",
                    selfupdate::current_version()
                ),
                UpdateState::Failed(e) => format!("Could not check for updates: {e}"),
            };
            let color = match state {
                UpdateState::Available(_) => t.color_accent,
                UpdateState::Failed(_) => t.color_warning,
                _ => t.color_text,
            };
            text::wrapped(ui, &line, &t.font_body, color.to_egui());

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.add_enabled_ui(!busy, |ui| {
                    if let UpdateState::Available(version) = &state
                        && button_w(ui, &format!("Update to v{version} and restart"), 260.0)
                            .clicked()
                    {
                        let (version, log, ready) =
                            (version.clone(), cx.log.clone(), self.restart_ready.clone());
                        cx.clear_log();
                        self.job.start(
                            ui.ctx(),
                            move |cancel, progress| match selfupdate::install(
                                &version, &log, cancel, progress,
                            ) {
                                Ok(()) => {
                                    put_line(
                                        &log,
                                        format!("[SUCCESS] Updated to v{version} - restarting..."),
                                    );
                                    progress.set(Some(1.0), "Restarting...");
                                    ready.store(true, Ordering::SeqCst);
                                }
                                Err(e) => {
                                    put_line(&log, format!("[ERROR] Update failed: {e}"));
                                    progress.set(Some(1.0), "Update failed");
                                }
                            },
                        );
                    }
                    let checking = state == UpdateState::Checking;
                    if ui
                        .add_enabled_ui(!checking, |ui| ghost_button_w(ui, "Check again", 130.0))
                        .inner
                        .clicked()
                    {
                        check_for_update(cx.update, ui.ctx());
                    }
                });
            });
        });
    }

    fn tools_section(&mut self, ui: &mut Ui, cx: &mut ViewCx, busy: bool) {
        let t = tk();
        let status = self.status.lock().unwrap().clone();
        Panel::section(Some("Downloaders")).show(ui, |ui| {
            let Some(status) = status else {
                text::label(
                    ui,
                    "Checking what is installed...",
                    &t.font_body,
                    t.color_text_muted.to_egui(),
                );
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(250));
                return;
            };

            let row = |ui: &mut Ui, name: &str, value: Option<String>| {
                let (line, color) = match value {
                    Some(v) => (format!("{name}:  {v}"), t.color_text),
                    None => (format!("{name}:  not installed"), t.color_warning),
                };
                text::label(ui, &line, &t.font_body, color.to_egui());
            };
            row(ui, "yt-dlp", status.ytdlp.clone());
            row(ui, "Deno", status.deno.clone());
            row(
                ui,
                "FFmpeg",
                status
                    .ffmpeg
                    .as_ref()
                    .map(|(dir, v)| format!("{v}  ({})", dir.display())),
            );

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.add_enabled_ui(!busy, |ui| {
                    if button_w(ui, "Update yt-dlp and Deno", 210.0).clicked() {
                        let log = cx.log.clone();
                        cx.clear_log();
                        self.job.start(ui.ctx(), move |cancel, progress| {
                            let _ = std::fs::create_dir_all(crate::engine::paths::bin_dir());
                            match tools::update_downloaders(&log, cancel, progress) {
                                Ok(()) => progress.set(Some(1.0), "Up to date"),
                                Err(e) => {
                                    put_line(&log, format!("[ERROR] {e}"));
                                    progress.set(Some(1.0), "Update failed");
                                }
                            }
                        });
                    }

                    let label = if status.ffmpeg.is_some() {
                        "Reinstall FFmpeg"
                    } else {
                        "Install FFmpeg"
                    };
                    if ghost_button_w(ui, label, 160.0).clicked() {
                        let log = cx.log.clone();
                        cx.clear_log();
                        self.job.start(ui.ctx(), move |cancel, progress| {
                            let _ = std::fs::create_dir_all(crate::engine::paths::bin_dir());
                            match tools::install_ffmpeg(&log, cancel, progress) {
                                Ok(v) => {
                                    tools::set_custom_ffmpeg_dir(None);
                                    put_line(&log, format!("[SUCCESS] FFmpeg {v} installed."));
                                    progress.set(Some(1.0), "Installed");
                                }
                                Err(e) => {
                                    put_line(&log, format!("[ERROR] {e}"));
                                    progress.set(Some(1.0), "Install failed");
                                }
                            }
                        });
                    }
                });
            });
        });
    }
}

impl View for UpdatesView {
    fn busy(&self) -> bool {
        self.job.running()
    }

    fn ui(&mut self, ui: &mut Ui, cx: &mut ViewCx) {
        let busy = self.job.running();
        if self.was_busy && !busy {
            self.detect_tools();
        }
        self.was_busy = busy;

        if self.restart_ready.load(Ordering::SeqCst) {
            cx.request_restart();
        }
        if *cx.update.lock().unwrap() == UpdateState::Checking {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(250));
        }

        Panel::new().fill_height(true).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 14.0;
                self.app_section(ui, cx, busy);
                self.tools_section(ui, cx, busy);

                if busy && ghost_button_w(ui, if self.job.cancelling() { "Cancelling..." } else { "Cancel" }, ui.available_width()).clicked() {
                    self.job.cancel();
                }
                if self.job.started() {
                    let info = self.job.poll(ui);
                    progress_bar(ui, info.fraction, &info.status);
                }

                note(
                    ui,
                    "YouTube changes its site often; yt-dlp follows within days. The YouTube pages check for a new yt-dlp \
                     every 12 hours on their own - use the button above if downloads fail in between. New versions of this \
                     app are published as GitHub releases and installed from here.",
                );
            });
        });
    }
}
