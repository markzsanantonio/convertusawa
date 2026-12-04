//! What the Music Player and Video Player share: the files found in the
//! library folders (scanned on a thread, only reading what is new), the
//! search box, the sort order and the folder list.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crossbeam_channel::Receiver;
use egui::{Color32, Rect, TextureHandle, TextureOptions, Ui, pos2, vec2};

use super::caption;
use super::youtube::Kind;
use crate::engine::media::{self, MediaItem, MediaKind, Picture, ScanMsg};
use crate::engine::settings;
use crate::engine::utilities::{Event, open_folder};
use crate::theme::fonts::FontSpec;
use crate::theme::skins::skin;
use crate::theme::tokens::{Icon, tk};
use crate::ui::paint::{self, local};
use crate::ui::text;
use crate::ui::widgets::{Dropdown, Panel, ghost_button_w, glyph_button, input};

pub struct Entry {
    pub item: MediaItem,
    pub thumb: Option<TextureHandle>,
}

/// A folder as the list shows it, with how many files are inside (at any
/// depth).
pub struct FolderRow {
    pub path: PathBuf,
    pub name: String,
    pub count: usize,
}

/// One line of the list.
pub enum Row {
    Folder(FolderRow),
    Item(usize),
}

pub struct Library {
    pub kind: MediaKind,
    pub entries: Vec<Entry>,
    /// Folders the user added, besides the YouTube save folder.
    custom: Vec<PathBuf>,
    rx: Option<Receiver<ScanMsg>>,
    cancel: Arc<Event>,
    pub search: String,
    sort: Dropdown,
    pub show_folders: bool,
    /// The folders opened, outermost first; empty is the top of the library.
    trail: Vec<PathBuf>,
}

impl Library {
    pub fn new(kind: MediaKind) -> Self {
        let custom = settings::get(page(kind), "folders")
            .and_then(|v| {
                v.as_array().map(|a| {
                    a.iter()
                        .filter_map(|s| s.as_str().map(PathBuf::from))
                        .collect()
                })
            })
            .unwrap_or_default();
        let mut sort = Dropdown::new(sorts(kind).iter().map(|s| s.to_string()).collect());
        if let Some(saved) = settings::get_str(page(kind), "sort") {
            sort.set(&saved);
        }

        Library {
            kind,
            entries: Vec::new(),
            custom,
            rx: None,
            cancel: Arc::new(Event::new()),
            search: String::new(),
            sort,
            show_folders: false,
            trail: Vec::new(),
        }
    }

    /// The folder being shown, or None at the top of the library.
    pub fn location(&self) -> Option<&Path> {
        self.trail.last().map(PathBuf::as_path)
    }

    pub fn enter(&mut self, folder: PathBuf) {
        self.search.clear();
        self.trail.push(folder);
    }

    pub fn go_up(&mut self) {
        self.trail.pop();
    }

    /// "Nostalgia > Live", for the line over the list.
    pub fn trail_names(&self) -> String {
        self.trail
            .iter()
            .map(|p| folder_label(p))
            .collect::<Vec<_>>()
            .join("  \u{203a}  ")
    }

    /// What the list shows. A search looks through everything; otherwise
    /// it is the current folder's subfolders, then the files right in it. At
    /// the top that is the save folder's contents plus each added folder.
    pub fn browse(&self) -> Vec<Row> {
        let shown = self.visible();
        if !self.search.trim().is_empty() {
            return shown.into_iter().map(Row::Item).collect();
        }

        let roots = self.folders();
        let (base, top) = match self.location() {
            Some(l) => (l.to_path_buf(), false),
            None => (roots[0].clone(), true),
        };
        let mut folders: Vec<FolderRow> = Vec::new();
        let mut items = Vec::new();

        for i in shown {
            let path = &self.entries[i].item.path;
            let folder = if path.parent() == Some(base.as_path()) {
                items.push(i);
                continue;
            } else if let Ok(rel) = path.strip_prefix(&base) {
                rel.components().next().map(|c| base.join(c))
            } else if top {
                roots[1..].iter().find(|r| path.starts_with(r)).cloned()
            } else {
                None
            };

            if let Some(folder) = folder {
                match folders.iter_mut().find(|f| f.path == folder) {
                    Some(f) => f.count += 1,
                    None => folders.push(FolderRow {
                        name: folder_label(&folder),
                        path: folder,
                        count: 1,
                    }),
                }
            }
        }

        folders.sort_by_cached_key(|f| f.name.to_lowercase());
        folders
            .into_iter()
            .map(Row::Folder)
            .chain(items.into_iter().map(Row::Item))
            .collect()
    }

    /// Every file in `folder` (at any depth), or in the whole library for
    /// None, in the order the list uses.
    pub fn paths_under(&self, folder: Option<&Path>) -> Vec<PathBuf> {
        self.visible()
            .into_iter()
            .map(|i| &self.entries[i].item.path)
            .filter(|p| folder.is_none_or(|f| p.starts_with(f)))
            .cloned()
            .collect()
    }

    /// The YouTube page's save folder, which is always in the library.
    pub fn save_folder(&self) -> PathBuf {
        match self.kind {
            MediaKind::Audio => Kind::Audio.save_folder(),
            MediaKind::Video => Kind::Video.save_folder(),
        }
    }

    pub fn folders(&self) -> Vec<PathBuf> {
        let mut all = vec![self.save_folder()];
        all.extend(self.custom.iter().cloned());
        all
    }

    pub fn scanning(&self) -> bool {
        self.rx.is_some()
    }

    /// Looks through the folders again; only new or changed files are read.
    pub fn refresh(&mut self, ctx: &egui::Context) {
        self.cancel.set();
        self.cancel = Arc::new(Event::new());

        let (tx, rx) = crossbeam_channel::unbounded();
        self.rx = Some(rx);
        let known: HashMap<PathBuf, SystemTime> = self
            .entries
            .iter()
            .map(|e| (e.item.path.clone(), e.item.modified))
            .collect();
        let (kind, folders, cancel, ctx) =
            (self.kind, self.folders(), self.cancel.clone(), ctx.clone());

        std::thread::spawn(move || {
            media::scan(kind, &folders, &known, &tx, &cancel);
            drop(tx);
            ctx.request_repaint();
        });
    }

    /// Takes in what the scan has found so far.
    pub fn pump(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.rx else {
            return;
        };
        let mut done = false;

        loop {
            match rx.try_recv() {
                Ok(ScanMsg::Found(paths)) => {
                    let found: std::collections::HashSet<PathBuf> = paths.into_iter().collect();
                    self.entries.retain(|e| found.contains(&e.item.path));
                }
                Ok(ScanMsg::Item(item)) => {
                    let thumb = item.thumb.as_deref().map(|p| texture(ctx, &item.path, p));
                    let entry = Entry { item: *item, thumb };
                    match self
                        .entries
                        .iter_mut()
                        .find(|e| e.item.path == entry.item.path)
                    {
                        Some(old) => *old = entry,
                        None => self.entries.push(entry),
                    }
                }
                Ok(ScanMsg::Done) => {
                    done = true;
                    break;
                }
                Err(crossbeam_channel::TryRecvError::Empty) => break,
                Err(crossbeam_channel::TryRecvError::Disconnected) => {
                    done = true;
                    break;
                }
            }
        }

        if done {
            self.rx = None;
        } else {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    pub fn find(&self, path: &Path) -> Option<&Entry> {
        self.entries.iter().find(|e| e.item.path == path)
    }

    /// The entries the search lets through, in the chosen order.
    pub fn visible(&self) -> Vec<usize> {
        let needle = self.search.trim().to_lowercase();
        let mut shown: Vec<usize> = (0..self.entries.len())
            .filter(|&i| {
                if needle.is_empty() {
                    return true;
                }
                let it = &self.entries[i].item;
                [
                    Some(it.title.as_str()),
                    it.artist.as_deref(),
                    it.album.as_deref(),
                    Some(it.file_name().as_str()),
                ]
                .iter()
                .flatten()
                .any(|s| s.to_lowercase().contains(&needle))
            })
            .collect();

        let items: Vec<&MediaItem> = self.entries.iter().map(|e| &e.item).collect();
        let lower = |s: &str| s.to_lowercase();
        match self.sort.get().as_str() {
            "Title" => shown.sort_by_cached_key(|&i| lower(&items[i].title)),
            "Artist" => shown.sort_by_cached_key(|&i| {
                (
                    items[i]
                        .artist
                        .as_deref()
                        .map(lower)
                        .unwrap_or_else(|| "\u{10ffff}".into()),
                    lower(&items[i].title),
                )
            }),
            "Largest" => shown.sort_by_key(|&i| std::cmp::Reverse(items[i].size)),
            _ => shown.sort_by_key(|&i| std::cmp::Reverse(items[i].modified)),
        }
        shown
    }

    /// Search, sort, Refresh and the Folders toggle on one line. Returns true
    /// when Refresh was pressed.
    pub fn toolbar(&mut self, ui: &mut Ui, id: &str) -> bool {
        let mut refresh = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let sort_w = 150.0;
            let search_w = (ui.available_width() - sort_w - 2.0 * (38.0 + 10.0) - 10.0).max(120.0);
            input(ui, &mut self.search, "Search", Some(search_w));
            if let Some(picked) = self.sort.show(ui, format!("{id}-sort"), Some(sort_w)) {
                settings::set(page(self.kind), "sort", picked);
            }
            let tip = if self.scanning() {
                "Looking for files..."
            } else {
                "Look for new files"
            };
            refresh = glyph_button(ui, Icon::Sync, tip).clicked();
            let tip = if self.show_folders {
                "Hide the library folders"
            } else {
                "Library folders"
            };
            if glyph_button(ui, Icon::Folder, tip).clicked() {
                self.show_folders = !self.show_folders;
            }
        });
        refresh
    }

    /// The folder list with Add / Remove. Returns true when it changed.
    pub fn folders_panel(&mut self, ui: &mut Ui) -> bool {
        let t = tk();
        let mut changed = false;
        Panel::section(Some("Library folders")).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            let mut remove = None;
            let rows: Vec<(PathBuf, bool)> = std::iter::once((self.save_folder(), false))
                .chain(self.custom.iter().map(|p| (p.clone(), true)))
                .collect();

            for (i, (folder, removable)) in rows.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let w = ui.available_width() - 2.0 * (38.0 + 8.0);
                    let (rect, _) = ui.allocate_exact_size(vec2(w, 38.0), egui::Sense::hover());
                    let note = if *removable {
                        ""
                    } else {
                        "  (YouTube save folder)"
                    };
                    let line = format!("{}{note}", folder.display());
                    one_line(ui, rect, &line, &t.font_body, t.color_text.to_egui());
                    if glyph_button(ui, Icon::Folder, "Open this folder").clicked() {
                        let _ = std::fs::create_dir_all(folder);
                        open_folder(folder);
                    }
                    if *removable {
                        if glyph_button(ui, Icon::Remove, "Take this folder out of the library")
                            .clicked()
                        {
                            remove = Some(i - 1);
                        }
                    } else {
                        ui.add_space(38.0);
                    }
                });
            }

            if let Some(i) = remove {
                self.custom.remove(i);
                changed = true;
            }
            if ghost_button_w(ui, "Add Folder...", 140.0).clicked()
                && let Some(dir) = rfd::FileDialog::new().pick_folder()
                && !self.folders().contains(&dir)
            {
                self.custom.push(dir);
                changed = true;
            }
        });

        if changed {
            let list: Vec<String> = self
                .custom
                .iter()
                .map(|p| p.display().to_string())
                .collect();
            settings::set(page(self.kind), "folders", list);
        }
        changed
    }

    /// The line over the list: "24 songs", or how the scan is going.
    pub fn summary(&self, ui: &mut Ui, noun: &str) {
        let n = self.entries.len();
        let plural = if n == 1 { "" } else { "s" };
        let line = if self.scanning() {
            format!("Looking for files... {n} {noun}{plural} so far")
        } else {
            format!("{n} {noun}{plural}")
        };
        caption(ui, &line);
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        self.cancel.set();
    }
}

/// A folder's own name - or the whole path for a drive's root.
fn folder_label(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn page(kind: MediaKind) -> &'static str {
    match kind {
        MediaKind::Audio => "music_player",
        MediaKind::Video => "video_player",
    }
}

fn sorts(kind: MediaKind) -> &'static [&'static str] {
    match kind {
        MediaKind::Audio => &["Recently added", "Title", "Artist"],
        MediaKind::Video => &["Recently added", "Title", "Largest"],
    }
}

pub fn texture(ctx: &egui::Context, path: &Path, pic: &Picture) -> TextureHandle {
    let image = egui::ColorImage::from_rgba_unmultiplied(
        [pic.width as usize, pic.height as usize],
        &pic.rgba,
    );
    ctx.load_texture(
        format!("media-{}", path.display()),
        image,
        TextureOptions::LINEAR,
    )
}

/// Draws `tex` filling `rect`, cropped to its shape and rounded - or, with no
/// picture, the skin's key with `icon` on it.
pub fn picture(ui: &Ui, rect: Rect, tex: Option<&TextureHandle>, icon: Icon, radius: f32) {
    match tex {
        Some(tex) => {
            let size = tex.resolution_vec2();
            let (want, have) = (rect.width() / rect.height(), size.x / size.y);
            let uv = if have > want {
                let w = want / have;
                Rect::from_min_max(pos2((1.0 - w) / 2.0, 0.0), pos2((1.0 + w) / 2.0, 1.0))
            } else {
                let h = have / want;
                Rect::from_min_max(pos2(0.0, (1.0 - h) / 2.0), pos2(1.0, (1.0 + h) / 2.0))
            };
            egui::Image::new(egui::load::SizedTexture::from_handle(tex))
                .uv(uv)
                .corner_radius(radius)
                .paint_at(ui, rect);
        }
        None => {
            let (w, h) = (rect.width(), rect.height());
            paint::paint(ui.painter(), rect, ("media-placeholder", icon), |c| {
                skin().paint_glyph_button(c, local(0.0, 0.0, w, h), icon, false, false, true)
            });
        }
    }
}

/// One line of text in `rect`, cut short with an ellipsis if it runs over.
pub fn one_line(ui: &Ui, rect: Rect, line: &str, spec: &FontSpec, color: Color32) {
    let mut job = text::job(line, spec, color, Some(rect.width()));
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('\u{2026}');
    let galley = ui.painter().layout_job(job);
    let pos = pos2(rect.min.x, rect.center().y - galley.size().y / 2.0);
    ui.painter()
        .with_clip_rect(rect.expand(2.0))
        .galley(pos, galley, color);
}
