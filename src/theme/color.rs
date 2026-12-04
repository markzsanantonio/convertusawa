//! A plain RGBA colour, the equivalent of the `QColor`s the skins build from tokens.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

/// `#RRGGBB` as a `0xRRGGBB` literal.
pub const fn hex(rgb: u32) -> Color {
    Color {
        r: (rgb >> 16) as u8,
        g: (rgb >> 8) as u8,
        b: rgb as u8,
        a: 255,
    }
}

pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color { r, g, b, a }
}

/// Python's `qcolor(token, alpha)`: a theme colour, optionally see-through.
/// Like `QColor.setAlpha`, the alpha replaces the colour's own.
pub fn qc(color: Color, alpha: i32) -> Color {
    color.alpha(alpha)
}

impl Color {
    pub const TRANSPARENT: Color = rgba(0, 0, 0, 0);
    pub const BLACK: Color = rgba(0, 0, 0, 255);
    pub const WHITE: Color = rgba(255, 255, 255, 255);

    /// The same colour with its alpha set (clamped to 0..=255).
    pub fn alpha(self, a: i32) -> Color {
        Color {
            a: a.clamp(0, 255) as u8,
            ..self
        }
    }

    pub fn alpha_f(self, a: f32) -> Color {
        self.alpha((a * 255.0).round() as i32)
    }

    pub fn to_egui(self) -> egui::Color32 {
        egui::Color32::from_rgba_unmultiplied(self.r, self.g, self.b, self.a)
    }

    pub fn to_skia(self) -> tiny_skia::Color {
        tiny_skia::Color::from_rgba8(self.r, self.g, self.b, self.a)
    }

    fn to_hsv(self) -> (f32, f32, f32) {
        let r = self.r as f32 / 255.0;
        let g = self.g as f32 / 255.0;
        let b = self.b as f32 / 255.0;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let d = max - min;
        let h = if d == 0.0 {
            0.0
        } else if max == r {
            60.0 * (((g - b) / d).rem_euclid(6.0))
        } else if max == g {
            60.0 * ((b - r) / d + 2.0)
        } else {
            60.0 * ((r - g) / d + 4.0)
        };
        let s = if max == 0.0 { 0.0 } else { d / max };
        (h, s, max)
    }

    fn from_hsv(h: f32, s: f32, v: f32, a: u8) -> Color {
        let c = v * s;
        let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
        let m = v - c;
        let (r, g, b) = match (h / 60.0) as i32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let to = |f: f32| ((f + m) * 255.0).round().clamp(0.0, 255.0) as u8;
        Color {
            r: to(r),
            g: to(g),
            b: to(b),
            a,
        }
    }

    /// `QColor.lighter(factor)` - factor in percent, as in Qt.
    pub fn lighter(self, factor: i32) -> Color {
        if factor <= 0 {
            return self;
        }
        if factor < 100 {
            return self.darker(10000 / factor);
        }
        let (h, mut s, mut v) = self.to_hsv();
        v = v * factor as f32 / 100.0;
        if v > 1.0 {
            s -= v - 1.0;
            if s < 0.0 {
                s = 0.0;
            }
            v = 1.0;
        }
        Color::from_hsv(h, s, v, self.a)
    }

    /// `QColor.darker(factor)` - factor in percent, as in Qt.
    pub fn darker(self, factor: i32) -> Color {
        if factor <= 0 {
            return self;
        }
        if factor < 100 {
            return self.lighter(10000 / factor);
        }
        let (h, s, v) = self.to_hsv();
        Color::from_hsv(h, s, v * 100.0 / factor as f32, self.a)
    }

    /// Linear blend towards `other` by `t` (0 = self, 1 = other).
    pub fn mix(self, other: Color, t: f32) -> Color {
        let l = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        Color {
            r: l(self.r, other.r),
            g: l(self.g, other.g),
            b: l(self.b, other.b),
            a: l(self.a, other.a),
        }
    }
}
