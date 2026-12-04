//! Skin paint into egui: a `Canvas` is rasterised at the screen's pixel
//! density, uploaded as a texture and kept while it is in use, keyed by
//! whatever decides its look (size, state, text...). A static surface is
//! painted once; an animated one re-renders only when its key changes.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use egui::{Color32, Pos2, Rect, TextureHandle, TextureOptions, pos2, vec2};

use crate::theme::canvas::Canvas;

/// Frames a texture may go unused before it is dropped.
const KEEP_FRAMES: u64 = 90;

struct Entry {
    tex: TextureHandle,
    last: u64,
}

#[derive(Default)]
struct Cache {
    map: HashMap<u64, Entry>,
    frame: u64,
}

thread_local! {
    static CACHE: RefCell<Cache> = RefCell::new(Cache::default());
}

/// Call once a frame, after the UI is built: drops textures nobody drew lately.
pub fn end_frame() {
    CACHE.with_borrow_mut(|c| {
        c.frame += 1;
        let frame = c.frame;
        c.map.retain(|_, e| frame - e.last <= KEEP_FRAMES);
    });
}

/// Snaps a point to the physical pixel grid, so a texture lands crisp.
pub fn snap(p: Pos2, ppp: f32) -> Pos2 {
    pos2((p.x * ppp).round() / ppp, (p.y * ppp).round() / ppp)
}

/// Paints `rect` with what `f` draws on a canvas of the rect's size, in the
/// rect's local coordinates. `key` must capture everything `f` depends on
/// besides the size.
pub fn paint(painter: &egui::Painter, rect: Rect, key: impl Hash, f: impl FnOnce(&mut Canvas)) {
    paint_with(painter, rect, key, 1.0, f)
}

/// `paint` with a whole-surface opacity - disabled widgets are drawn at 0.45.
pub fn paint_with(
    painter: &egui::Painter,
    rect: Rect,
    key: impl Hash,
    opacity: f32,
    f: impl FnOnce(&mut Canvas),
) {
    if !painter.clip_rect().intersects(rect) {
        return;
    }
    if let Some(shape) = shape(painter.ctx(), rect, key, opacity, f) {
        painter.add(shape);
    }
}

/// The painted surface as an egui shape - for a slot reserved earlier with
/// `painter.add(Shape::Noop)`, which is how a panel paints behind content
/// laid out before its size was known.
pub fn shape(
    ctx: &egui::Context,
    rect: Rect,
    key: impl Hash,
    opacity: f32,
    f: impl FnOnce(&mut Canvas),
) -> Option<egui::Shape> {
    tinted(ctx, rect, key, opacity, Color32::WHITE, f)
}

/// `shape` drawn through a tint - `Color32::from_white_alpha` fades it
/// without painting it again.
pub fn tinted(
    ctx: &egui::Context,
    rect: Rect,
    key: impl Hash,
    opacity: f32,
    tint: Color32,
    f: impl FnOnce(&mut Canvas),
) -> Option<egui::Shape> {
    let tex = texture(ctx, rect.size(), key, opacity, f)?;
    let ppp = ctx.pixels_per_point();
    let [pw, ph] = tex.resolution();
    let shown = Rect::from_min_size(snap(rect.min, ppp), vec2(pw as f32 / ppp, ph as f32 / ppp));
    Some(egui::Shape::image(
        tex.id(),
        shown,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        tint,
    ))
}

/// The texture for a surface of `size` points, painted on first use.
pub fn texture(
    ctx: &egui::Context,
    size: egui::Vec2,
    key: impl Hash,
    opacity: f32,
    f: impl FnOnce(&mut Canvas),
) -> Option<TextureHandle> {
    if size.x < 0.5 || size.y < 0.5 {
        return None;
    }
    let ppp = ctx.pixels_per_point();
    let mut hasher = DefaultHasher::new();
    key.hash(&mut hasher);
    size.x.to_bits().hash(&mut hasher);
    size.y.to_bits().hash(&mut hasher);
    ppp.to_bits().hash(&mut hasher);
    opacity.to_bits().hash(&mut hasher);
    let id = hasher.finish();

    Some(CACHE.with_borrow_mut(|c| {
        let frame = c.frame;
        if let Some(e) = c.map.get_mut(&id) {
            e.last = frame;
            return e.tex.clone();
        }
        let mut canvas = Canvas::new(size.x, size.y, ppp);
        canvas.set_base_opacity(opacity);
        f(&mut canvas);
        let tex = ctx.load_texture(
            format!("skin-{id:x}"),
            canvas.to_color_image(),
            TextureOptions::LINEAR,
        );
        c.map.insert(
            id,
            Entry {
                tex: tex.clone(),
                last: frame,
            },
        );
        tex
    }))
}

/// Local-coordinate kurbo rect for a canvas the size of `r`.
pub fn local(x: f32, y: f32, w: f32, h: f32) -> kurbo::Rect {
    kurbo::Rect::new(x as f64, y as f64, (x + w) as f64, (y + h) as f64)
}
