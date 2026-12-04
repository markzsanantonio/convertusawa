//! A small QPainter: paths with boolean operations, pens, gradient and pattern
//! brushes, clipping, a transform stack and opacity, rasterised on the CPU by
//! tiny-skia. The skins paint every hand-made surface through it; the result
//! is uploaded to egui as a texture (see `ui::paint`).
//!
//! Coordinates are logical pixels (egui points); the canvas scales them by the
//! screen's pixels-per-point itself. Angles are degrees, as in Qt - but note
//! `draw_arc` takes plain degrees, not Qt's sixteenths.

use std::sync::Arc;

use i_overlay::core::fill_rule::FillRule as OvFill;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::single::SingleFloatOverlay;
pub use kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape};
use tiny_skia::{Mask, Paint, Pixmap, Shader, Stroke, Transform};

use super::color::Color;
use super::fonts::{self, Align, FontSpec};

/// `QRectF(x, y, w, h)`.
pub fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect::new(x, y, x + w, y + h)
}

pub fn pt(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

/// Helpers that read like the QRectF methods the skins were written against.
pub trait RectExt {
    /// `QRectF.adjusted(dx1, dy1, dx2, dy2)`.
    fn adjusted(&self, dx1: f64, dy1: f64, dx2: f64, dy2: f64) -> Rect;
    /// `QRectF.translated(dx, dy)`.
    fn translated(&self, dx: f64, dy: f64) -> Rect;
    fn left(&self) -> f64;
    fn top(&self) -> f64;
    fn right(&self) -> f64;
    fn bottom(&self) -> f64;
    fn top_left(&self) -> Point;
    fn top_right(&self) -> Point;
    fn bottom_left(&self) -> Point;
    fn bottom_right(&self) -> Point;
}

impl RectExt for Rect {
    fn adjusted(&self, dx1: f64, dy1: f64, dx2: f64, dy2: f64) -> Rect {
        Rect::new(self.x0 + dx1, self.y0 + dy1, self.x1 + dx2, self.y1 + dy2)
    }
    fn translated(&self, dx: f64, dy: f64) -> Rect {
        Rect::new(self.x0 + dx, self.y0 + dy, self.x1 + dx, self.y1 + dy)
    }
    fn left(&self) -> f64 {
        self.x0
    }
    fn top(&self) -> f64 {
        self.y0
    }
    fn right(&self) -> f64 {
        self.x1
    }
    fn bottom(&self) -> f64 {
        self.y1
    }
    fn top_left(&self) -> Point {
        Point::new(self.x0, self.y0)
    }
    fn top_right(&self) -> Point {
        Point::new(self.x1, self.y0)
    }
    fn bottom_left(&self) -> Point {
        Point::new(self.x0, self.y1)
    }
    fn bottom_right(&self) -> Point {
        Point::new(self.x1, self.y1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FillRule {
    /// Qt's default for a QPainterPath.
    #[default]
    OddEven,
    Winding,
}

const FLATTEN_TOLERANCE: f64 = 0.04;

/// A `QPainterPath`: subpaths plus the fill rule they are filled by.
#[derive(Clone, Debug, Default)]
pub struct Path {
    pub bez: BezPath,
    pub rule: FillRule,
}

impl From<BezPath> for Path {
    fn from(bez: BezPath) -> Self {
        Path {
            bez,
            rule: FillRule::Winding,
        }
    }
}

impl Path {
    pub fn new() -> Self {
        Self::default()
    }

    /// `QPainterPath(QPointF(x, y))`: an empty path whose pen starts at a point.
    pub fn starting_at(x: f64, y: f64) -> Self {
        let mut p = Self::new();
        p.move_to(x, y);
        p
    }

    pub fn from_rect(r: Rect) -> Self {
        let mut p = Self::new();
        p.add_rect(r);
        p
    }

    pub fn with_rule(mut self, rule: FillRule) -> Self {
        self.rule = rule;
        self
    }

    pub fn set_fill_rule(&mut self, rule: FillRule) {
        self.rule = rule;
    }

    pub fn is_empty(&self) -> bool {
        !self
            .bez
            .elements()
            .iter()
            .any(|e| !matches!(e, PathEl::MoveTo(_)))
    }

    pub fn move_to(&mut self, x: f64, y: f64) {
        self.bez.move_to((x, y));
    }

    pub fn move_to_p(&mut self, p: Point) {
        self.bez.move_to(p);
    }

    fn ensure_start(&mut self) {
        if self.bez.elements().is_empty() {
            self.bez.move_to((0.0, 0.0));
        }
    }

    pub fn line_to(&mut self, x: f64, y: f64) {
        self.ensure_start();
        self.bez.line_to((x, y));
    }

    pub fn line_to_p(&mut self, p: Point) {
        self.line_to(p.x, p.y);
    }

    pub fn cubic_to(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, x: f64, y: f64) {
        self.ensure_start();
        self.bez.curve_to((x1, y1), (x2, y2), (x, y));
    }

    pub fn quad_to(&mut self, x1: f64, y1: f64, x: f64, y: f64) {
        self.ensure_start();
        self.bez.quad_to((x1, y1), (x, y));
    }

    pub fn close(&mut self) {
        if !self.bez.elements().is_empty() {
            self.bez.close_path();
        }
    }

    /// The pen's current position (the end of the last element).
    pub fn current_position(&self) -> Point {
        let mut start = Point::ZERO;
        let mut cur = Point::ZERO;
        for el in self.bez.elements() {
            match *el {
                PathEl::MoveTo(p) => {
                    start = p;
                    cur = p;
                }
                PathEl::LineTo(p) | PathEl::QuadTo(_, p) | PathEl::CurveTo(_, _, p) => cur = p,
                PathEl::ClosePath => cur = start,
            }
        }
        cur
    }

    fn extend_shape(&mut self, shape: impl Shape) {
        self.bez.extend(shape.path_elements(0.05));
    }

    pub fn add_rect(&mut self, r: Rect) {
        self.bez.move_to((r.x0, r.y0));
        self.bez.line_to((r.x1, r.y0));
        self.bez.line_to((r.x1, r.y1));
        self.bez.line_to((r.x0, r.y1));
        self.bez.close_path();
    }

    /// `addRoundedRect(rect, rx, ry)`. Radii larger than half the side are
    /// clamped, as Qt does.
    pub fn add_rounded_rect(&mut self, r: Rect, rx: f64, ry: f64) {
        let rx = rx.min(r.width().abs() / 2.0).max(0.0);
        let ry = ry.min(r.height().abs() / 2.0).max(0.0);
        if rx <= 0.0 || ry <= 0.0 {
            self.add_rect(r);
            return;
        }
        // Each corner a quarter ellipse, clockwise from the top left.
        let k = 0.552_284_749_8;
        let (l, t, rt, b) = (r.x0, r.y0, r.x1, r.y1);
        self.bez.move_to((l + rx, t));
        self.bez.line_to((rt - rx, t));
        self.bez
            .curve_to((rt - rx + rx * k, t), (rt, t + ry - ry * k), (rt, t + ry));
        self.bez.line_to((rt, b - ry));
        self.bez
            .curve_to((rt, b - ry + ry * k), (rt - rx + rx * k, b), (rt - rx, b));
        self.bez.line_to((l + rx, b));
        self.bez
            .curve_to((l + rx - rx * k, b), (l, b - ry + ry * k), (l, b - ry));
        self.bez.line_to((l, t + ry));
        self.bez
            .curve_to((l, t + ry - ry * k), (l + rx - rx * k, t), (l + rx, t));
        self.bez.close_path();
    }

    /// `addEllipse(QRectF)`.
    pub fn add_ellipse(&mut self, r: Rect) {
        self.extend_shape(kurbo::Ellipse::from_rect(r));
    }

    /// `addEllipse(QPointF(cx, cy), rx, ry)`.
    pub fn add_ellipse_c(&mut self, cx: f64, cy: f64, rx: f64, ry: f64) {
        self.add_ellipse(Rect::new(cx - rx, cy - ry, cx + rx, cy + ry));
    }

    /// `addPolygon`: a new subpath through the points, left open as Qt does.
    pub fn add_polygon(&mut self, points: &[Point]) {
        for (i, p) in points.iter().enumerate() {
            if i == 0 {
                self.bez.move_to(*p);
            } else {
                self.bez.line_to(*p);
            }
        }
    }

    pub fn add_path(&mut self, other: &Path) {
        self.bez.extend(other.bez.elements().iter().copied());
    }

    /// `addText(QPointF(x, baseline), font, text)`.
    pub fn add_text(&mut self, x: f64, baseline: f64, font: &FontSpec, text: &str) {
        self.bez.extend(fonts::text_path(font, x, baseline, text));
    }

    fn arc_point(r: Rect, deg: f64) -> Point {
        let a = deg.to_radians();
        let c = r.center();
        Point::new(
            c.x + r.width() / 2.0 * a.cos(),
            c.y - r.height() / 2.0 * a.sin(),
        )
    }

    /// `arcMoveTo(rect, angle)`.
    pub fn arc_move_to(&mut self, r: Rect, deg: f64) {
        self.bez.move_to(Self::arc_point(r, deg));
    }

    /// `arcTo(rect, start, sweep)`: a line to the arc's start, then the arc.
    /// Angles in degrees, counter-clockwise from three o'clock as in Qt.
    pub fn arc_to(&mut self, r: Rect, start_deg: f64, sweep_deg: f64) {
        let start = Self::arc_point(r, start_deg);
        if self.bez.elements().is_empty() {
            self.bez.move_to(start);
        } else {
            self.bez.line_to(start);
        }
        let arc = kurbo::Arc::new(
            r.center(),
            (r.width() / 2.0, r.height() / 2.0),
            -start_deg.to_radians(),
            -sweep_deg.to_radians(),
            0.0,
        );
        arc.to_cubic_beziers(0.05, |p1, p2, p| self.bez.curve_to(p1, p2, p));
    }

    pub fn translated(&self, dx: f64, dy: f64) -> Path {
        self.transformed(Affine::translate((dx, dy)))
    }

    pub fn transformed(&self, xf: Affine) -> Path {
        let mut bez = self.bez.clone();
        bez.apply_affine(xf);
        Path {
            bez,
            rule: self.rule,
        }
    }

    pub fn bounding_rect(&self) -> Rect {
        if self.bez.elements().is_empty() {
            return Rect::ZERO;
        }
        self.bez.bounding_box()
    }

    /// The path flattened into closed polygons, for the boolean operations.
    fn contours(&self) -> Vec<Vec<[f64; 2]>> {
        let mut out = Vec::new();
        let mut cur: Vec<[f64; 2]> = Vec::new();
        kurbo::flatten(
            self.bez.elements().iter().copied(),
            FLATTEN_TOLERANCE,
            |el| match el {
                PathEl::MoveTo(p) => {
                    if cur.len() >= 3 {
                        out.push(std::mem::take(&mut cur));
                    }
                    cur.clear();
                    cur.push([p.x, p.y]);
                }
                PathEl::LineTo(p) => {
                    if cur.last() != Some(&[p.x, p.y]) {
                        cur.push([p.x, p.y]);
                    }
                }
                PathEl::ClosePath => {
                    if cur.len() >= 3 {
                        let first = cur[0];
                        out.push(std::mem::take(&mut cur));
                        cur.push(first);
                    } else {
                        cur.clear();
                    }
                }
                _ => {}
            },
        );
        if cur.len() >= 3 {
            out.push(cur);
        }
        out
    }

    fn boolean(&self, other: &Path, rule: OverlayRule) -> Path {
        let a = self.contours();
        let b = other.contours();
        let fill = match (self.rule, other.rule) {
            (FillRule::Winding, FillRule::Winding) => OvFill::NonZero,
            _ => OvFill::EvenOdd,
        };
        let shapes: Vec<Vec<Vec<[f64; 2]>>> = if b.is_empty() {
            match rule {
                OverlayRule::Intersect => Vec::new(),
                _ => {
                    if a.is_empty() {
                        Vec::new()
                    } else {
                        a.overlay(&Vec::<Vec<[f64; 2]>>::new(), OverlayRule::Subject, fill)
                    }
                }
            }
        } else if a.is_empty() {
            match rule {
                OverlayRule::Union => {
                    b.overlay(&Vec::<Vec<[f64; 2]>>::new(), OverlayRule::Subject, fill)
                }
                _ => Vec::new(),
            }
        } else {
            a.overlay(&b, rule, fill)
        };
        let mut bez = BezPath::new();
        for shape in shapes {
            for contour in shape {
                for (i, p) in contour.iter().enumerate() {
                    if i == 0 {
                        bez.move_to((p[0], p[1]));
                    } else {
                        bez.line_to((p[0], p[1]));
                    }
                }
                if !contour.is_empty() {
                    bez.close_path();
                }
            }
        }
        Path {
            bez,
            rule: FillRule::OddEven,
        }
    }

    /// `QPainterPath.united`.
    pub fn united(&self, other: &Path) -> Path {
        self.boolean(other, OverlayRule::Union)
    }

    /// `QPainterPath.subtracted`.
    pub fn subtracted(&self, other: &Path) -> Path {
        self.boolean(other, OverlayRule::Difference)
    }

    /// `QPainterPath.intersected`.
    pub fn intersected(&self, other: &Path) -> Path {
        self.boolean(other, OverlayRule::Intersect)
    }

    fn to_skia(&self) -> Option<tiny_skia::Path> {
        let mut pb = tiny_skia::PathBuilder::new();
        for el in self.bez.elements() {
            match *el {
                PathEl::MoveTo(p) => pb.move_to(p.x as f32, p.y as f32),
                PathEl::LineTo(p) => pb.line_to(p.x as f32, p.y as f32),
                PathEl::QuadTo(a, p) => pb.quad_to(a.x as f32, a.y as f32, p.x as f32, p.y as f32),
                PathEl::CurveTo(a, b, p) => pb.cubic_to(
                    a.x as f32, a.y as f32, b.x as f32, b.y as f32, p.x as f32, p.y as f32,
                ),
                PathEl::ClosePath => pb.close(),
            }
        }
        pb.finish()
    }
}

/// What a shape is filled with - a `QBrush`.
#[derive(Clone, Debug)]
pub enum Brush {
    Solid(Color),
    Linear {
        start: Point,
        end: Point,
        stops: Vec<(f32, Color)>,
    },
    /// `QRadialGradient(center, radius[, focal])`.
    Radial {
        center: Point,
        radius: f64,
        focal: Option<Point>,
        stops: Vec<(f32, Color)>,
    },
    /// A tiled image (`QBrush(QPixmap)`), its origin moved by `transform`.
    Pattern {
        image: Arc<Pixmap>,
        transform: Affine,
    },
}

impl From<Color> for Brush {
    fn from(c: Color) -> Self {
        Brush::Solid(c)
    }
}

impl From<&Brush> for Brush {
    fn from(b: &Brush) -> Self {
        b.clone()
    }
}

/// A gradient from `start` to `end` through `(position, colour)` stops.
pub fn linear_gradient(start: Point, end: Point, stops: &[(f32, Color)]) -> Brush {
    Brush::Linear {
        start,
        end,
        stops: stops.to_vec(),
    }
}

pub fn radial_gradient(center: Point, radius: f64, stops: &[(f32, Color)]) -> Brush {
    Brush::Radial {
        center,
        radius,
        focal: None,
        stops: stops.to_vec(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cap {
    Flat,
    Square,
    Round,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Join {
    Miter,
    Bevel,
    Round,
}

/// A `QPen`.
#[derive(Clone, Debug)]
pub struct Pen {
    pub brush: Brush,
    pub width: f32,
    pub cap: Cap,
    pub join: Join,
    /// Dash pattern in multiples of the width, as Qt's `setDashPattern`.
    pub dash: Option<Vec<f32>>,
    pub dash_offset: f32,
}

impl Pen {
    /// `QPen(color, width)` - square caps and bevel joins, Qt's defaults.
    pub fn new(brush: impl Into<Brush>, width: f32) -> Pen {
        Pen {
            brush: brush.into(),
            width,
            cap: Cap::Square,
            join: Join::Bevel,
            dash: None,
            dash_offset: 0.0,
        }
    }

    /// Round caps and joins.
    pub fn round(brush: impl Into<Brush>, width: f32) -> Pen {
        Pen::new(brush, width).cap(Cap::Round).join(Join::Round)
    }

    pub fn cap(mut self, cap: Cap) -> Pen {
        self.cap = cap;
        self
    }

    pub fn join(mut self, join: Join) -> Pen {
        self.join = join;
        self
    }

    pub fn dashed(mut self, pattern: &[f32]) -> Pen {
        self.dash = Some(pattern.to_vec());
        self
    }

    pub fn dash_offset(mut self, offset: f32) -> Pen {
        self.dash_offset = offset;
        self
    }
}

#[derive(Clone)]
struct State {
    xf: Affine,
    clip: Option<Arc<Mask>>,
    opacity: f32,
}

/// A QPainter on a pixmap.
pub struct Canvas {
    pm: Pixmap,
    width: f32,
    height: f32,
    scale: f32,
    base_opacity: f32,
    st: State,
    stack: Vec<State>,
}

fn to_ts(a: Affine) -> Transform {
    let c = a.as_coeffs();
    Transform::from_row(
        c[0] as f32,
        c[1] as f32,
        c[2] as f32,
        c[3] as f32,
        c[4] as f32,
        c[5] as f32,
    )
}

impl Canvas {
    /// A transparent canvas `width` x `height` logical pixels, rasterised at
    /// `scale` device pixels per logical one.
    pub fn new(width: f32, height: f32, scale: f32) -> Canvas {
        let pw = ((width * scale).ceil() as u32).max(1);
        let ph = ((height * scale).ceil() as u32).max(1);
        Canvas {
            pm: Pixmap::new(pw, ph).expect("canvas size"),
            width,
            height,
            scale,
            base_opacity: 1.0,
            st: State {
                xf: Affine::scale(scale as f64),
                clip: None,
                opacity: 1.0,
            },
            stack: Vec::new(),
        }
    }

    pub fn width(&self) -> f64 {
        self.width as f64
    }

    pub fn height(&self) -> f64 {
        self.height as f64
    }

    pub fn scale_factor(&self) -> f32 {
        self.scale
    }

    pub fn pixmap(&self) -> &Pixmap {
        &self.pm
    }

    pub fn into_pixmap(self) -> Pixmap {
        self.pm
    }

    /// A multiplier under every later `set_opacity` - how disabled widgets are
    /// drawn faded without the skin knowing.
    pub fn set_base_opacity(&mut self, o: f32) {
        self.base_opacity = o.clamp(0.0, 1.0);
    }

    pub fn save(&mut self) {
        self.stack.push(self.st.clone());
    }

    pub fn restore(&mut self) {
        if let Some(s) = self.stack.pop() {
            self.st = s;
        }
    }

    pub fn translate(&mut self, dx: f64, dy: f64) {
        self.st.xf *= Affine::translate((dx, dy));
    }

    pub fn scale(&mut self, sx: f64, sy: f64) {
        self.st.xf *= Affine::scale_non_uniform(sx, sy);
    }

    /// Clockwise on screen, in degrees, like `QPainter.rotate`.
    pub fn rotate(&mut self, deg: f64) {
        self.st.xf *= Affine::rotate(deg.to_radians());
    }

    pub fn transform(&mut self, xf: Affine) {
        self.st.xf *= xf;
    }

    /// The user transform (without the device scale).
    pub fn world_transform(&self) -> Affine {
        Affine::scale(1.0 / self.scale as f64) * self.st.xf
    }

    /// `QPainter.setOpacity` - absolute, saved and restored with the state.
    pub fn set_opacity(&mut self, o: f32) {
        self.st.opacity = o.clamp(0.0, 1.0);
    }

    pub fn opacity(&self) -> f32 {
        self.st.opacity
    }

    fn alpha(&self) -> f32 {
        self.st.opacity * self.base_opacity
    }
}

fn with_shader<R>(op: f32, brush: &Brush, f: impl FnOnce(Shader) -> R) -> R {
    {
        let fade = |c: Color| {
            let mut c = c.to_skia();
            c.apply_opacity(op);
            c
        };
        let stops = |s: &[(f32, Color)]| {
            s.iter()
                .map(|(p, c)| tiny_skia::GradientStop::new(*p, fade(*c)))
                .collect::<Vec<_>>()
        };
        let last = |s: &[(f32, Color)]| s.last().map(|x| x.1).unwrap_or(Color::TRANSPARENT);
        match brush {
            Brush::Solid(c) => f(Shader::SolidColor(fade(*c))),
            Brush::Linear {
                start,
                end,
                stops: s,
            } => {
                let shader = tiny_skia::LinearGradient::new(
                    tiny_skia::Point::from_xy(start.x as f32, start.y as f32),
                    tiny_skia::Point::from_xy(end.x as f32, end.y as f32),
                    stops(s),
                    tiny_skia::SpreadMode::Pad,
                    Transform::identity(),
                );
                f(shader.unwrap_or(Shader::SolidColor(fade(last(s)))))
            }
            Brush::Radial {
                center,
                radius,
                focal,
                stops: s,
            } => {
                let fp = focal.unwrap_or(*center);
                let shader = tiny_skia::RadialGradient::new(
                    tiny_skia::Point::from_xy(fp.x as f32, fp.y as f32),
                    0.0,
                    tiny_skia::Point::from_xy(center.x as f32, center.y as f32),
                    *radius as f32,
                    stops(s),
                    tiny_skia::SpreadMode::Pad,
                    Transform::identity(),
                );
                f(shader.unwrap_or(Shader::SolidColor(fade(last(s)))))
            }
            Brush::Pattern { image, transform } => f(tiny_skia::Pattern::new(
                image.as_ref().as_ref(),
                tiny_skia::SpreadMode::Repeat,
                tiny_skia::FilterQuality::Bilinear,
                op,
                to_ts(*transform),
            )),
        }
    }
}

impl Canvas {
    pub fn fill_path(&mut self, path: &Path, brush: impl Into<Brush>) {
        let brush = brush.into();
        let Some(sp) = path.to_skia() else { return };
        let rule = match path.rule {
            FillRule::OddEven => tiny_skia::FillRule::EvenOdd,
            FillRule::Winding => tiny_skia::FillRule::Winding,
        };
        let ts = to_ts(self.st.xf);
        let op = self.alpha();
        let clip = self.st.clip.as_deref();
        let pm = &mut self.pm;
        with_shader(op, &brush, |shader| {
            let paint = Paint {
                shader,
                anti_alias: true,
                ..Paint::default()
            };
            pm.fill_path(&sp, &paint, rule, ts, clip);
        });
    }

    pub fn stroke_path(&mut self, path: &Path, pen: &Pen) {
        let Some(sp) = path.to_skia() else { return };
        let mut stroke = Stroke {
            width: pen.width,
            miter_limit: 2.0,
            line_cap: match pen.cap {
                Cap::Flat => tiny_skia::LineCap::Butt,
                Cap::Square => tiny_skia::LineCap::Square,
                Cap::Round => tiny_skia::LineCap::Round,
            },
            line_join: match pen.join {
                Join::Miter => tiny_skia::LineJoin::Miter,
                Join::Bevel => tiny_skia::LineJoin::Bevel,
                Join::Round => tiny_skia::LineJoin::Round,
            },
            dash: None,
        };
        if let Some(d) = &pen.dash {
            let w = pen.width.max(1.0);
            let mut arr: Vec<f32> = d.iter().map(|x| x * w).collect();
            if arr.len() % 2 == 1 {
                arr.extend(arr.clone());
            }
            stroke.dash = tiny_skia::StrokeDash::new(arr, pen.dash_offset * w);
        }
        let ts = to_ts(self.st.xf);
        let op = self.alpha();
        let clip = self.st.clip.as_deref();
        let pm = &mut self.pm;
        with_shader(op, &pen.brush, |shader| {
            let paint = Paint {
                shader,
                anti_alias: true,
                ..Paint::default()
            };
            pm.stroke_path(&sp, &paint, &stroke, ts, clip);
        });
    }

    /// `drawPath` with a brush and/or a pen: fill first, outline over it.
    pub fn draw_path(&mut self, path: &Path, pen: Option<&Pen>, brush: Option<Brush>) {
        if let Some(b) = brush {
            self.fill_path(path, b);
        }
        if let Some(p) = pen {
            self.stroke_path(path, p);
        }
    }

    pub fn fill_rect(&mut self, r: Rect, brush: impl Into<Brush>) {
        self.fill_path(&Path::from_rect(r), brush);
    }

    pub fn stroke_rect(&mut self, r: Rect, pen: &Pen) {
        self.stroke_path(&Path::from_rect(r), pen);
    }

    pub fn draw_line(&mut self, a: Point, b: Point, pen: &Pen) {
        let mut p = Path::new();
        p.move_to(a.x, a.y);
        p.line_to(b.x, b.y);
        self.stroke_path(&p, pen);
    }

    pub fn fill_ellipse(&mut self, r: Rect, brush: impl Into<Brush>) {
        let mut p = Path::new();
        p.add_ellipse(r);
        self.fill_path(&p, brush);
    }

    pub fn stroke_ellipse(&mut self, r: Rect, pen: &Pen) {
        let mut p = Path::new();
        p.add_ellipse(r);
        self.stroke_path(&p, pen);
    }

    /// `drawArc(rect, start * 16, span * 16)` - in plain degrees here.
    pub fn draw_arc(&mut self, r: Rect, start_deg: f64, span_deg: f64, pen: &Pen) {
        let mut p = Path::new();
        p.arc_move_to(r, start_deg);
        p.arc_to(r, start_deg, span_deg);
        self.stroke_path(&p, pen);
    }

    /// `setClipPath(path)` intersected with the current clip.
    pub fn clip_path(&mut self, path: &Path) {
        let Some(sp) = path.to_skia() else {
            // Clipping to nothing hides everything that follows.
            let mask = Mask::new(self.pm.width(), self.pm.height()).expect("mask");
            self.st.clip = Some(Arc::new(mask));
            return;
        };
        let rule = match path.rule {
            FillRule::OddEven => tiny_skia::FillRule::EvenOdd,
            FillRule::Winding => tiny_skia::FillRule::Winding,
        };
        let ts = to_ts(self.st.xf);
        let mask = match &self.st.clip {
            Some(existing) => {
                let mut m = (**existing).clone();
                m.intersect_path(&sp, rule, true, ts);
                m
            }
            None => {
                let mut m = Mask::new(self.pm.width(), self.pm.height()).expect("mask");
                m.fill_path(&sp, rule, true, ts);
                m
            }
        };
        self.st.clip = Some(Arc::new(mask));
    }

    pub fn clip_rect(&mut self, r: Rect) {
        self.clip_path(&Path::from_rect(r));
    }

    /// `drawText(rect, flags, text)` in `font`, filled with `brush` (Qt's pen).
    pub fn draw_text(
        &mut self,
        r: Rect,
        align: Align,
        font: &FontSpec,
        brush: impl Into<Brush>,
        text: &str,
    ) {
        if text.is_empty() {
            return;
        }
        let p = Path {
            bez: fonts::text_in_rect(font, r, align, text),
            rule: FillRule::Winding,
        };
        self.fill_path(&p, brush);
    }

    /// `drawText(QPointF(x, baseline), text)`.
    pub fn draw_text_at(
        &mut self,
        x: f64,
        baseline: f64,
        font: &FontSpec,
        brush: impl Into<Brush>,
        text: &str,
    ) {
        let p = Path {
            bez: fonts::text_path(font, x, baseline, text),
            rule: FillRule::Winding,
        };
        self.fill_path(&p, brush);
    }

    /// Draws `image` stretched into `r`.
    pub fn draw_image(&mut self, r: Rect, image: &Pixmap) {
        let sx = r.width() / image.width() as f64;
        let sy = r.height() / image.height() as f64;
        let xf = Affine::translate((r.x0, r.y0)) * Affine::scale_non_uniform(sx, sy);
        self.fill_rect(
            r,
            Brush::Pattern {
                image: Arc::new(image.clone()),
                transform: xf,
            },
        );
    }

    /// The finished picture, ready to upload.
    pub fn to_color_image(&self) -> egui::ColorImage {
        egui::ColorImage::from_rgba_premultiplied(
            [self.pm.width() as usize, self.pm.height() as usize],
            self.pm.data(),
        )
    }
}
