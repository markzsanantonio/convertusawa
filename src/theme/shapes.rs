//! The shapes the themes are made of - clouds, hearts, stars and the gingham
//! for the soft ones, cherry blossom petals for Sakura; cut corners, neon glow,
//! hazard stripes and skylines for the neon ones. A port of shapes.py: each
//! function takes a `Canvas` or returns a `Path`, and none knows a widget.

use std::sync::Arc;

use super::canvas::{
    Brush, Canvas, Cap, FillRule, Join, Path, Pen, Point, Rect, RectExt, linear_gradient, pt, rect,
};
use super::color::{Color, qc};
use super::pyrandom::PyRandom;
use super::tokens::tk;

/// Every skin draws its icons on a 50 x 50 grid, scaled to the square given.
pub const GLYPH_GRID: f64 = 50.0;

/// Square caps and miter joins - the neon themes' hard line.
pub const SQUARE: (Cap, Join) = (Cap::Square, Join::Miter);
pub const ROUND: (Cap, Join) = (Cap::Round, Join::Round);

/// The house pen: round ends and joins, so every line looks hand-drawn.
pub fn outline(width: f32, color: Color, alpha: i32) -> Pen {
    Pen::round(qc(color, alpha), width)
}

/// `outline()` with Python's defaults (2.4, COLOR_OUTLINE, 255).
pub fn outline_default() -> Pen {
    outline(2.4, tk().color_outline, 255)
}

pub fn star_path(cx: f64, cy: f64, r_out: f64, points: usize, ratio: f64) -> Path {
    let mut path = Path::new();
    for i in 0..points * 2 {
        let r = if i % 2 == 0 { r_out } else { r_out * ratio };
        let a = -std::f64::consts::FRAC_PI_2 + i as f64 * std::f64::consts::PI / points as f64;
        let (x, y) = (cx + r * a.cos(), cy + r * a.sin());
        if i == 0 {
            path.move_to(x, y);
        } else {
            path.line_to(x, y);
        }
    }
    path.close();
    path
}

/// A four-pointed twinkle.
pub fn sparkle_path(cx: f64, cy: f64, r: f64) -> Path {
    star_path(cx, cy, r, 4, 0.38)
}

pub fn heart_path(cx: f64, cy: f64, s: f64) -> Path {
    let mut path = Path::new();
    path.move_to(cx, cy + s * 0.6);
    path.cubic_to(
        cx - s * 1.1,
        cy - s * 0.1,
        cx - s * 0.5,
        cy - s * 0.9,
        cx,
        cy - s * 0.35,
    );
    path.cubic_to(
        cx + s * 0.5,
        cy - s * 0.9,
        cx + s * 1.1,
        cy - s * 0.1,
        cx,
        cy + s * 0.6,
    );
    path.close();
    path
}

/// One cherry blossom petal centred on (cx, cy), `size` long, with the notch
/// in its tip. At an angle of 0 the tip points up.
pub fn petal_path(cx: f64, cy: f64, size: f64, angle: f64) -> Path {
    let s = size;
    let mut petal = Path::starting_at(0.0, s / 2.0);
    petal.cubic_to(
        -0.55 * s,
        0.25 * s,
        -0.5 * s,
        -0.35 * s,
        -0.12 * s,
        -s / 2.0,
    );
    petal.line_to(0.0, -0.36 * s);
    petal.line_to(0.12 * s, -s / 2.0);
    petal.cubic_to(0.5 * s, -0.35 * s, 0.55 * s, 0.25 * s, 0.0, s / 2.0);
    petal.close();
    petal
        .transformed(kurbo::Affine::translate((cx, cy)) * kurbo::Affine::rotate(angle.to_radians()))
}

/// A five-petalled blossom of radius `r`, filled by winding so the overlap at
/// the middle stays solid.
pub fn blossom_path(cx: f64, cy: f64, r: f64, turn: f64) -> Path {
    let mut path = Path::new().with_rule(FillRule::Winding);
    for i in 0..5 {
        let a = (turn + i as f64 * 72.0).to_radians();
        path.add_path(&petal_path(
            cx + a.sin() * r * 0.5,
            cy - a.cos() * r * 0.5,
            r,
            turn + i as f64 * 72.0,
        ));
    }
    path
}

/// A little cloud: a rounded base with three puffs on top.
pub fn puff_path(x: f64, y: f64, w: f64, h: f64) -> Path {
    let mut path = Path::new();
    path.add_rounded_rect(rect(x, y + h * 0.45, w, h * 0.55), h * 0.27, h * 0.27);
    for r in [
        rect(x + w * 0.10, y + h * 0.22, w * 0.38, h * 0.62),
        rect(x + w * 0.33, y, w * 0.42, h * 0.78),
        rect(x + w * 0.60, y + h * 0.26, w * 0.32, h * 0.56),
    ] {
        let mut puff = Path::new();
        puff.add_ellipse(r);
        path = path.united(&puff);
    }
    path
}

/// The scalloped cloud bank along the bottom of `r`.
pub fn wave_path(r: Rect, height: f64) -> Path {
    let top = r.bottom() - height;
    let mut path = Path::new();
    path.add_rect(rect(
        r.left() - 60.0,
        top + 26.0,
        r.width() + 120.0,
        height + 60.0,
    ));
    let mut x = r.left() - 40.0;
    while x < r.right() + 70.0 {
        let mut bump = Path::new();
        bump.add_ellipse_c(x, top + 30.0, 40.0, 30.0);
        path = path.united(&bump);
        x += 66.0;
    }
    path
}

/// One repeat of the gingham, to fill the window with as a pattern brush.
pub fn gingham_tile(size: u32, canvas: Color, tint: Color) -> Arc<tiny_skia::Pixmap> {
    let mut c = Canvas::new(size as f32, size as f32, 1.0);
    c.fill_rect(rect(0.0, 0.0, size as f64, size as f64), canvas);
    let band = qc(tint, 130);
    // Where the two bands cross the alpha doubles up - that is the gingham.
    c.fill_rect(rect(0.0, 0.0, (size / 2) as f64, size as f64), band);
    c.fill_rect(rect(0.0, 0.0, size as f64, (size / 2) as f64), band);
    Arc::new(c.into_pixmap())
}

/// The gingham as a brush, its tiles starting at the origin.
pub fn gingham_brush(size: u32) -> Brush {
    let t = tk();
    Brush::Pattern {
        image: gingham_tile(size, t.color_canvas, t.color_tint),
        transform: kurbo::Affine::IDENTITY,
    }
}

/// The flat drop shadow under every outlined shape. Only the part peeking out
/// below is filled, so a see-through shape does not show its own shadow.
pub fn sticker_shadow(c: &mut Canvas, path: &Path, offset: f64, alpha: i32) {
    c.fill_path(
        &path.translated(0.0, offset).subtracted(path),
        qc(tk().color_outline, alpha),
    );
}

/// `sticker_shadow` with Python's defaults (offset 5, ALPHA_SHADOW).
pub fn sticker_shadow_default(c: &mut Canvas, path: &Path) {
    sticker_shadow(c, path, 5.0, tk().alpha_shadow);
}

// --- neon --------------------------------------------------------------------

/// A rectangle with its corners cut off at 45 degrees - the HUD frame.
pub fn chamfer_path(r: Rect, tl: f64, tr: f64, br: f64, bl: f64) -> Path {
    let (left, top, right, bottom) = (r.left(), r.top(), r.right(), r.bottom());
    let points = [
        pt(left + tl, top),
        pt(right - tr, top),
        pt(right, top + tr),
        pt(right, bottom - br),
        pt(right - br, bottom),
        pt(left + bl, bottom),
        pt(left, bottom - bl),
        pt(left, top + tl),
    ];
    let mut path = Path::new();
    path.add_polygon(&points);
    path.close();
    path
}

/// A gradient brush from `start` to `end`; `alpha` replaces every stop's alpha,
/// so a glow can fade the same ramp.
pub fn linear(start: Point, end: Point, stops: &[(f32, Color)], alpha: i32) -> Brush {
    let stops: Vec<(f32, Color)> = stops.iter().map(|(p, c)| (*p, qc(*c, alpha))).collect();
    linear_gradient(start, end, &stops)
}

/// What a neon line is lit in: a colour, or a gradient ramp (see `linear`).
#[derive(Clone, Debug)]
pub enum Ink {
    Color(Color),
    Ramp {
        start: Point,
        end: Point,
        stops: Vec<(f32, Color)>,
    },
}

impl Ink {
    pub fn ramp(start: Point, end: Point, stops: &[(f32, Color)]) -> Ink {
        Ink::Ramp {
            start,
            end,
            stops: stops.to_vec(),
        }
    }

    /// The ink at an alpha, as something a pen or fill takes.
    pub fn at(&self, alpha: i32) -> Brush {
        match self {
            Ink::Color(c) => Brush::Solid(qc(*c, alpha)),
            Ink::Ramp { start, end, stops } => linear(*start, *end, stops, alpha),
        }
    }
}

impl From<Color> for Ink {
    fn from(c: Color) -> Self {
        Ink::Color(c)
    }
}

impl From<&Ink> for Ink {
    fn from(i: &Ink) -> Self {
        i.clone()
    }
}

/// A crisp pen in a colour or a gradient.
pub fn neon_pen(ink: impl Into<Ink>, width: f32, alpha: i32, cap: Cap, join: Join) -> Pen {
    Pen::new(ink.into().at(alpha), width).cap(cap).join(join)
}

/// The halo under a neon line: wide faint strokes, widest first, so the light
/// is brightest where they overlap at the line itself.
#[allow(clippy::too_many_arguments)]
pub fn glow(
    c: &mut Canvas,
    path: &Path,
    ink: impl Into<Ink>,
    width: f32,
    spread: f32,
    layers: i32,
    alpha: i32,
    cap: Cap,
    join: Join,
) {
    let ink = ink.into();
    let step = (alpha / layers).max(1);
    for i in (1..=layers).rev() {
        c.stroke_path(
            path,
            &neon_pen(
                &ink,
                width + spread * i as f32 / layers as f32,
                step,
                cap,
                join,
            ),
        );
    }
}

/// A glowing line: the halo, then the line itself on top.
#[allow(clippy::too_many_arguments)]
pub fn neon_stroke(
    c: &mut Canvas,
    path: &Path,
    ink: impl Into<Ink>,
    width: f32,
    spread: f32,
    layers: i32,
    alpha: i32,
    cap: Cap,
    join: Join,
) {
    let ink = ink.into();
    glow(c, path, &ink, width, spread, layers, alpha, cap, join);
    c.stroke_path(path, &neon_pen(&ink, width, 255, cap, join));
}

/// Hazard stripes - a run of forward slashes filling `r`.
pub fn hatch_path(r: Rect, step: f64, thickness: f64) -> Path {
    let mut path = Path::new();
    let h = r.height();
    let mut x = r.left() - h;
    while x < r.right() {
        path.add_polygon(&[
            pt(x, r.bottom()),
            pt(x + h, r.top()),
            pt(x + h + thickness, r.top()),
            pt(x + thickness, r.bottom()),
        ]);
        path.close();
        x += step;
    }
    path.intersected(&Path::from_rect(r))
}

/// Four L-shaped marks at the corners of `r`, as on a viewfinder.
pub fn corner_brackets(r: Rect, length: f64) -> Path {
    let mut path = Path::new();
    let (left, top, right, bottom) = (r.left(), r.top(), r.right(), r.bottom());
    for (x, y, dx, dy) in [
        (left, top, 1.0, 1.0),
        (right, top, -1.0, 1.0),
        (right, bottom, -1.0, -1.0),
        (left, bottom, 1.0, -1.0),
    ] {
        path.move_to(x + dx * length, y);
        path.line_to(x, y);
        path.line_to(x, y + dy * length);
    }
    path
}

/// A small plus, the registration mark on a HUD.
pub fn cross_mark(cx: f64, cy: f64, r: f64) -> Path {
    let mut path = Path::new();
    path.move_to(cx - r, cy);
    path.line_to(cx + r, cy);
    path.move_to(cx, cy - r);
    path.line_to(cx, cy + r);
    path
}

/// A row of tower blocks standing on the bottom of `r`, and the lit windows on
/// them. A seeded `rng` gives the same city every launch.
pub fn skyline(
    r: Rect,
    rng: &mut PyRandom,
    min_width: f64,
    max_width: f64,
    min_height: f64,
) -> (Path, Vec<Rect>) {
    let mut path = Path::new();
    let mut windows = Vec::new();
    let mut x = r.left();
    while x < r.right() {
        let width = rng.uniform(min_width, max_width);
        let height = r.height() * rng.uniform(min_height, 1.0);
        let top = r.bottom() - height;
        let mut block = Path::new();
        if rng.random() < 0.25 {
            // A stepped top, or an antenna - so the line is not all flat roofs.
            block.add_rect(rect(
                x + width * 0.3,
                top - height * 0.12,
                width * 0.4,
                height * 0.12 + 1.0,
            ));
        }
        block.add_rect(rect(x, top, width + 0.5, height));
        path = path.united(&block);
        let mut wy = (top + 6.0) as i64;
        while wy < (r.bottom() - 6.0) as i64 {
            let mut wx = (x + 4.0) as i64;
            while wx < (x + width - 4.0) as i64 {
                if rng.random() < 0.16 {
                    windows.push(rect(wx as f64, wy as f64, 2.4, 3.0));
                }
                wx += 6;
            }
            wy += 7;
        }
        x += width + rng.uniform(1.0, 5.0);
    }
    (path, windows)
}

/// Bars of random widths across `r` - pure decoration.
pub fn barcode(c: &mut Canvas, r: Rect, rng: &mut PyRandom, color: Color, alpha: i32) {
    let mut x = r.left();
    while x < r.right() {
        let width: f64 = rng.choice(&[1.0, 1.0, 2.0, 3.0]);
        if rng.random() < 0.7 {
            c.fill_rect(
                rect(x, r.top(), width.min(r.right() - x), r.height()),
                qc(color, alpha),
            );
        }
        x += width + rng.choice(&[1.0, 2.0]);
    }
}
