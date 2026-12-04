//! The shared log console: a "Logs" card beside the content, with a busy bar
//! over it - drawn by the skin - that moves while something is running.
//!
//! Only the UI thread touches it; workers reach it through the app's log
//! channel, which the app drains into `write` each frame.

use std::collections::HashMap;
use std::sync::Arc;

use egui::epaint::text::{LayoutJob, TextFormat};
use egui::{Color32, FontFamily, FontId, Galley, Ui, vec2};

use super::paint;
use super::text;
use super::widgets::Panel;
use crate::engine::log_lines::{LogMsg, StepLine, StepState};
use crate::theme::color::Color;
use crate::theme::skins::skin;
use crate::theme::tokens::{
    FONT_SIZE_LOG_ICON, ICON_STEP_DONE, ICON_STEP_FAILED, ICON_STEP_RUNNING, ICON_STEP_SKIPPED,
    ICON_STEP_STARTED, ICON_STEP_STOPPED, LogTag, log_color, tk,
};

/// Step lines sit under the name of the file they belong to, indented to match.
const STEP_INDENT: &str = "  ";
const BUSY_TICK: f64 = 0.090;
/// Steps settle and the next one starts a moment later. Without a grace
/// period the busy bar would blink off and on between every file of a deploy.
const BUSY_GRACE: f64 = 0.8;
const BUSY_HEIGHT: f32 = 52.0;
/// Lines per laid-out block. Only the last block changes as text streams in,
/// so a long Gradle run is never laid out again whole.
const BLOCK_LINES: usize = 200;

/// How each step state is drawn: its mark and its colour class.
fn step_style(state: StepState) -> (char, LogTag) {
    match state {
        StepState::Running => (ICON_STEP_RUNNING, LogTag::Pending),
        StepState::Done => (ICON_STEP_DONE, LogTag::Success),
        StepState::Failed => (ICON_STEP_FAILED, LogTag::Error),
        StepState::Skipped => (ICON_STEP_SKIPPED, LogTag::Warning),
        StepState::Stopped => (ICON_STEP_STOPPED, LogTag::Action),
        StepState::Started => (ICON_STEP_STARTED, LogTag::Success),
    }
}

/// The colour class a plain line takes, from the bracket tag it starts with
/// (so a file named "ERROR.png" in a success line stays green).
pub fn tag_for(msg: &str) -> Option<LogTag> {
    let line = msg.trim_start();

    if line.starts_with('[') {
        let tag = line.split(']').next().unwrap_or("");
        return match tag.trim_start_matches('[') {
            "SUCCESS" => Some(LogTag::Success),
            "ERROR" | "FAILED" => Some(LogTag::Error),
            "WARNING" | "SKIPPED" => Some(LogTag::Warning),
            "UPDATE" | "INSTALL" | "START" | "STOP" | "SETUP" | "DOWNLOAD" | "CONVERT" => {
                Some(LogTag::Action)
            }
            _ => None,
        };
    }

    if line.starts_with("--- Finished") {
        return Some(LogTag::Success);
    }
    if line.starts_with("--- Cancelled") {
        return Some(LogTag::Warning);
    }
    if line.starts_with("===") {
        return Some(LogTag::Header);
    }
    None
}

/// A line of nothing but `=` - the rule above and below a run's headline.
fn is_rule(line: &str) -> bool {
    line.len() >= 3 && line.bytes().all(|b| b == b'=')
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SegKind {
    Text,
    /// A step mark, set in the icon font.
    Icon,
    /// A rule line, redrawn to the console's width so it never wraps.
    Rule,
}

#[derive(Clone, Debug)]
struct Seg {
    text: String,
    color: Color,
    kind: SegKind,
}

#[derive(Default)]
struct Block {
    segs: Vec<Seg>,
    lines: usize,
    galley: Option<(u32, Arc<Galley>)>,
}

impl Block {
    fn push(&mut self, text: String, color: Color, kind: SegKind) -> usize {
        self.lines += text.matches('\n').count();
        self.segs.push(Seg { text, color, kind });
        self.galley = None;
        self.segs.len() - 1
    }

    fn layout(&mut self, ctx: &egui::Context, width: f32) -> Arc<Galley> {
        let key = width.to_bits();
        if let Some((w, g)) = &self.galley
            && *w == key
        {
            return g.clone();
        }
        let t = tk();
        let icon_font = FontId::new(
            FONT_SIZE_LOG_ICON * 96.0 / 72.0,
            FontFamily::Name("segmdl2.ttf".into()),
        );
        let rule = if self.segs.iter().any(|s| s.kind == SegKind::Rule) {
            let mono = text::format(&t.font_mono, Color32::WHITE);
            let step =
                ctx.fonts_mut(|f| f.glyph_width(&mono.font_id, '=')) + mono.extra_letter_spacing;
            // A pixel short of the width, so rounding never pushes the last
            // `=` onto a row of its own.
            "=".repeat((((width - 1.0) / step.max(1.0)) as usize).max(3))
        } else {
            String::new()
        };
        let mut job = LayoutJob::default();
        let n = self.segs.len();
        for (i, s) in self.segs.iter().enumerate() {
            let mut fmt = text::format(&t.font_mono, s.color.to_egui());
            if s.kind == SegKind::Icon {
                fmt = TextFormat {
                    font_id: icon_font.clone(),
                    coords: Default::default(),
                    extra_letter_spacing: 0.0,
                    ..fmt
                };
            }
            let filled;
            let mut body = s.text.as_str();
            if s.kind == SegKind::Rule {
                filled = if s.text.ends_with('\n') {
                    format!("{rule}\n")
                } else {
                    rule.clone()
                };
                body = &filled;
            }
            // A trailing newline would lay out an empty last row; the next
            // block starts on its own row anyway.
            if i + 1 == n {
                body = body.strip_suffix('\n').unwrap_or(body);
            }
            if !body.is_empty() {
                job.append(body, 0.0, fmt);
            }
        }
        job.wrap.max_width = width;
        let g = ctx.fonts_mut(|f| f.layout_job(job));
        self.galley = Some((key, g.clone()));
        g
    }
}

/// Moves while work is under way and rests when it is not. It shows that
/// something is happening, not how far along.
#[derive(Default)]
struct BusyBar {
    busy: bool,
    since: f64,
    last_busy: f64,
}

impl BusyBar {
    fn set_busy(&mut self, busy: bool, now: f64) {
        if busy {
            self.last_busy = now;
            if !self.busy {
                self.busy = true;
                self.since = now;
            }
        } else if self.busy && now - self.last_busy > BUSY_GRACE {
            self.busy = false;
        }
    }

    fn tick(&self, now: f64) -> u64 {
        if self.busy {
            ((now - self.since) / BUSY_TICK) as u64
        } else {
            0
        }
    }
}

#[derive(Default)]
pub struct LogConsole {
    blocks: Vec<Block>,
    /// Step ids still running, with where their mark is, so it can be swapped
    /// for the outcome in place.
    steps: HashMap<u64, (usize, usize)>,
    busy: BusyBar,
}

impl LogConsole {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn write(&mut self, msg: LogMsg) {
        match msg {
            LogMsg::Text(s) => self.write_text(&s),
            LogMsg::Step(line) => self.write_step(line),
            LogMsg::Clear => self.clear(),
        }
    }

    /// A plain chunk, coloured by the bracket tag it carries.
    pub fn write_text(&mut self, msg: &str) {
        if msg.is_empty() {
            return;
        }
        let color = log_color(tag_for(msg));
        let block = self.tail();
        if !msg.split('\n').any(is_rule) {
            block.push(msg.to_owned(), color, SegKind::Text);
            return;
        }
        for piece in msg.split_inclusive('\n') {
            let kind = if is_rule(piece.trim_end_matches('\n')) {
                SegKind::Rule
            } else {
                SegKind::Text
            };
            block.push(piece.to_owned(), color, kind);
        }
    }

    fn tail(&mut self) -> &mut Block {
        let full = self.blocks.last().is_none_or(|b| {
            b.lines >= BLOCK_LINES && b.segs.last().is_some_and(|s| s.text.ends_with('\n'))
        });
        if full {
            self.blocks.push(Block::default());
        }
        self.blocks.last_mut().unwrap()
    }

    /// Writes a step line, or redraws the mark of one already written.
    fn write_step(&mut self, line: StepLine) {
        let (glyph, tag) = step_style(line.state);
        let color = log_color(Some(tag));
        if let Some(&(b, s)) = self.steps.get(&line.step_id) {
            if let Some(block) = self.blocks.get_mut(b)
                && let Some(seg) = block.segs.get_mut(s)
            {
                seg.text = glyph.to_string();
                seg.color = color;
                block.galley = None;
            }
        } else {
            let plain = log_color(None);
            let block = self.tail();
            block.push(STEP_INDENT.to_owned(), plain, SegKind::Text);
            let at = block.push(glyph.to_string(), color, SegKind::Icon);
            // An outcome line is the verdict, so all of it takes the colour.
            block.push(
                format!(" {}\n", line.text),
                if line.outcome { color } else { plain },
                SegKind::Text,
            );
            let b = self.blocks.len() - 1;
            self.steps.insert(line.step_id, (b, at));
        }
        if line.state != StepState::Running {
            self.steps.remove(&line.step_id);
        }
    }

    pub fn has_running_steps(&self) -> bool {
        !self.steps.is_empty()
    }

    pub fn clear(&mut self) {
        self.steps.clear();
        self.blocks.clear();
    }

    pub fn set_busy(&mut self, ctx: &egui::Context, busy: bool) {
        let now = ctx.input(|i| i.time);
        self.busy.set_busy(busy, now);
        if self.busy.busy {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(BUSY_TICK));
        }
    }

    /// The whole text, for tests and copying.
    pub fn text(&self) -> String {
        self.blocks
            .iter()
            .flat_map(|b| b.segs.iter().map(|s| s.text.as_str()))
            .collect()
    }

    pub fn show(&mut self, ui: &mut Ui) {
        let mut panel = Panel::new().title("Logs").fill_height(true);
        panel.padding = 20.0;
        panel.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            let now = ui.input(|i| i.time);
            let (busy, tick) = (self.busy.busy, self.busy.tick(now));
            let (rect, _) = ui.allocate_exact_size(
                vec2(ui.available_width(), BUSY_HEIGHT),
                egui::Sense::hover(),
            );
            paint::paint(ui.painter(), rect, ("busy", busy, tick), |c| {
                skin().paint_busy(c, rect.width() as f64, BUSY_HEIGHT as f64, busy, tick)
            });

            egui::ScrollArea::vertical()
                .id_salt("log-console")
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let width = (ui.available_width() - 4.0).max(40.0).floor();
                    for block in &mut self.blocks {
                        let g = block.layout(ui.ctx(), width);
                        ui.add(egui::Label::new(g).selectable(true));
                    }
                });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(id: u64, state: StepState, outcome: bool) -> LogMsg {
        LogMsg::Step(StepLine {
            step_id: id,
            text: "copy".into(),
            state,
            outcome,
        })
    }

    #[test]
    fn step_mark_is_rewritten_in_place() {
        let mut c = LogConsole::new();
        c.write(LogMsg::Text("[PUSH] a\n".into()));
        c.write(step(7, StepState::Running, false));
        c.write(LogMsg::Text("tail\n".into()));
        assert!(c.has_running_steps());
        c.write(step(7, StepState::Done, false));
        assert!(!c.has_running_steps());
        assert_eq!(
            c.text(),
            format!("[PUSH] a\n  {ICON_STEP_DONE} copy\ntail\n")
        );
        c.write(LogMsg::Clear);
        assert_eq!(c.text(), "");
    }

    #[test]
    fn rule_lines_fit_the_width() {
        let ctx = egui::Context::default();
        text::install_fonts(&ctx);
        let rule = "========================================";
        let mut c = LogConsole::new();
        c.write(LogMsg::Text(format!(
            "{rule}\nStarting cleanup\n{rule}\n\n"
        )));
        assert_eq!(c.text(), format!("{rule}\nStarting cleanup\n{rule}\n\n"));
        let mut out = ctx.run_ui(Default::default(), |ui| {
            for width in [120.0, 233.0, 290.0, 600.0] {
                let g = c.blocks[0].layout(ui.ctx(), width);
                assert_eq!(g.rows.len(), 4, "a row wrapped at {width}px");
                let first = &g.rows[0];
                assert!(
                    first.rect().width() > width - 20.0,
                    "rule too short at {width}px"
                );
            }
        });
        out.textures_delta.clear();
    }

    #[test]
    fn tags_come_from_the_leading_bracket() {
        assert_eq!(tag_for("[SUCCESS] Saved ERROR.png"), Some(LogTag::Success));
        assert_eq!(tag_for("[ERROR] x: HTTP Error 403"), Some(LogTag::Error));
        assert_eq!(tag_for("[SKIPPED] x"), Some(LogTag::Warning));
        assert_eq!(tag_for("[DOWNLOAD] 3 to download"), Some(LogTag::Action));
        assert_eq!(tag_for("[INFO] Playlist"), None);
        assert_eq!(
            tag_for("--- Finished: 1 downloaded ---"),
            Some(LogTag::Success)
        );
        assert_eq!(tag_for("=== Starting ==="), Some(LogTag::Header));
        assert_eq!(tag_for("plain"), None);
    }
}
