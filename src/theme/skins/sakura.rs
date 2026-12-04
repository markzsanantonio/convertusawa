//! Sakura: cherry blossom pink on a blush canvas, after a soft anime profile
//! page - motifs only, no character is drawn. White cards float on a faint
//! pink shadow instead of an outline, actions are pink pills and round
//! buttons, and the window is sprinkled with petals, little plus signs and dot
//! grids. A port of skins/sakura.py.

use chrono::{DateTime, Local};

use super::{PanelKind, PanelStyle, Skin, WindowButton};
use crate::theme::canvas::{
    Brush, Canvas, Cap, Path, Pen, Point, Rect, RectExt, linear_gradient, pt, radial_gradient, rect,
};
use crate::theme::color::{Color, qc};
use crate::theme::fonts::{self, Align};
use crate::theme::pyrandom::PyRandom;
use crate::theme::shapes::{
    GLYPH_GRID, blossom_path, cross_mark, heart_path, outline, petal_path, puff_path, sparkle_path,
};
use crate::theme::tokens::{APP_NAME, Icon, tk};

// --- window ------------------------------------------------------------------

/// Same seed every run, so the petals do not blow about between launches.
const DECOR_SEED: u64 = 39;
const PETAL_COUNT: usize = 30;
const CROSS_COUNT: usize = 12;

pub struct Sakura;

fn pen(color: Color, width: f32, alpha: i32) -> Pen {
    outline(width, color, alpha)
}

fn rounded(r: Rect, rx: f64, ry: f64) -> Path {
    let mut path = Path::new();
    path.add_rounded_rect(r, rx, ry);
    path
}

fn ellipse(cx: f64, cy: f64, rx: f64, ry: f64) -> Path {
    let mut path = Path::new();
    path.add_ellipse_c(cx, cy, rx, ry);
    path
}

/// `QFontMetrics.horizontalAdvance` - whole pixels, as Qt's integer metrics.
fn advance(font: &fonts::FontSpec, text: &str) -> f64 {
    fonts::advance(font, text).round() as f64
}

/// A blurred-looking shadow: wide, faint strokes that stack up darkest at the
/// edge. Only what falls outside `path` is drawn, so a see-through card does
/// not show its own shadow through its face.
fn soft_shadow(c: &mut Canvas, path: &Path, spread: i32, alpha: i32, dy: f64, color: Color) {
    let shifted = path.translated(0.0, dy);
    let s = (spread + 2) as f64;
    let outside = Path::from_rect(shifted.bounding_rect().adjusted(-s, -s, s, s));

    c.save();
    c.clip_path(&outside.subtracted(path));
    for i in (1..=spread).step_by(2) {
        c.stroke_path(&shifted, &pen(color, (i * 2) as f32, alpha));
    }
    c.restore();
}

fn soft_shadow_accent(c: &mut Canvas, path: &Path, spread: i32, alpha: i32, dy: f64) {
    soft_shadow(c, path, spread, alpha, dy, tk().color_accent);
}

/// `_plus` - a little plus sign; `width` 0 means Python's `None`.
fn plus_with(c: &mut Canvas, cx: f64, cy: f64, r: f64, color: Color, alpha: i32, width: f32) {
    let width = if width != 0.0 {
        width
    } else {
        1.6f32.max((r * 0.55) as f32)
    };
    c.stroke_path(&cross_mark(cx, cy, r), &pen(color, width, alpha));
}

fn plus(c: &mut Canvas, cx: f64, cy: f64, r: f64) {
    plus_with(c, cx, cy, r, tk().color_primary, 255, 0.0);
}

#[allow(clippy::too_many_arguments)]
fn dot_grid_with(
    c: &mut Canvas,
    x: f64,
    y: f64,
    columns: i32,
    rows: i32,
    gap: f64,
    color: Color,
    alpha: i32,
) {
    let brush = qc(color, alpha);
    for row in 0..rows {
        for column in 0..columns {
            c.fill_path(
                &ellipse(x + column as f64 * gap, y + row as f64 * gap, 1.6, 1.6),
                brush,
            );
        }
    }
}

fn dot_grid(c: &mut Canvas, x: f64, y: f64, columns: i32, rows: i32) {
    dot_grid_with(c, x, y, columns, rows, 9.0, tk().color_tint_deep, 255);
}

/// A blossom with a pale heart - the house mark.
#[allow(clippy::too_many_arguments)]
fn blossom_with(
    c: &mut Canvas,
    cx: f64,
    cy: f64,
    r: f64,
    turn: f64,
    color: Color,
    alpha: i32,
    heart: Color,
) {
    c.fill_path(&blossom_path(cx, cy, r, turn), qc(color, alpha));
    c.fill_path(&ellipse(cx, cy, r * 0.22, r * 0.22), qc(heart, alpha));
}

fn blossom(c: &mut Canvas, cx: f64, cy: f64, r: f64, turn: f64) {
    let t = tk();
    blossom_with(c, cx, cy, r, turn, t.color_primary, 255, t.color_surface);
}

fn pink_fill_with(r: Rect, top: Color, bottom: Color) -> Brush {
    linear_gradient(r.top_left(), r.bottom_left(), &[(0.0, top), (1.0, bottom)])
}

fn pink_fill(r: Rect) -> Brush {
    pink_fill_with(r, tk().color_primary_hover, tk().color_primary)
}

/// A blush window that deepens a little towards the bottom, lit pink from
/// one corner and lavender from the other, and sprinkled with petals, plus
/// signs and dot grids.
fn draw_backdrop(p: &mut Canvas, body: Rect) {
    let t = tk();
    let path = Path::from_rect(body);

    let wash = linear_gradient(
        body.top_left(),
        body.bottom_left(),
        &[(0.0, t.color_canvas), (1.0, t.color_tint)],
    );
    p.fill_path(&path, wash);

    p.save();
    p.clip_path(&path);

    for (centre, radius, color, alpha) in [
        (
            body.top_right(),
            body.width() * 0.45,
            t.color_tint_deep,
            120,
        ),
        (
            body.bottom_left(),
            body.width() * 0.4,
            t.color_highlight,
            70,
        ),
    ] {
        let light = radial_gradient(
            centre,
            radius,
            &[(0.0, qc(color, alpha)), (1.0, qc(color, 0))],
        );
        p.fill_rect(body, light);
    }

    let mut rng = PyRandom::new(DECOR_SEED);
    let (left, top, w, h) = (body.left(), body.top(), body.width(), body.height());

    for _ in 0..3 {
        let x = left + w * rng.uniform(0.05, 0.9);
        let y = top + h * rng.uniform(0.08, 0.9);
        dot_grid(p, x, y, 4, 3);
    }

    for _ in 0..CROSS_COUNT {
        let x = left + w * rng.uniform(0.02, 0.98);
        let y = top + h * rng.uniform(0.04, 0.97);
        let r = rng.uniform(3.5, 8.0);
        let color = rng.choice(&[t.color_primary, t.color_tint_deep]);
        let alpha = rng.randint(150, 230) as i32;
        plus_with(p, x, y, r, color, alpha, 0.0);
    }

    for _ in 0..PETAL_COUNT {
        let color = rng.choice(&[t.color_primary, t.color_tint_deep, t.color_tint_deep]);
        let alpha = rng.randint(110, 200) as i32;
        let x = left + w * rng.uniform(0.01, 0.99);
        let y = top + h * rng.uniform(0.02, 0.98);
        let size = rng.uniform(7.0, 13.0);
        let angle = rng.uniform(0.0, 360.0);
        p.fill_path(&petal_path(x, y, size, angle), qc(color, alpha));
    }

    p.restore();
}

fn paint_title(c: &mut Canvas, panel: &PanelStyle, r: Rect) {
    let t = tk();
    let Some(title) = panel.title.as_deref() else {
        return;
    };
    let font = panel.title_font;
    let left = r.left() + panel.padding;
    let title_rect = rect(
        left,
        r.top() + 10.0,
        r.width(),
        super::PANEL_TITLE_HEIGHT - 4.0,
    );
    c.draw_text(title_rect, Align::LEFT, &font, t.color_text, title);

    let x = left + advance(&font, title) + 12.0;
    let size = 5.0f64.max(font.pt as f64 * 0.48);
    c.fill_path(
        &sparkle_path(x, title_rect.center().y, size),
        t.color_primary,
    );
}

/// A point on a one-segment path at parameter `t` - what
/// `QPainterPath.pointAtPercent` gives for a path made of a single curve.
fn cubic_at(p0: Point, p1: Point, p2: Point, p3: Point, t: f64) -> Point {
    let u = 1.0 - t;
    let a = u * u * u;
    let b = 3.0 * u * u * t;
    let c = 3.0 * u * t * t;
    let d = t * t * t;
    pt(
        a * p0.x + b * p1.x + c * p2.x + d * p3.x,
        a * p0.y + b * p1.y + c * p2.y + d * p3.y,
    )
}

fn quad_at(p0: Point, p1: Point, p2: Point, t: f64) -> Point {
    let u = 1.0 - t;
    pt(
        u * u * p0.x + 2.0 * u * t * p1.x + t * t * p2.x,
        u * u * p0.y + 2.0 * u * t * p1.y + t * t * p2.y,
    )
}

// --- icons -------------------------------------------------------------------
// Rounded line art on the 50 x 50 grid, in one ink - pink on a pale button,
// white on a pink tile.

const LINE: f32 = 4.2;

fn line(c: &mut Canvas, x1: f64, y1: f64, x2: f64, y2: f64, pen: &Pen) {
    c.draw_line(pt(x1, y1), pt(x2, y2), pen);
}

/// A framed picture: hills under a sun.
fn image(p: &mut Canvas, ink: Color) {
    let line_pen = pen(ink, LINE, 255);
    p.stroke_path(&rounded(rect(6.0, 9.0, 38.0, 32.0), 6.0, 6.0), &line_pen);
    let mut hills = Path::starting_at(9.0, 37.0);
    hills.line_to(19.0, 25.0);
    hills.line_to(27.0, 33.0);
    hills.line_to(32.0, 28.0);
    hills.line_to(41.0, 37.0);
    p.stroke_path(&hills, &line_pen);
    p.fill_path(&ellipse(33.0, 18.0, 4.0, 4.0), qc(ink, 255));
}

/// Two beamed notes.
fn music(p: &mut Canvas, ink: Color) {
    let line_pen = pen(ink, LINE, 255);
    line(p, 19.0, 36.0, 19.0, 11.0, &line_pen);
    line(p, 39.0, 32.0, 39.0, 7.0, &line_pen);
    let mut beam = Path::starting_at(19.0, 11.0);
    beam.line_to(39.0, 7.0);
    beam.line_to(39.0, 14.0);
    beam.line_to(19.0, 18.0);
    beam.close();
    p.fill_path(&beam, qc(ink, 255));
    p.stroke_path(&beam, &pen(ink, 2.0, 255));
    p.fill_path(&ellipse(13.5, 37.0, 6.5, 5.0), qc(ink, 255));
    p.fill_path(&ellipse(33.5, 33.0, 6.5, 5.0), qc(ink, 255));
}

/// A play mark on a rounded screen.
fn video(p: &mut Canvas, ink: Color) {
    let line_pen = pen(ink, LINE, 255);
    p.stroke_path(&rounded(rect(5.0, 10.0, 40.0, 30.0), 8.0, 8.0), &line_pen);
    let mut play = Path::new();
    play.add_polygon(&[pt(21.0, 18.0), pt(32.0, 25.0), pt(21.0, 32.0)]);
    p.fill_path(&play, qc(ink, 255));
    p.stroke_path(&play, &pen(ink, 2.5, 255));
}

fn folder(p: &mut Canvas, ink: Color) {
    let mut shape = Path::starting_at(6.0, 14.0);
    shape.line_to(19.0, 14.0);
    shape.line_to(23.0, 18.0);
    shape.line_to(44.0, 18.0);
    shape.line_to(44.0, 40.0);
    shape.line_to(6.0, 40.0);
    shape.close();
    p.stroke_path(&shape, &pen(ink, LINE, 255));
    p.fill_path(&heart_path(25.0, 31.0, 6.0), qc(ink, 255));
}

fn log(p: &mut Canvas, ink: Color) {
    let mut doc = Path::starting_at(10.0, 6.0);
    doc.line_to(29.0, 6.0);
    doc.line_to(40.0, 17.0);
    doc.line_to(40.0, 44.0);
    doc.line_to(10.0, 44.0);
    doc.close();
    let line_pen = pen(ink, LINE, 255);
    p.stroke_path(&doc, &line_pen);
    let mut fold = Path::new();
    fold.add_polygon(&[pt(29.0, 6.0), pt(29.0, 17.0), pt(40.0, 17.0)]);
    p.stroke_path(&fold, &line_pen);

    for (y, right) in [(25.0, 32.0), (32.0, 32.0)] {
        line(p, 17.0, y, right, y, &line_pen);
    }

    p.fill_path(&heart_path(21.0, 38.5, 6.0), qc(ink, 255));
}

fn back(p: &mut Canvas, ink: Color) {
    let line_pen = pen(ink, 6.0, 255);
    line(p, 38.0, 25.0, 12.0, 25.0, &line_pen);
    line(p, 12.0, 25.0, 24.0, 13.0, &line_pen);
    line(p, 12.0, 25.0, 24.0, 37.0, &line_pen);
}

/// A gear with rounded teeth.
fn settings(p: &mut Canvas, ink: Color) {
    use std::f64::consts::PI;
    let mut gear = Path::new();

    for i in 0..16 {
        let a = i as f64 * PI / 8.0 - PI / 16.0;
        let r = if i % 2 == 0 { 20.0 } else { 15.0 };
        let (x, y) = (25.0 + r * a.cos(), 25.0 + r * a.sin());

        if i == 0 {
            gear.move_to(x, y);
        } else {
            gear.line_to(x, y);
        }

        let a2 = a + PI / 8.0 * 0.6;
        gear.line_to(25.0 + r * a2.cos(), 25.0 + r * a2.sin());
    }

    gear.close();
    let line_pen = pen(ink, 4.6, 255);
    p.stroke_path(&gear, &line_pen);
    p.stroke_path(&ellipse(25.0, 25.0, 6.0, 6.0), &line_pen);
}

/// An arrow dropping into a tray - fetching the newest build.
fn update(p: &mut Canvas, ink: Color) {
    let line_pen = pen(ink, 5.5, 255);
    line(p, 25.0, 6.0, 25.0, 32.0, &line_pen);
    line(p, 14.0, 22.0, 25.0, 32.0, &line_pen);
    line(p, 36.0, 22.0, 25.0, 32.0, &line_pen);
    line(p, 6.0, 32.0, 6.0, 43.0, &line_pen);
    line(p, 6.0, 43.0, 44.0, 43.0, &line_pen);
    line(p, 44.0, 43.0, 44.0, 32.0, &line_pen);
}

fn sync(p: &mut Canvas, ink: Color) {
    let line_pen = pen(ink, 5.5, 255);
    let ring = rect(9.0, 9.0, 32.0, 32.0);
    p.draw_arc(ring, 30.0, 140.0, &line_pen);
    p.draw_arc(ring, 210.0, 140.0, &line_pen);
    // Arrowheads at the leading end of each arc.
    line(p, 10.2, 17.0, 9.0, 26.0, &line_pen);
    line(p, 10.2, 17.0, 18.0, 21.0, &line_pen);
    line(p, 39.8, 33.0, 41.0, 24.0, &line_pen);
    line(p, 39.8, 33.0, 32.0, 29.0, &line_pen);
}

fn add(p: &mut Canvas, ink: Color) {
    let line_pen = pen(ink, 6.0, 255);
    line(p, 25.0, 11.0, 25.0, 39.0, &line_pen);
    line(p, 11.0, 25.0, 39.0, 25.0, &line_pen);
}

fn remove(p: &mut Canvas, ink: Color) {
    let line_pen = pen(ink, 6.0, 255);
    line(p, 14.0, 14.0, 36.0, 36.0, &line_pen);
    line(p, 36.0, 14.0, 14.0, 36.0, &line_pen);
}

/// Over-ear headphones - the music player.
fn headphones(p: &mut Canvas, ink: Color) {
    let line_pen = pen(ink, LINE, 255);
    p.draw_arc(rect(8.0, 8.0, 34.0, 34.0), 0.0, 180.0, &line_pen);
    line(p, 8.0, 25.0, 8.0, 31.0, &line_pen);
    line(p, 42.0, 25.0, 42.0, 31.0, &line_pen);
    p.fill_path(
        &rounded(rect(5.0, 27.0, 11.0, 16.0), 4.0, 4.0),
        qc(ink, 255),
    );
    p.fill_path(
        &rounded(rect(34.0, 27.0, 11.0, 16.0), 4.0, 4.0),
        qc(ink, 255),
    );
}

/// A strip of film with a heart in the frame - the video player.
fn film(p: &mut Canvas, ink: Color) {
    let line_pen = pen(ink, LINE, 255);
    p.stroke_path(&rounded(rect(6.0, 7.0, 38.0, 36.0), 6.0, 6.0), &line_pen);
    line(p, 15.0, 7.0, 15.0, 43.0, &line_pen);
    line(p, 35.0, 7.0, 35.0, 43.0, &line_pen);
    for y in [14.0, 22.5, 31.0] {
        p.fill_path(&rounded(rect(8.5, y, 4.0, 4.5), 1.2, 1.2), qc(ink, 255));
        p.fill_path(&rounded(rect(37.5, y, 4.0, 4.5), 1.2, 1.2), qc(ink, 255));
    }
    p.fill_path(&heart_path(25.0, 26.0, 7.0), qc(ink, 255));
}

fn play(p: &mut Canvas, ink: Color) {
    let mut tri = Path::new();
    tri.add_polygon(&[pt(16.0, 10.0), pt(40.0, 25.0), pt(16.0, 40.0)]);
    p.fill_path(&tri, qc(ink, 255));
    p.stroke_path(&tri, &pen(ink, 3.5, 255));
}

fn pause(p: &mut Canvas, ink: Color) {
    p.fill_path(
        &rounded(rect(12.0, 10.0, 9.0, 30.0), 3.0, 3.0),
        qc(ink, 255),
    );
    p.fill_path(
        &rounded(rect(29.0, 10.0, 9.0, 30.0), 3.0, 3.0),
        qc(ink, 255),
    );
}

fn previous(p: &mut Canvas, ink: Color) {
    p.fill_path(
        &rounded(rect(10.0, 12.0, 5.5, 26.0), 2.0, 2.0),
        qc(ink, 255),
    );
    let mut tri = Path::new();
    tri.add_polygon(&[pt(39.0, 12.0), pt(19.0, 25.0), pt(39.0, 38.0)]);
    p.fill_path(&tri, qc(ink, 255));
    p.stroke_path(&tri, &pen(ink, 3.0, 255));
}

fn next(p: &mut Canvas, ink: Color) {
    p.fill_path(
        &rounded(rect(34.5, 12.0, 5.5, 26.0), 2.0, 2.0),
        qc(ink, 255),
    );
    let mut tri = Path::new();
    tri.add_polygon(&[pt(11.0, 12.0), pt(31.0, 25.0), pt(11.0, 38.0)]);
    p.fill_path(&tri, qc(ink, 255));
    p.stroke_path(&tri, &pen(ink, 3.0, 255));
}

/// An arrowhead at (x, y) pointing along (dx, dy).
fn arrow_head(p: &mut Canvas, x: f64, y: f64, dx: f64, dy: f64, size: f64, ink: Color) {
    let len = (dx * dx + dy * dy).sqrt();
    let (ux, uy) = (dx / len, dy / len);
    let (bx, by) = (x - ux * size, y - uy * size);
    let mut tri = Path::new();
    tri.add_polygon(&[
        pt(x, y),
        pt(bx - uy * size * 0.7, by + ux * size * 0.7),
        pt(bx + uy * size * 0.7, by - ux * size * 0.7),
    ]);
    p.fill_path(&tri, qc(ink, 255));
    p.stroke_path(&tri, &pen(ink, 2.0, 255));
}

fn shuffle(p: &mut Canvas, ink: Color) {
    let line_pen = pen(ink, LINE, 255);
    let mut a = Path::starting_at(6.0, 15.0);
    a.line_to(13.0, 15.0);
    a.cubic_to(25.0, 15.0, 25.0, 35.0, 37.0, 35.0);
    a.line_to(39.0, 35.0);
    p.stroke_path(&a, &line_pen);
    let mut b = Path::starting_at(6.0, 35.0);
    b.line_to(13.0, 35.0);
    b.cubic_to(25.0, 35.0, 25.0, 15.0, 37.0, 15.0);
    b.line_to(39.0, 15.0);
    p.stroke_path(&b, &line_pen);
    arrow_head(p, 45.0, 15.0, 1.0, 0.0, 8.0, ink);
    arrow_head(p, 45.0, 35.0, 1.0, 0.0, 8.0, ink);
}

fn repeat_loop(p: &mut Canvas, ink: Color) {
    let line_pen = pen(ink, LINE, 255);
    let mut top = Path::starting_at(8.0, 29.0);
    top.line_to(8.0, 23.0);
    top.quad_to(8.0, 14.0, 17.0, 14.0);
    top.line_to(37.0, 14.0);
    p.stroke_path(&top, &line_pen);
    let mut bottom = Path::starting_at(42.0, 21.0);
    bottom.line_to(42.0, 27.0);
    bottom.quad_to(42.0, 36.0, 33.0, 36.0);
    bottom.line_to(13.0, 36.0);
    p.stroke_path(&bottom, &line_pen);
    arrow_head(p, 44.0, 14.0, 1.0, 0.0, 8.0, ink);
    arrow_head(p, 6.0, 36.0, -1.0, 0.0, 8.0, ink);
}

fn repeat(p: &mut Canvas, ink: Color) {
    repeat_loop(p, ink);
}

/// The repeat loop with a 1 inside - the same track again.
fn repeat_one(p: &mut Canvas, ink: Color) {
    repeat_loop(p, ink);
    let one = pen(ink, 3.4, 255);
    line(p, 26.0, 20.0, 26.0, 31.0, &one);
    line(p, 26.0, 20.0, 22.5, 22.5, &one);
}

fn speaker(p: &mut Canvas, ink: Color) {
    let mut body = Path::new();
    body.add_polygon(&[
        pt(6.0, 19.0),
        pt(14.0, 19.0),
        pt(24.0, 10.0),
        pt(24.0, 40.0),
        pt(14.0, 31.0),
        pt(6.0, 31.0),
    ]);
    p.fill_path(&body, qc(ink, 255));
    p.stroke_path(&body, &pen(ink, 2.5, 255));
}

fn volume(p: &mut Canvas, ink: Color) {
    speaker(p, ink);
    let line_pen = pen(ink, 3.8, 255);
    p.draw_arc(rect(19.0, 17.0, 16.0, 16.0), -55.0, 110.0, &line_pen);
    p.draw_arc(rect(16.0, 10.0, 30.0, 30.0), -55.0, 110.0, &line_pen);
}

fn mute(p: &mut Canvas, ink: Color) {
    speaker(p, ink);
    let line_pen = pen(ink, 4.0, 255);
    line(p, 31.0, 19.0, 43.0, 31.0, &line_pen);
    line(p, 43.0, 19.0, 31.0, 31.0, &line_pen);
}

/// Draws `icon` scaled into `r`, in `ink`.
fn paint_glyph_ink(c: &mut Canvas, icon: Icon, r: Rect, ink: Color) {
    let draw: fn(&mut Canvas, Color) = match icon {
        Icon::Image => image,
        Icon::Music => music,
        Icon::Video => video,
        Icon::Folder => folder,
        Icon::Log => log,
        Icon::Back => back,
        Icon::Settings => settings,
        Icon::Update => update,
        Icon::Sync => sync,
        Icon::Add => add,
        Icon::Remove => remove,
        Icon::Headphones => headphones,
        Icon::Film => film,
        Icon::Play => play,
        Icon::Pause => pause,
        Icon::Previous => previous,
        Icon::Next => next,
        Icon::Shuffle => shuffle,
        Icon::Repeat => repeat,
        Icon::RepeatOne => repeat_one,
        Icon::Volume => volume,
        Icon::Mute => mute,
    };
    c.save();
    c.translate(r.left(), r.top());
    c.scale(r.width() / GLYPH_GRID, r.height() / GLYPH_GRID);
    draw(c, ink);
    c.restore();
}

/// The app icon as straight (not premultiplied) RGBA, `size` pixels square -
/// the window icon, and the frames of assets\app_icon.ico.
pub fn app_icon_rgba(size: u32) -> Vec<u8> {
    let mut c = Canvas::new(size as f32, size as f32, 1.0);
    paint_app_icon(&mut c, size as f64);
    let pixmap = c.into_pixmap();
    pixmap
        .pixels()
        .iter()
        .flat_map(|p| {
            let p = p.demultiply();
            [p.red(), p.green(), p.blue(), p.alpha()]
        })
        .collect()
}

/// The app icon: a pink blossom with a pale heart, turned a little, and a
/// sparkle beside it once there is room. Drawn on a transparent `size`
/// square - the window icon and the .exe's icon both come from here.
pub fn paint_app_icon(c: &mut Canvas, size: f64) {
    let t = tk();
    let r = size * 0.46;
    let (cx, cy) = (size * 0.5, size * 0.53);
    let bloom = blossom_path(cx, cy, r, 18.0);
    let fill = linear_gradient(
        pt(cx, cy - r),
        pt(cx, cy + r),
        &[(0.0, t.color_primary_hover), (1.0, t.color_primary_pressed)],
    );
    c.fill_path(&bloom, fill);
    c.stroke_path(
        &bloom,
        &pen(t.color_surface, (size / 40.0).max(1.0) as f32, 230),
    );
    c.fill_path(&ellipse(cx, cy, r * 0.26, r * 0.26), t.color_surface);
    c.fill_path(&ellipse(cx, cy, r * 0.12, r * 0.12), t.color_highlight);

    if size >= 32.0 {
        c.fill_path(
            &sparkle_path(size * 0.84, size * 0.14, size * 0.11),
            t.color_highlight,
        );
    }
}

impl Skin for Sakura {
    fn content_margins(&self) -> [f64; 4] {
        [24.0, 8.0, 24.0, 22.0]
    }

    fn banner_art(&self) -> &'static [&'static str] {
        &["banner_sakura.png"]
    }

    fn banner_text_width(&self) -> f64 {
        300.0
    }

    fn logo_size(&self) -> (f64, f64) {
        (40.0, 34.0)
    }

    fn paint_backdrop(&self, c: &mut Canvas, body: Rect) {
        draw_backdrop(c, body);
    }

    /// Round buttons: pale pink ones, and close a filled pink one with a white cross.
    fn paint_window_button(&self, c: &mut Canvas, kind: WindowButton, hover: bool, r: Rect) {
        let t = tk();
        let centre = r.center();
        let (x, y) = (centre.x, centre.y);

        if kind == WindowButton::Close {
            let fill = if hover {
                t.color_primary_pressed
            } else {
                t.color_primary
            };
            c.fill_path(&ellipse(x, y, 13.0, 13.0), fill);
            let cross = pen(t.color_on_primary, 2.2, 255);
            line(c, x - 4.5, y - 4.5, x + 4.5, y + 4.5, &cross);
            line(c, x + 4.5, y - 4.5, x - 4.5, y + 4.5, &cross);
            return;
        }

        c.fill_path(
            &ellipse(x, y, 13.0, 13.0),
            if hover {
                t.color_tint_deep
            } else {
                t.color_tint
            },
        );
        let mark = pen(t.color_accent, 2.2, 255);

        if kind == WindowButton::Min {
            line(c, x - 5.0, y + 0.5, x + 5.0, y + 0.5, &mark);
        } else {
            c.stroke_path(&rounded(rect(x - 4.5, y - 4.5, 9.0, 9.0), 2.5, 2.5), &mark);
        }
    }

    /// The app's mark: a blossom, with a plus sign twinkling beside it.
    fn paint_logo(&self, c: &mut Canvas, r: Rect) {
        blossom(c, r.left() + 16.0, r.center().y + 1.0, 14.0, 8.0);
        plus_with(
            c,
            r.right() - 6.0,
            r.top() + 7.0,
            4.0,
            tk().color_primary,
            255,
            2.0,
        );
    }

    // --- controls ------------------------------------------------------------

    /// A pale pink rounded square with a pink icon, deepening under the pointer.
    fn paint_glyph_button(
        &self,
        c: &mut Canvas,
        r: Rect,
        icon: Icon,
        hover: bool,
        down: bool,
        enabled: bool,
    ) {
        let t = tk();
        let mut face_rect = r.adjusted(2.0, 2.0, -2.0, -2.0);

        if down {
            face_rect = face_rect.translated(0.0, 1.0);
        }

        let radius = face_rect.width() * 0.3;
        let fill = if (hover || down) && enabled {
            t.color_tint_deep
        } else {
            t.color_tint
        };
        c.fill_path(&rounded(face_rect, radius, radius), fill);

        let glyph = face_rect.height() * 0.56;
        let centre = face_rect.center();
        self.paint_glyph(
            c,
            icon,
            rect(centre.x - glyph / 2.0, centre.y - glyph / 2.0, glyph, glyph),
        );
    }

    /// A rounded box that fills pink and takes a white tick.
    fn paint_checkbox(&self, c: &mut Canvas, bx: Rect, checked: bool, hover: bool, enabled: bool) {
        let t = tk();

        if checked {
            c.fill_path(&rounded(bx, 6.0, 6.0), pink_fill(bx));

            let mut tick = Path::new();
            tick.move_to(bx.left() + 5.0, bx.center().y + 0.5);
            tick.line_to(bx.left() + 8.5, bx.bottom() - 5.5);
            tick.line_to(bx.right() - 4.5, bx.top() + 5.5);
            c.stroke_path(&tick, &pen(t.color_on_primary, 2.4, 255));
            return;
        }

        let edge = if hover && enabled {
            t.color_accent
        } else {
            t.color_outline
        };
        let face = rounded(bx.adjusted(0.8, 0.8, -0.8, -0.8), 6.0, 6.0);
        c.draw_path(
            &face,
            Some(&pen(edge, 1.6, 255)),
            Some(t.color_surface.into()),
        );
    }

    /// A ring; the picked one is a pale pink disc with a pink dot, like a status light.
    fn paint_radio(&self, c: &mut Canvas, r: Rect, checked: bool, hover: bool) {
        let t = tk();
        let centre = r.center();
        let edge = if hover || checked {
            t.color_accent
        } else {
            t.color_outline
        };
        let fill = if checked {
            t.color_tint
        } else {
            t.color_surface
        };
        c.draw_path(
            &ellipse(centre.x, centre.y, 10.0, 10.0),
            Some(&pen(edge, 1.6, 255)),
            Some(fill.into()),
        );

        if checked {
            c.fill_path(&ellipse(centre.x, centre.y, 5.0, 5.0), t.color_primary);
        }
    }

    fn paint_chevron(&self, c: &mut Canvas, cx: f64, cy: f64) {
        let mut chevron = Path::new();
        chevron.move_to(cx - 5.0, cy - 2.5);
        chevron.line_to(cx, cy + 2.5);
        chevron.line_to(cx + 5.0, cy - 2.5);
        c.stroke_path(&chevron, &pen(tk().color_accent, 2.0, 255));
    }

    /// The card around a theme preview in Settings.
    fn paint_choice_frame(&self, c: &mut Canvas, r: Rect, checked: bool, hover: bool) {
        let t = tk();
        let face = rounded(r.adjusted(4.0, 3.0, -4.0, -8.0), 20.0, 20.0);
        soft_shadow_accent(c, &face, 8, 7, 3.0);
        c.fill_path(&face, t.color_surface);

        let edge = if checked {
            pen(t.color_primary, 2.4, 255)
        } else if hover {
            pen(t.color_tint_deep, 1.8, 255)
        } else {
            pen(t.color_outline, 1.2, 255)
        };
        c.stroke_path(&face, &edge);
    }

    /// The pop-up note after a save: a white pill edged in the outcome's colour.
    fn paint_toast(&self, c: &mut Canvas, r: Rect, tone: Color) {
        let t = tk();
        let face = rounded(r, r.height() / 2.0, r.height() / 2.0);
        soft_shadow(c, &face, 10, 9, 4.0, tone);
        c.fill_path(&face, t.color_surface);
        c.stroke_path(&face, &pen(tone, 2.0, 255));
        plus_with(
            c,
            r.right() - 16.0,
            r.top() + 12.0,
            3.5,
            t.color_primary,
            220,
            1.8,
        );
    }

    // --- panels --------------------------------------------------------------

    /// A soft card: white, rounded, edged in a pink hairline and lifted on a
    /// faint pink shadow - deeper under a whole screen than under a section in
    /// one. A title carries a little sparkle after it.
    fn paint_panel(&self, c: &mut Canvas, panel: &PanelStyle, r: Rect) {
        let t = tk();
        let path = rounded(r, panel.radius, panel.radius);

        match panel.kind {
            PanelKind::Panel => soft_shadow_accent(c, &path, 10, 6, 4.0),
            PanelKind::Section => soft_shadow_accent(c, &path, 6, 6, 2.0),
            PanelKind::List => {}
        }

        c.fill_path(&path, panel.fill);

        if panel.band != 0.0 {
            c.save();
            c.clip_path(&path);
            let top = r.bottom() - panel.band;
            c.fill_rect(
                rect(r.left(), top, r.width(), panel.band),
                qc(t.color_tint, 200),
            );
            c.restore();
        }

        if panel.line != 0.0 {
            c.stroke_path(&path, &pen(t.color_outline, panel.line, 255));
        }

        if panel.title.is_some() {
            paint_title(c, panel, r);
        }
    }

    // --- home ----------------------------------------------------------------

    /// A white rounded square with the icon on a pale pink disc; under the
    /// pointer it hops up, fills pink and the icon turns white. `lift` is how
    /// far it has hopped, in pixels.
    fn paint_tile(
        &self,
        c: &mut Canvas,
        base: Rect,
        lift: f64,
        hover: bool,
        icon: Icon,
        text: &str,
        width: f64,
        height: f64,
    ) {
        let t = tk();
        let tile = base.translated(0.0, -lift);
        let face = rounded(tile, 24.0, 24.0);
        soft_shadow_accent(c, &face, 8 + lift as i32, 8, 3.0 + lift);

        if hover {
            c.fill_path(&face, pink_fill(tile));
        } else {
            c.fill_path(&face, t.color_surface);
            c.stroke_path(&face, &pen(t.color_outline, t.outline_width, 255));
        }

        let centre = tile.center();
        let disc = if hover {
            qc(t.color_surface, 45)
        } else {
            t.color_tint
        };
        let r = tile.width() * 0.34;
        c.fill_path(&ellipse(centre.x, centre.y, r, r), disc);

        let twinkle = qc(
            if hover {
                t.color_surface
            } else {
                t.color_primary
            },
            230,
        );
        c.fill_path(
            &sparkle_path(tile.right() - 14.0, tile.top() + 14.0, 5.0),
            twinkle,
        );

        let ink = if hover {
            t.color_on_primary
        } else {
            t.color_accent
        };
        paint_glyph_ink(c, icon, tile.adjusted(23.0, 23.0, -23.0, -23.0), ink);

        let label = rect(
            0.0,
            base.bottom() + 12.0,
            width,
            height - base.bottom() - 12.0,
        );
        c.draw_text(
            label,
            Align::TOP_CENTER.wrapped(),
            &t.font_tile,
            t.color_text,
            text,
        );
    }

    /// The heading over the tiles between two plus signs, a dot grid in the corner.
    fn paint_tools_heading(&self, c: &mut Canvas, r: Rect, title: &str) {
        let t = tk();
        let font = t.font_heading;
        c.draw_text(
            rect(r.left(), r.top() + 8.0, r.width(), 38.0),
            Align::CENTER,
            &font,
            t.color_text,
            title,
        );

        let half = advance(&font, title) / 2.0;
        let centre = r.center().x;
        let top = r.top() + 27.0;
        plus(c, centre - half - 20.0, top, 5.5);
        c.fill_path(
            &sparkle_path(centre + half + 20.0, top, 7.0),
            t.color_highlight,
        );

        dot_grid(c, r.right() - 52.0, r.top() + 18.0, 4, 3);
    }

    /// The greeting: a pink "hello~" pill, a big pink clock, the day and the date.
    fn paint_banner(&self, c: &mut Canvas, r: Rect, now: &DateTime<Local>, band: f64) {
        let t = tk();
        let pill_font = t.font_bubble;
        let pill = rect(
            r.left() + 26.0,
            r.top() + 18.0,
            advance(&pill_font, "hello~") + 30.0,
            26.0,
        );
        c.fill_path(&rounded(pill, 13.0, 13.0), pink_fill(pill));
        c.draw_text(
            pill,
            Align::CENTER,
            &pill_font,
            t.color_on_primary,
            "hello~",
        );

        plus(c, pill.right() + 16.0, pill.top() + 6.0, 5.0);
        plus_with(
            c,
            pill.right() + 32.0,
            pill.top() + 19.0,
            3.0,
            t.color_tint_deep,
            255,
            0.0,
        );

        let clock = now.format("%H:%M").to_string();
        c.draw_text(
            rect(r.left() + 24.0, r.top() + 44.0, 270.0, 66.0),
            Align::LEFT,
            &t.font_clock,
            t.color_accent,
            &clock,
        );

        let day = now.format("%A").to_string();
        c.draw_text(
            rect(r.left() + 28.0, r.top() + 104.0, 270.0, 36.0),
            Align::LEFT,
            &t.font_day,
            t.color_text,
            &day,
        );

        let font = t.font_bubble;
        let text = format!("{}   \u{b7}   {APP_NAME} is ready", now.format("%B %d, %Y"));
        let band_rect = rect(r.left() + 30.0, r.bottom() - band, r.width() - 60.0, band);
        c.draw_text(band_rect, Align::LEFT, &font, t.color_text, &text);
        let x = band_rect.left() + advance(&font, &text) + 16.0;
        blossom(c, x, band_rect.center().y, 8.0, 12.0);
    }

    /// A little picture in a rounded frame: a lavender-to-pink sky with soft
    /// clouds, a blossoming branch reaching in from the corner, and petals
    /// drifting down.
    fn paint_banner_scene(&self, c: &mut Canvas, w: f64, h: f64) {
        let t = tk();
        let pw = (w - 30.0).min(h * 2.3);
        let photo = rect(w - pw - 4.0, 6.0, pw, h - 12.0);
        let frame = rounded(photo, 18.0, 18.0);
        soft_shadow_accent(c, &frame, 8, 7, 3.0);

        let sky = linear_gradient(
            photo.top_left(),
            photo.bottom_left(),
            &[(0.0, t.color_highlight), (1.0, t.color_tint_deep)],
        );
        c.fill_path(&frame, sky);

        c.save();
        c.clip_path(&frame);
        let cloud = photo.height() * 0.55;
        let cloud_fill = qc(t.color_surface, 200);

        for (fx, fy, scale) in [(0.04, 0.62, 1.2), (0.42, 0.72, 0.9), (0.3, 0.12, 0.55)] {
            let puff = puff_path(
                photo.left() + photo.width() * fx,
                photo.top() + photo.height() * fy,
                cloud * 1.6 * scale,
                cloud * scale,
            );
            c.fill_path(&puff, cloud_fill);
        }

        // The branch, plum like the text, reaching in from the top right.
        let (right, top) = (photo.right(), photo.top());
        let ph = photo.height();
        let b0 = pt(right + 4.0, top + ph * 0.05);
        let b1 = pt(right - ph * 0.5, top + ph * 0.12);
        let b2 = pt(right - ph * 0.8, top + ph * 0.42);
        let b3 = pt(right - ph * 1.35, top + ph * 0.46);
        let mut branch = Path::starting_at(b0.x, b0.y);
        branch.cubic_to(b1.x, b1.y, b2.x, b2.y, b3.x, b3.y);
        let t0 = pt(right - ph * 0.6, top + ph * 0.2);
        let t1 = pt(right - ph * 0.72, top + ph * 0.02);
        let t2 = pt(right - ph * 0.95, top - 2.0);
        let mut twig = Path::starting_at(t0.x, t0.y);
        twig.quad_to(t1.x, t1.y, t2.x, t2.y);
        c.stroke_path(&branch, &pen(t.color_text, 5.0, 210));
        c.stroke_path(&twig, &pen(t.color_text, 3.0, 210));

        let mut rng = PyRandom::new(DECOR_SEED);

        for at in [0.05, 0.2, 0.34, 0.5, 0.63, 0.78, 0.94] {
            let point = cubic_at(b0, b1, b2, b3, at);
            for _ in 0..2 {
                let color = rng.choice(&[t.color_surface, t.color_tint, t.color_primary_hover]);
                let x = point.x + rng.uniform(-9.0, 9.0);
                let y = point.y + rng.uniform(-8.0, 8.0);
                let r = rng.uniform(8.0, 12.0);
                let turn = rng.uniform(0.0, 72.0);
                blossom_with(c, x, y, r, turn, color, 255, t.color_accent);
            }
        }

        for at in [0.5, 0.85] {
            let point = quad_at(t0, t1, t2, at);
            let turn = rng.uniform(0.0, 72.0);
            blossom_with(
                c,
                point.x,
                point.y,
                9.0,
                turn,
                t.color_surface,
                255,
                t.color_accent,
            );
        }

        for _ in 0..14 {
            let color = rng.choice(&[t.color_surface, t.color_primary_hover]);
            let alpha = rng.randint(170, 240) as i32;
            let x = photo.left() + photo.width() * rng.uniform(0.05, 0.75);
            let y = photo.top() + ph * rng.uniform(0.3, 0.95);
            let size = rng.uniform(5.0, 8.0);
            let angle = rng.uniform(0.0, 360.0);
            c.fill_path(&petal_path(x, y, size, angle), qc(color, alpha));
        }

        c.restore();

        c.stroke_path(&frame, &pen(t.color_surface, 3.0, 255));

        plus(c, photo.left() - 14.0, photo.top() + 16.0, 5.5);
        plus_with(
            c,
            photo.left() - 26.0,
            photo.top() + 40.0,
            3.5,
            t.color_tint_deep,
            255,
            0.0,
        );
        dot_grid_with(
            c,
            photo.left() - 40.0,
            photo.bottom() - 26.0,
            3,
            3,
            8.0,
            t.color_tint_deep,
            255,
        );
    }

    // --- log console ---------------------------------------------------------

    /// A pink progress line. While work is under way a segment glides along it
    /// with a turning blossom at its head; at rest the blossom sits at the start.
    fn paint_busy(&self, c: &mut Canvas, w: f64, _h: f64, busy: bool, tick: u64) {
        let t = tk();
        let caption = rect(2.0, 0.0, w - 4.0, 20.0);

        if busy {
            let dots = ".".repeat(1 + ((tick / 4) % 6) as usize);
            c.draw_text(
                caption,
                Align::LEFT,
                &t.font_label,
                t.color_text,
                &format!("Working{dots}"),
            );
        } else {
            c.draw_text(caption, Align::LEFT, &t.font_label, t.color_text, "Ready");
        }

        let (left, right, y) = (12.0, w - 12.0, 36.0);
        line(
            c,
            left,
            y,
            right,
            y,
            &Pen::new(t.color_tint, 8.0).cap(Cap::Round),
        );

        if !busy {
            blossom(c, left + 2.0, y, 10.0, 0.0);
            return;
        }

        let track = right - left;
        let segment = track * 0.3;
        let head = left + (tick % 40) as f64 / 40.0 * (track + segment);
        let (start, end) = (left.max(head - segment), right.min(head));

        if end > start {
            let bar = rect(start, y - 4.0, end - start, 8.0);
            let fill = pink_fill_with(bar, t.color_tint_deep, t.color_primary);
            line(c, start, y, end, y, &Pen::new(fill, 8.0).cap(Cap::Round));
        }

        blossom(c, head.min(right), y, 10.0, tick as f64 * 9.0);
    }

    fn paint_glyph(&self, c: &mut Canvas, icon: Icon, r: Rect) {
        paint_glyph_ink(c, icon, r, tk().color_accent);
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;
    use crate::theme::color::hex;

    fn at(c: &mut Canvas, x: f64, y: f64, f: impl FnOnce(&mut Canvas)) {
        c.save();
        c.translate(x, y);
        f(c);
        c.restore();
    }

    #[allow(clippy::too_many_arguments)]
    fn panel(
        kind: PanelKind,
        fill: Color,
        alpha: i32,
        radius: f32,
        title: Option<&str>,
        font: fonts::FontSpec,
        band: f64,
        line: f32,
    ) -> PanelStyle {
        PanelStyle {
            kind,
            fill: qc(fill, alpha),
            radius: radius as f64,
            title: title.map(str::to_string),
            title_font: font,
            band,
            line,
            padding: crate::theme::skins::default_padding(kind),
        }
    }

    /// The same sheet as the Python reference (sheet_sakura.py), for side by side.
    #[test]
    #[ignore]
    fn contact_sheet() {
        let t = tk();
        let s = Sakura;
        let mut c = Canvas::new(1440.0, 1400.0, 1.0);
        c.fill_rect(rect(0.0, 0.0, 1440.0, 1400.0), hex(0xD9D9E3));

        at(&mut c, 0.0, 0.0, |c| {
            s.paint_backdrop(c, rect(18.0, 18.0, 700.0, 420.0))
        });

        let buttons = [
            (WindowButton::Min, false),
            (WindowButton::Min, true),
            (WindowButton::Max, false),
            (WindowButton::Max, true),
            (WindowButton::Close, false),
            (WindowButton::Close, true),
        ];
        for (i, (kind, hover)) in buttons.into_iter().enumerate() {
            at(&mut c, 760.0 + i as f64 * 40.0, 20.0, |c| {
                s.paint_window_button(c, kind, hover, rect(0.0, 0.0, 32.0, 32.0))
            });
        }

        at(&mut c, 1020.0, 18.0, |c| {
            s.paint_logo(c, rect(0.0, 0.0, 40.0, 34.0))
        });

        let glyph_buttons = [
            (Icon::Back, false, false, true),
            (Icon::Settings, true, false, true),
            (Icon::Add, false, true, true),
            (Icon::Remove, false, false, false),
            (Icon::Sync, true, false, false),
        ];
        for (i, (icon, hover, down, enabled)) in glyph_buttons.into_iter().enumerate() {
            at(&mut c, 760.0 + i as f64 * 46.0, 70.0, |c| {
                s.paint_glyph_button(c, rect(0.0, 0.0, 38.0, 38.0), icon, hover, down, enabled)
            });
        }

        let icons = [
            Icon::Image,
            Icon::Music,
            Icon::Video,
            Icon::Folder,
            Icon::Log,
            Icon::Back,
            Icon::Settings,
            Icon::Add,
            Icon::Remove,
            Icon::Update,
            Icon::Sync,
        ];
        for (i, icon) in icons.into_iter().enumerate() {
            at(
                &mut c,
                760.0 + (i % 6) as f64 * 56.0,
                120.0 + (i / 6) as f64 * 56.0,
                |c| s.paint_glyph(c, icon, rect(0.0, 0.0, 50.0, 50.0)),
            );
        }

        let boxes = [
            (false, false, true),
            (false, true, true),
            (true, false, true),
            (false, true, false),
            (true, false, false),
        ];
        for (i, (checked, hover, enabled)) in boxes.into_iter().enumerate() {
            at(&mut c, 760.0 + i as f64 * 30.0, 240.0, |c| {
                s.paint_checkbox(c, rect(2.0, 3.0, 20.0, 20.0), checked, hover, enabled)
            });
        }

        for (i, (checked, hover)) in [(false, false), (false, true), (true, false), (true, true)]
            .into_iter()
            .enumerate()
        {
            at(&mut c, 920.0 + i as f64 * 30.0, 240.0, |c| {
                s.paint_radio(c, rect(1.0, 1.0, 24.0, 24.0), checked, hover)
            });
        }

        s.paint_chevron(&mut c, 1060.0, 252.0);
        s.paint_chevron(&mut c, 1090.0, 252.0);

        for (i, (checked, hover)) in [(false, false), (false, true), (true, false)]
            .into_iter()
            .enumerate()
        {
            at(&mut c, 760.0 + i as f64 * 220.0, 280.0, |c| {
                s.paint_choice_frame(c, rect(0.0, 0.0, 214.0, 250.0), checked, hover)
            });
        }

        for (i, tone) in [t.color_success, t.color_error, t.color_warning]
            .into_iter()
            .enumerate()
        {
            at(&mut c, i as f64 * 350.0, 540.0, |c| {
                s.paint_toast(c, rect(14.0, 14.0, 312.0, 56.0), tone)
            });
        }

        let plain = panel(
            PanelKind::Panel,
            t.color_surface,
            t.alpha_panel,
            t.radius_panel,
            None,
            t.font_heading,
            0.0,
            t.outline_width,
        );
        at(&mut c, 0.0, 620.0, |c| {
            s.paint_panel(c, &plain, rect(2.0, 2.0, 296.0, 170.0))
        });
        let section = panel(
            PanelKind::Section,
            t.color_surface,
            t.alpha_section,
            t.radius_section,
            Some("Build options"),
            t.font_card_title,
            0.0,
            t.section_line,
        );
        at(&mut c, 320.0, 620.0, |c| {
            s.paint_panel(c, &section, rect(2.0, 2.0, 280.0, 150.0))
        });
        let list = panel(
            PanelKind::List,
            t.color_quiet,
            t.alpha_section,
            t.radius_section,
            Some("Devices"),
            t.font_card_title,
            0.0,
            t.section_line,
        );
        at(&mut c, 620.0, 620.0, |c| {
            s.paint_panel(c, &list, rect(2.0, 2.0, 260.0, 150.0))
        });
        let logs = panel(
            PanelKind::Panel,
            t.color_surface,
            t.alpha_panel,
            t.radius_panel,
            Some("Logs"),
            t.font_heading,
            0.0,
            t.outline_width,
        );
        at(&mut c, 900.0, 620.0, |c| {
            s.paint_panel(c, &logs, rect(2.0, 2.0, 300.0, 170.0))
        });

        let now = Local.with_ymd_and_hms(2025, 3, 14, 9, 26, 53).unwrap();
        let banner = panel(
            PanelKind::Panel,
            t.color_surface,
            t.alpha_panel,
            t.radius_panel,
            None,
            t.font_heading,
            44.0,
            t.outline_width,
        );
        at(&mut c, 0.0, 810.0, |c| {
            let r = rect(2.0, 2.0, 700.0, 193.0);
            s.paint_panel(c, &banner, r);
            s.paint_banner(c, r, &now, 44.0);
        });

        at(&mut c, 720.0, 810.0, |c| {
            s.paint_banner_scene(c, 380.0, 170.0)
        });

        let tiles = [
            (Icon::Image, "Convert Images", false, 0.0),
            (Icon::Music, "YouTube to MP3", true, 6.0),
            (Icon::Video, "YouTube Video", true, 3.0),
            (Icon::Update, "Check Updates", false, 0.0),
        ];
        for (i, (icon, text, hover, lift)) in tiles.into_iter().enumerate() {
            at(&mut c, i as f64 * 130.0, 1030.0, |c| {
                s.paint_tile(
                    c,
                    rect(17.0, 12.0, 86.0, 86.0),
                    lift,
                    hover,
                    icon,
                    text,
                    120.0,
                    150.0,
                )
            });
        }

        at(&mut c, 540.0, 1030.0, |c| {
            s.paint_tools_heading(c, rect(0.0, 0.0, 600.0, 60.0), "Tools")
        });

        for (i, (busy, tick)) in [(false, 0), (true, 0), (true, 7), (true, 25), (true, 38)]
            .into_iter()
            .enumerate()
        {
            at(&mut c, 540.0, 1100.0 + i as f64 * 56.0, |c| {
                s.paint_busy(c, 420.0, 52.0, busy, tick)
            });
        }

        let out = std::env::temp_dir()
            .join("convertusawa_skin")
            .join("sakura_rust.png");
        c.pixmap().save_png(&out).expect("save png");
        println!("saved {}", out.display());
    }

    /// Writes assets\app_icon.ico (the icon the exe carries). Run with
    /// `cargo test write_app_icon -- --ignored` after changing the blossom.
    #[test]
    #[ignore]
    fn write_app_icon() {
        use image::codecs::ico::{IcoEncoder, IcoFrame};

        let frames: Vec<IcoFrame> = [16u32, 20, 24, 32, 40, 48, 64, 128, 256]
            .into_iter()
            .map(|size| {
                IcoFrame::as_png(
                    &super::app_icon_rgba(size),
                    size,
                    size,
                    image::ExtendedColorType::Rgba8,
                )
                .unwrap()
            })
            .collect();
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets")
            .join("app_icon.ico");
        std::fs::create_dir_all(out.parent().unwrap()).unwrap();
        IcoEncoder::new(std::fs::File::create(&out).unwrap())
            .encode_images(&frames)
            .unwrap();
        println!("saved {}", out.display());
    }
}
