//! Fonts for painted text: the Windows fonts the themes name, read from
//! `C:\Windows\Fonts` at runtime (never bundled) and turned into glyph
//! outlines, so the skins can fill text like any other path - the equivalent
//! of `QPainterPath.addText` and `QFontMetrics`.
//!
//! Sizes are Qt points; at 96 dpi a point is 4/3 of a logical pixel.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use kurbo::{Affine, BezPath};
use ttf_parser::{Face, GlyphId, Tag};

/// A font token: family, points, weight, letter spacing in pixels and
/// whether to set the text in capitals.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontSpec {
    pub family: &'static str,
    pub pt: f32,
    pub bold: bool,
    pub spacing: f32,
    pub caps: bool,
}

impl FontSpec {
    pub const fn new(family: &'static str, pt: f32) -> Self {
        FontSpec {
            family,
            pt,
            bold: false,
            spacing: 0.0,
            caps: false,
        }
    }

    /// Pixel size (the em) in logical pixels.
    pub fn px(&self) -> f32 {
        self.pt * 4.0 / 3.0
    }

    pub fn with_pt(self, pt: f32) -> Self {
        FontSpec { pt, ..self }
    }

    pub fn with_spacing(self, spacing: f32) -> Self {
        FontSpec { spacing, ..self }
    }

    pub fn with_bold(self, bold: bool) -> Self {
        FontSpec { bold, ..self }
    }

    pub fn with_caps(self, caps: bool) -> Self {
        FontSpec { caps, ..self }
    }

    pub fn hash_key(&self) -> (usize, u32, bool, u32, bool) {
        (
            self.family.as_ptr() as usize ^ self.family.len(),
            self.pt.to_bits(),
            self.bold,
            self.spacing.to_bits(),
            self.caps,
        )
    }
}

pub const ICON_FAMILY: &str = "Segoe MDL2 Assets";

struct Font {
    face: Face<'static>,
    scale_units: f32,
    ascent: f32,
    descent: f32,
    line_gap: f32,
    outlines: Mutex<HashMap<u16, Option<Arc<BezPath>>>>,
}

/// Where Windows keeps its fonts.
fn fonts_dir() -> PathBuf {
    let windir = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    windir.join("Fonts")
}

type FontFiles = Mutex<HashMap<&'static str, Option<&'static [u8]>>>;

static FILES: OnceLock<FontFiles> = OnceLock::new();

/// The bytes of a font file in the Windows font folder, read once and kept.
pub fn font_bytes(file: &'static str) -> Option<&'static [u8]> {
    let files = FILES.get_or_init(Default::default);
    let mut files = files.lock().unwrap();
    *files.entry(file).or_insert_with(|| {
        std::fs::read(fonts_dir().join(file))
            .ok()
            .map(|v| &*Box::leak(v.into_boxed_slice()))
    })
}

/// Which file, and which variable-font axis values, a family name means.
pub fn resolve(family: &str, bold: bool) -> (&'static str, Option<(f32, f32)>) {
    if let Some(rest) = family.strip_prefix("Bahnschrift") {
        let mut wght = 400.0;
        let mut wdth = 100.0;
        for word in rest.split_whitespace() {
            match word {
                "Light" => wght = 300.0,
                "SemiLight" => wght = 350.0,
                "SemiBold" => wght = 600.0,
                "Bold" => wght = 700.0,
                "Condensed" => wdth = 75.0,
                "SemiCondensed" => wdth = 87.5,
                _ => {}
            }
        }
        if bold {
            wght = 700.0;
        }
        return ("bahnschrift.ttf", Some((wght, wdth)));
    }
    let file = match (family, bold) {
        ("Segoe UI Semibold", _) => "seguisb.ttf",
        ("Segoe UI Black", _) => "seguibl.ttf",
        ("Segoe UI Light", _) => "segoeuil.ttf",
        ("Segoe UI Semilight", _) => "segoeuisl.ttf",
        ("Segoe UI Symbol", _) => "seguisym.ttf",
        ("Segoe UI Emoji", _) => "seguiemj.ttf",
        ("Segoe MDL2 Assets", _) => "segmdl2.ttf",
        ("Segoe Fluent Icons", _) => "SegoeIcons.ttf",
        ("Comic Sans MS", false) => "comic.ttf",
        ("Comic Sans MS", true) => "comicbd.ttf",
        ("Consolas", false) => "consola.ttf",
        ("Consolas", true) => "consolab.ttf",
        ("Segoe UI", true) => "segoeuib.ttf",
        _ => "segoeui.ttf",
    };
    (file, None)
}

type FontKey = (&'static str, u32, u32);

static FONTS: OnceLock<Mutex<HashMap<FontKey, Option<Arc<Font>>>>> = OnceLock::new();

fn load(file: &'static str, axes: Option<(f32, f32)>) -> Option<Arc<Font>> {
    let key = (
        file,
        axes.map_or(0, |a| a.0.to_bits()),
        axes.map_or(0, |a| a.1.to_bits()),
    );
    let fonts = FONTS.get_or_init(Default::default);
    if let Some(found) = fonts.lock().unwrap().get(&key) {
        return found.clone();
    }
    let font = font_bytes(file).and_then(|data| {
        let mut face = Face::parse(data, 0).ok()?;
        if let Some((wght, wdth)) = axes {
            face.set_variation(Tag::from_bytes(b"wght"), wght);
            face.set_variation(Tag::from_bytes(b"wdth"), wdth);
        }
        let upem = face.units_per_em() as f32;
        // Qt on Windows takes the OS/2 "win" metrics unless the font asks for
        // its typographic ones.
        let (ascent, descent, gap) = match face.tables().os2 {
            Some(os2) if os2.use_typographic_metrics() => (
                os2.typographic_ascender() as f32,
                -(os2.typographic_descender() as f32),
                os2.typographic_line_gap() as f32,
            ),
            Some(os2) => (
                os2.windows_ascender() as f32,
                -(os2.windows_descender() as f32),
                0.0,
            ),
            None => (
                face.ascender() as f32,
                -(face.descender() as f32),
                face.line_gap() as f32,
            ),
        };
        Some(Arc::new(Font {
            scale_units: 1.0 / upem,
            ascent: ascent / upem,
            descent: descent / upem,
            line_gap: gap / upem,
            face,
            outlines: Mutex::new(HashMap::new()),
        }))
    });
    fonts.lock().unwrap().insert(key, font.clone());
    font
}

fn primary(spec: &FontSpec) -> Option<Arc<Font>> {
    let (file, axes) = resolve(spec.family, spec.bold);
    load(file, axes).or_else(|| load("segoeui.ttf", None))
}

/// Where a character with no glyph in its own font is looked for next.
fn fallbacks() -> impl Iterator<Item = Arc<Font>> {
    ["seguisym.ttf", "segoeui.ttf", "segmdl2.ttf", "seguiemj.ttf"]
        .into_iter()
        .filter_map(|f| load(f, None))
}

struct Builder {
    path: BezPath,
}

impl ttf_parser::OutlineBuilder for Builder {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.move_to((x as f64, -y as f64));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.path.line_to((x as f64, -y as f64));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.path
            .quad_to((x1 as f64, -y1 as f64), (x as f64, -y as f64));
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.path.curve_to(
            (x1 as f64, -y1 as f64),
            (x2 as f64, -y2 as f64),
            (x as f64, -y as f64),
        );
    }
    fn close(&mut self) {
        self.path.close_path();
    }
}

impl Font {
    fn outline(&self, gid: GlyphId) -> Option<Arc<BezPath>> {
        let mut cache = self.outlines.lock().unwrap();
        cache
            .entry(gid.0)
            .or_insert_with(|| {
                let mut b = Builder {
                    path: BezPath::new(),
                };
                self.face
                    .outline_glyph(gid, &mut b)
                    .map(|_| Arc::new(b.path))
            })
            .clone()
    }

    fn advance(&self, gid: GlyphId) -> f32 {
        self.face.glyph_hor_advance(gid).unwrap_or(0) as f32 * self.scale_units
    }
}

/// One placed glyph: its font, id, and pen position in em units.
struct Placed {
    font: Arc<Font>,
    gid: GlyphId,
    x: f32,
}

fn shaped_text(spec: &FontSpec, text: &str) -> String {
    if spec.caps {
        text.to_uppercase()
    } else {
        text.to_string()
    }
}

/// Lays a single line out. Returns the glyphs (pen x in pixels) and the
/// advance width in pixels, letter spacing included after every character as
/// Qt's absolute spacing does.
fn layout(spec: &FontSpec, text: &str) -> (Vec<Placed>, f32) {
    let Some(main) = primary(spec) else {
        return (Vec::new(), 0.0);
    };
    let px = spec.px();
    let text = shaped_text(spec, text);
    let mut placed = Vec::new();
    let mut x = 0.0f32;
    for ch in text.chars() {
        if ch == '\n' || ch == '\r' {
            continue;
        }
        let found = main
            .face
            .glyph_index(ch)
            .map(|g| (main.clone(), g))
            .or_else(|| fallbacks().find_map(|f| f.face.glyph_index(ch).map(|g| (f.clone(), g))));
        let (font, gid) = found.unwrap_or_else(|| (main.clone(), GlyphId(0)));
        let adv = font.advance(gid) * px;
        placed.push(Placed { font, gid, x });
        x += adv + spec.spacing;
    }
    (placed, x)
}

/// `QFontMetrics.horizontalAdvance`.
pub fn advance(spec: &FontSpec, text: &str) -> f32 {
    layout(spec, text).1
}

#[derive(Clone, Copy, Debug)]
pub struct Metrics {
    pub ascent: f32,
    pub descent: f32,
    /// ascent + descent, as `QFontMetrics.height`.
    pub height: f32,
    pub line_spacing: f32,
}

pub fn metrics(spec: &FontSpec) -> Metrics {
    let px = spec.px();
    match primary(spec) {
        Some(f) => Metrics {
            ascent: f.ascent * px,
            descent: f.descent * px,
            height: (f.ascent + f.descent) * px,
            line_spacing: (f.ascent + f.descent + f.line_gap) * px,
        },
        None => Metrics {
            ascent: px * 0.8,
            descent: px * 0.2,
            height: px,
            line_spacing: px * 1.2,
        },
    }
}

/// `QPainterPath.addText(QPointF(x, baseline), font, text)`: the text's outline.
pub fn text_path(spec: &FontSpec, x: f64, baseline: f64, text: &str) -> BezPath {
    let (placed, _) = layout(spec, text);
    let px = spec.px() as f64;
    let mut out = BezPath::new();
    for g in placed {
        if let Some(outline) = g.font.outline(g.gid) {
            let xf = Affine::translate((x + g.x as f64, baseline))
                * Affine::scale(px * g.font.scale_units as f64);
            let mut p = (*outline).clone();
            p.apply_affine(xf);
            out.extend(p);
        }
    }
    out
}

/// Breaks `text` into lines no wider than `width` (at spaces; a word longer
/// than the line stays whole, as Qt's word wrap does). Explicit newlines
/// always break. With no width, only the newlines do.
pub fn wrap(spec: &FontSpec, text: &str, width: Option<f32>) -> Vec<String> {
    let mut lines = Vec::new();
    for para in text.split('\n') {
        let Some(width) = width else {
            lines.push(para.to_string());
            continue;
        };
        let mut line = String::new();
        for word in para.split(' ') {
            let candidate = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            if !line.is_empty() && advance(spec, candidate.trim_end()) > width + 0.5 {
                lines.push(std::mem::take(&mut line));
                line = word.to_string();
            } else {
                line = candidate;
            }
        }
        lines.push(line);
    }
    lines
}

/// Horizontal and vertical placement for `draw_text`, like Qt's alignment flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VAlign {
    Top,
    Center,
    Bottom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Align {
    pub h: HAlign,
    pub v: VAlign,
    pub wrap: bool,
}

impl Align {
    pub const LEFT: Align = Align {
        h: HAlign::Left,
        v: VAlign::Center,
        wrap: false,
    };
    pub const RIGHT: Align = Align {
        h: HAlign::Right,
        v: VAlign::Center,
        wrap: false,
    };
    pub const CENTER: Align = Align {
        h: HAlign::Center,
        v: VAlign::Center,
        wrap: false,
    };
    pub const TOP_LEFT: Align = Align {
        h: HAlign::Left,
        v: VAlign::Top,
        wrap: false,
    };
    pub const TOP_CENTER: Align = Align {
        h: HAlign::Center,
        v: VAlign::Top,
        wrap: false,
    };

    pub const fn new(h: HAlign, v: VAlign) -> Align {
        Align { h, v, wrap: false }
    }

    pub const fn wrapped(self) -> Align {
        Align { wrap: true, ..self }
    }
}

/// The outline of `text` laid out in `rect` the way `QPainter.drawText(rect,
/// flags, text)` places it.
pub fn text_in_rect(spec: &FontSpec, rect: kurbo::Rect, align: Align, text: &str) -> BezPath {
    let m = metrics(spec);
    let lines = wrap(
        spec,
        text,
        if align.wrap {
            Some(rect.width() as f32)
        } else {
            None
        },
    );
    let n = lines.len().max(1) as f32;
    let total = m.height + (n - 1.0) * m.line_spacing;
    let top = match align.v {
        VAlign::Top => rect.y0 as f32,
        VAlign::Center => rect.y0 as f32 + (rect.height() as f32 - total) / 2.0,
        VAlign::Bottom => rect.y1 as f32 - total,
    };
    let mut out = BezPath::new();
    for (i, line) in lines.iter().enumerate() {
        let w = advance(spec, line);
        let x = match align.h {
            HAlign::Left => rect.x0 as f32,
            HAlign::Center => rect.x0 as f32 + (rect.width() as f32 - w) / 2.0,
            HAlign::Right => rect.x1 as f32 - w,
        };
        let baseline = top + m.ascent + i as f32 * m.line_spacing;
        out.extend(text_path(spec, x as f64, baseline as f64, line));
    }
    out
}

/// The height `text` takes when wrapped to `width` - for sizing labels.
pub fn wrapped_height(spec: &FontSpec, text: &str, width: f32) -> f32 {
    let m = metrics(spec);
    let n = wrap(spec, text, Some(width)).len().max(1) as f32;
    m.height + (n - 1.0) * m.line_spacing
}
