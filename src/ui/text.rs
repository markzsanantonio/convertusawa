//! Text in egui, set in the theme's fonts: the same Windows font files the
//! painted text uses, registered with egui under their file names, and a
//! `FontSpec` turned into an egui `TextFormat` (size, weight axis, letter
//! spacing, capitals).

use std::collections::BTreeSet;
use std::sync::Arc;

use egui::epaint::text::{LayoutJob, TextFormat, VariationCoords};
use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId, Galley};

use crate::theme::fonts::{FontSpec, font_bytes, resolve};
use crate::theme::tokens::tk;

/// Faces every family falls back on for marks its own font lacks.
const FALLBACKS: [&str; 4] = ["seguisym.ttf", "segmdl2.ttf", "seguiemj.ttf", "segoeui.ttf"];

/// Registers the running theme's fonts with egui. The body font becomes the
/// proportional default and Consolas the monospace one.
pub fn install_fonts(ctx: &egui::Context) {
    let t = tk();
    let specs = [
        t.font_title,
        t.font_heading,
        t.font_label,
        t.font_button,
        t.font_body,
        t.font_mono,
        t.font_card_title,
        t.font_card_desc,
        t.font_tile,
        t.font_clock,
        t.font_day,
        t.font_bubble,
    ];
    let mut files: BTreeSet<&'static str> =
        specs.iter().map(|s| resolve(s.family, s.bold).0).collect();
    files.extend(["consola.ttf", "consolab.ttf"]);
    files.extend(FALLBACKS);

    let mut defs = FontDefinitions::default();
    let mut present = Vec::new();
    for file in files {
        if let Some(bytes) = font_bytes(file) {
            defs.font_data
                .insert(file.to_owned(), Arc::new(FontData::from_static(bytes)));
            present.push(file);
        }
    }
    let fallbacks: Vec<String> = FALLBACKS
        .iter()
        .filter(|f| present.contains(f))
        .map(|f| f.to_string())
        .collect();
    for file in &present {
        let mut chain = vec![file.to_string()];
        chain.extend(fallbacks.iter().filter(|f| *f != file).cloned());
        // egui's own fonts last, so nothing ever draws as a box.
        chain.extend(
            defs.families[&FontFamily::Proportional]
                .iter()
                .filter(|n| !n.ends_with(".ttf"))
                .cloned(),
        );
        defs.families
            .insert(FontFamily::Name((*file).into()), chain);
    }

    let body = resolve(t.font_body.family, false).0;
    if present.contains(&body) {
        defs.families
            .get_mut(&FontFamily::Proportional)
            .unwrap()
            .insert(0, body.to_owned());
    }
    if present.contains(&"consola.ttf") {
        defs.families
            .get_mut(&FontFamily::Monospace)
            .unwrap()
            .insert(0, "consola.ttf".to_owned());
    }
    ctx.set_fonts(defs);
}

fn family_for(spec: &FontSpec) -> (FontFamily, VariationCoords) {
    let (file, axes) = resolve(spec.family, spec.bold);
    let coords = match axes {
        Some((wght, wdth)) => VariationCoords::new([("wght", wght), ("wdth", wdth)]),
        None => VariationCoords::default(),
    };
    if font_bytes(file).is_some() {
        (FontFamily::Name(file.into()), coords)
    } else {
        (FontFamily::Proportional, coords)
    }
}

pub fn font_id(spec: &FontSpec) -> FontId {
    FontId::new(spec.px(), family_for(spec).0)
}

pub fn format(spec: &FontSpec, color: Color32) -> TextFormat {
    let (family, coords) = family_for(spec);
    TextFormat {
        font_id: FontId::new(spec.px(), family),
        extra_letter_spacing: spec.spacing,
        color,
        coords,
        valign: egui::Align::Center,
        ..Default::default()
    }
}

/// The text as the font token sets it - in capitals when it asks.
pub fn shown(spec: &FontSpec, text: &str) -> String {
    if spec.caps {
        text.to_uppercase()
    } else {
        text.to_owned()
    }
}

pub fn job(text: &str, spec: &FontSpec, color: Color32, wrap: Option<f32>) -> LayoutJob {
    let mut job = LayoutJob::single_section(shown(spec, text), format(spec, color));
    if let Some(w) = wrap {
        job.wrap.max_width = w;
    }
    job
}

pub fn galley(
    painter: &egui::Painter,
    text: &str,
    spec: &FontSpec,
    color: Color32,
    wrap: Option<f32>,
) -> Arc<Galley> {
    painter.layout_job(job(text, spec, color, wrap))
}

/// A label in a font token and colour, optionally wrapped to the width given.
pub fn label(ui: &mut egui::Ui, text: &str, spec: &FontSpec, color: Color32) -> egui::Response {
    ui.add(egui::Label::new(job(text, spec, color, None)).selectable(false))
}

/// A label that wraps to the space it is given.
pub fn wrapped(ui: &mut egui::Ui, text: &str, spec: &FontSpec, color: Color32) -> egui::Response {
    let w = ui.available_width();
    ui.add(
        egui::Label::new(job(text, spec, color, Some(w)))
            .wrap()
            .selectable(false),
    )
}
