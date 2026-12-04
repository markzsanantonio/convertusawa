//! Convert Images: pick files and folders (or drop them on the window), a
//! format, and where to save.

use std::path::PathBuf;

use egui::{Align, Layout, Ui, vec2};

use super::{Job, View, ViewCx, caption, column, folder_row, labelled_dropdown, note};
use crate::engine::images::{self, DEFAULT_QUALITY, Options, Target};
use crate::engine::paths::converted_dir;
use crate::engine::settings;
use crate::theme::tokens::{Icon, tk};
use crate::ui::text;
use crate::ui::widgets::{
    Dropdown, Panel, button_w, checkbox, ghost_button_w, glyph_button_sized, progress_bar,
};

const PAGE: &str = "images";
const LIST_HEIGHT: f32 = 150.0;

pub struct ImagesView {
    inputs: Vec<PathBuf>,
    target: Dropdown,
    quality: u8,
    recursive: bool,
    overwrite: bool,
    delete_originals: bool,
    out_dir: String,
    confirm_delete: bool,
    job: Job,
}

impl ImagesView {
    pub fn new(cx: &mut ViewCx) -> Self {
        let mut target = Dropdown::new(Target::ALL.iter().map(|t| t.label().to_owned()).collect());
        if let Some(saved) = settings::get_str(PAGE, "target") {
            target.set(&saved);
        }
        let out_dir = settings::get_str(PAGE, "out_dir")
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| converted_dir("images").display().to_string());

        cx.write("Add pictures or folders, pick a format and press Convert.\n");
        cx.write("Tip: you can drop files and folders straight onto the window.\n\n");

        ImagesView {
            inputs: Vec::new(),
            target,
            quality: settings::get_u64(PAGE, "quality", DEFAULT_QUALITY as u64).clamp(1, 100) as u8,
            recursive: settings::get_bool(PAGE, "recursive", true),
            overwrite: settings::get_bool(PAGE, "overwrite", false),
            delete_originals: false,
            out_dir,
            confirm_delete: false,
            job: Job::new(),
        }
    }

    fn add(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        for path in paths {
            if !self.inputs.contains(&path) {
                self.inputs.push(path);
            }
        }
    }

    fn target(&self) -> Target {
        Target::from_label(&self.target.get()).unwrap_or(Target::Png)
    }

    fn start(&mut self, ui: &Ui, cx: &mut ViewCx) {
        settings::set(PAGE, "out_dir", self.out_dir.clone());
        cx.clear_log();
        let opts = Options {
            target: self.target(),
            quality: self.quality,
            recursive: self.recursive,
            overwrite: self.overwrite,
            delete_originals: self.delete_originals,
            out_dir: PathBuf::from(self.out_dir.trim()),
        };
        let inputs = self.inputs.clone();
        let log = cx.log.clone();
        self.job.start(ui.ctx(), move |cancel, progress| {
            images::run(&inputs, &opts, &log, cancel, progress);
        });
    }

    fn sources(&mut self, ui: &mut Ui, busy: bool) {
        Panel::section(Some("Pictures")).show(ui, |ui| {
            ui.add_enabled_ui(!busy, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    if ghost_button_w(ui, "Add Files...", 120.0).clicked()
                        && let Some(files) = rfd::FileDialog::new()
                            .add_filter("Images", &images::READABLE)
                            .add_filter("All files", &["*"])
                            .pick_files()
                    {
                        self.add(files);
                    }
                    if ghost_button_w(ui, "Add Folder...", 120.0).clicked()
                        && let Some(dirs) = rfd::FileDialog::new().pick_folders()
                    {
                        self.add(dirs);
                    }
                    if ghost_button_w(ui, "Clear", 90.0).clicked() {
                        self.inputs.clear();
                    }
                });

                let t = tk();
                if self.inputs.is_empty() {
                    note(
                        ui,
                        "Nothing added yet - add files or folders, or drop them onto the window.",
                    );
                    return;
                }

                let mut remove = None;
                egui::ScrollArea::vertical()
                    .max_height(LIST_HEIGHT)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        for (i, path) in self.inputs.iter().enumerate() {
                            ui.horizontal(|ui| {
                                if glyph_button_sized(
                                    ui,
                                    Icon::Remove,
                                    "Remove from the list",
                                    26.0,
                                )
                                .clicked()
                                {
                                    remove = Some(i);
                                }
                                let kind = if path.is_dir() { "Folder" } else { "File" };
                                let line = format!("{kind}:  {}", path.display());
                                text::label(ui, &line, &t.font_body, t.color_text.to_egui());
                            });
                        }
                    });
                if let Some(i) = remove {
                    self.inputs.remove(i);
                }
            });
        });
    }

    fn options(&mut self, ui: &mut Ui, busy: bool) {
        Panel::section(Some("Convert to")).show(ui, |ui| {
            ui.add_enabled_ui(!busy, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    let w = column(ui, 2);
                    if let Some(picked) =
                        labelled_dropdown(ui, w, "Format", &mut self.target, "image-format")
                    {
                        settings::set(PAGE, "target", picked);
                    }

                    let uses_quality = self.target().uses_quality();
                    ui.allocate_ui_with_layout(vec2(w, 0.0), Layout::top_down(Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        caption(
                            ui,
                            if uses_quality {
                                "Quality"
                            } else {
                                "Quality (JPEG and WebP only)"
                            },
                        );
                        ui.add_enabled_ui(uses_quality, |ui| {
                            ui.spacing_mut().slider_width = w - 60.0;
                            let slider = ui.add(egui::Slider::new(&mut self.quality, 1..=100));
                            if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
                                settings::set(PAGE, "quality", self.quality as u64);
                            }
                        });
                    });
                });

                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 24.0;
                    if checkbox(ui, &mut self.recursive, "Include subfolders").changed() {
                        settings::set(PAGE, "recursive", self.recursive);
                    }
                    if checkbox(ui, &mut self.overwrite, "Overwrite existing files").changed() {
                        settings::set(PAGE, "overwrite", self.overwrite);
                    }
                    checkbox(
                        ui,
                        &mut self.delete_originals,
                        "Delete originals after converting",
                    );
                });

                folder_row(ui, "Save to", &mut self.out_dir);
            });
        });
    }

    fn confirm(&mut self, ui: &Ui, cx: &mut ViewCx) {
        let t = tk();
        let mut go = false;
        let modal = egui::Modal::new(egui::Id::unique("confirm-delete-originals")).show(ui.ctx(), |ui| {
            ui.set_width(420.0);
            ui.spacing_mut().item_spacing.y = 12.0;
            text::label(ui, "Delete the originals?", &t.font_card_title, t.color_text.to_egui());
            text::wrapped(
                ui,
                "Each original is deleted once it has been converted successfully. This cannot be undone.",
                &t.font_body,
                t.color_text.to_egui(),
            );
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                go = button_w(ui, "Convert and delete", 180.0).clicked();
                if ghost_button_w(ui, "Cancel", 100.0).clicked() {
                    self.confirm_delete = false;
                }
            });
        });

        if modal.should_close() {
            self.confirm_delete = false;
        }
        if go {
            self.confirm_delete = false;
            self.start(ui, cx);
        }
    }
}

impl View for ImagesView {
    fn busy(&self) -> bool {
        self.job.running()
    }

    fn ui(&mut self, ui: &mut Ui, cx: &mut ViewCx) {
        let busy = self.job.running();

        if !busy {
            let dropped: Vec<PathBuf> = ui.ctx().input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .map(|f| f.path().to_path_buf())
                    .collect()
            });
            self.add(dropped);
        }

        Panel::new().fill_height(true).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 14.0;
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 14.0;
                self.sources(ui, busy);
                self.options(ui, busy);

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    if busy {
                        let label = if self.job.cancelling() { "Cancelling..." } else { "Cancel" };
                        if ghost_button_w(ui, label, ui.available_width()).clicked() {
                            self.job.cancel();
                        }
                    } else {
                        let ready = !self.inputs.is_empty() && !self.out_dir.trim().is_empty();
                        let w = ui.available_width();
                        let clicked = ui.add_enabled_ui(ready, |ui| button_w(ui, "Convert", w)).inner.clicked();
                        if clicked {
                            if self.delete_originals {
                                self.confirm_delete = true;
                            } else {
                                self.start(ui, cx);
                            }
                        }
                    }
                });

                if self.job.started() {
                    let info = self.job.poll(ui);
                    progress_bar(ui, info.fraction, &info.status);
                }

                note(ui, "Photo details (EXIF - camera, date, location) are not copied into converted files. Rotation is applied to the pixels.");
            });
        });

        if self.confirm_delete {
            self.confirm(ui, cx);
        }
    }
}
