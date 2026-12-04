//! The window itself: frameless, with its body and title bar drawn by the
//! running theme's skin. Windows draws none of it - the shape, the drag, the
//! edge resize and the three buttons in the corner are all done here.

use egui::{
    Align, CursorIcon, Id, Layout, Rect, ResizeDirection, Sense, Ui, UiBuilder, ViewportCommand,
    pos2, vec2,
};

use super::paint::{self, local};
use super::text;
use super::widgets::glyph_button;
use crate::theme::skins::{WindowButton, skin};
use crate::theme::tokens::{Icon, tk};

/// How far in from the body's edge a press starts a resize rather than a drag.
const GRIP: f32 = 14.0;
pub const TITLE_BAR_HEIGHT: f32 = 50.0;
const CONTENT_SPACING: f32 = 12.0;

/// What the title bar asked for this frame.
pub struct ChromeOut {
    pub back: bool,
    /// The column under the title bar, for the screens.
    pub content: Rect,
}

fn edges_at(body: Rect, p: egui::Pos2) -> Option<ResizeDirection> {
    let left = p.x < body.left() + GRIP;
    let right = p.x > body.right() - GRIP;
    let top = p.y < body.top() + GRIP;
    let bottom = p.y > body.bottom() - GRIP;
    use ResizeDirection::*;
    Some(match (left, right, top, bottom) {
        (true, _, true, _) => NorthWest,
        (_, true, true, _) => NorthEast,
        (true, _, _, true) => SouthWest,
        (_, true, _, true) => SouthEast,
        (true, ..) => West,
        (_, true, ..) => East,
        (_, _, true, _) => North,
        (_, _, _, true) => South,
        _ => return None,
    })
}

fn cursor_for(d: ResizeDirection) -> CursorIcon {
    use ResizeDirection::*;
    match d {
        NorthWest | SouthEast => CursorIcon::ResizeNwSe,
        NorthEast | SouthWest => CursorIcon::ResizeNeSw,
        West | East => CursorIcon::ResizeHorizontal,
        North | South => CursorIcon::ResizeVertical,
    }
}

/// Paints the window and its title bar into the root `ui`. `home` swaps
/// Back for the app's mark and shows `toolbar`, which lays out right to left
/// (so add its rightmost button first).
pub fn window(ui: &mut Ui, home: bool, title: &str, toolbar: impl FnOnce(&mut Ui)) -> ChromeOut {
    let ctx = ui.ctx().clone();
    let body = ui.max_rect();
    let sk = skin();
    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));

    // The body, once per size.
    paint::paint(ui.painter(), body, "backdrop", |c| {
        sk.paint_backdrop(c, local(0.0, 0.0, body.width(), body.height()))
    });

    let [l, t, r, b] = sk.content_margins().map(|v| v as f32);
    let inner = Rect::from_min_max(body.min + vec2(l, t), body.max - vec2(r, b));
    let bar = Rect::from_min_size(inner.min, vec2(inner.width(), TITLE_BAR_HEIGHT));
    let content = Rect::from_min_max(pos2(inner.min.x, bar.max.y + CONTENT_SPACING), inner.max);

    // Bare background - title bar included - moves the window; the edges
    // resize it. Registered first, so every widget drawn later sits on top.
    let bg = ui.interact(body, Id::unique("window-bg"), Sense::click_and_drag());
    let pointer = ctx.input(|i| i.pointer.hover_pos());
    let edge = if maximized {
        None
    } else {
        pointer.and_then(|p| edges_at(body, p))
    };
    if bg.hovered()
        && let Some(d) = edge
    {
        ctx.set_cursor_icon(cursor_for(d));
    }
    if bg.drag_started_by(egui::PointerButton::Primary) {
        let start = ctx.input(|i| i.pointer.press_origin()).or(pointer);
        let start_edge = if maximized {
            None
        } else {
            start.and_then(|p| edges_at(body, p))
        };
        if let Some(d) = start_edge {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(d));
        } else if start.is_some_and(|p| !content.contains(p)) {
            // A system move, so Windows still snaps the window to the edges.
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
    }
    if bg.double_clicked() && pointer.is_some_and(|p| bar.contains(p)) {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    }

    let mut out = ChromeOut {
        back: false,
        content,
    };

    // Left: Back or the mark, then the screen's name.
    let left = Rect::from_min_max(bar.min + vec2(6.0, 0.0), bar.max);
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(left)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if home {
                let (w, h) = sk.logo_size();
                let (rect, _) = ui.allocate_exact_size(vec2(w as f32, h as f32), Sense::hover());
                paint::paint(ui.painter(), rect, "logo", |c| {
                    sk.paint_logo(c, local(0.0, 0.0, w as f32, h as f32))
                });
            } else if glyph_button(ui, Icon::Back, "Back").clicked() {
                out.back = true;
            }
            text::label(ui, title, &tk().font_title, tk().color_text.to_egui());
        },
    );

    // Right: the window buttons, then the toolbar (home only).
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(bar)
            .layout(Layout::right_to_left(Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for kind in [WindowButton::Close, WindowButton::Max, WindowButton::Min] {
                let (rect, resp) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
                let hover = resp.hovered();
                paint::paint(ui.painter(), rect, ("win-btn", kind, hover), |c| {
                    sk.paint_window_button(c, kind, hover, local(0.0, 0.0, 32.0, 32.0))
                });
                let tip = match kind {
                    WindowButton::Min => "Minimise",
                    WindowButton::Max => "Maximise",
                    WindowButton::Close => "Close",
                };
                if resp
                    .on_hover_text(tip)
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
                {
                    ctx.send_viewport_cmd(match kind {
                        WindowButton::Min => ViewportCommand::Minimized(true),
                        WindowButton::Max => ViewportCommand::Maximized(!maximized),
                        WindowButton::Close => ViewportCommand::Close,
                    });
                }
            }
            if home {
                ui.add_space(16.0 - 10.0);
                toolbar(ui);
            }
        },
    );

    out
}

/// The primary screen less the taskbar, in points. Must run before eframe
/// starts: until winit makes the process DPI-aware, Windows reports it
/// already scaled to points.
pub fn work_area() -> Option<Rect> {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETWORKAREA, SystemParametersInfoW};
    let mut r = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: SPI_GETWORKAREA writes one RECT into the buffer given.
    let ok = unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut r).cast(), 0) };
    (ok != 0 && r.right > r.left && r.bottom > r.top).then(|| {
        Rect::from_min_max(
            pos2(r.left as f32, r.top as f32),
            pos2(r.right as f32, r.bottom as f32),
        )
    })
}

/// Asks Windows 11 for rounded corners and a border in the theme's outline
/// colour. The skins paint the whole window, so the corners, the shadow and
/// the edge are left to Windows. Earlier Windows ignores both.
pub fn use_native_frame(frame: &eframe::Frame) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
    };
    let Ok(handle) = frame.window_handle() else {
        return;
    };
    if let RawWindowHandle::Win32(h) = handle.as_raw() {
        let hwnd = h.hwnd.get() as *mut core::ffi::c_void;
        let outline = tk().color_outline;
        // COLORREF is 0x00BBGGRR.
        let border =
            u32::from(outline.r) | (u32::from(outline.g) << 8) | (u32::from(outline.b) << 16);
        let corners = DWMWCP_ROUND;
        // SAFETY: hwnd is this process's live top-level window, and each
        // value is the 4-byte type its attribute expects.
        unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&raw const corners).cast(),
                4,
            );
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR as u32,
                (&raw const border).cast(),
                4,
            );
        }
    }
}

/// A frameless window has no minimise box as far as Windows is concerned, so
/// clicking its taskbar button does nothing. Putting the style bit back
/// restores that, and draws nothing since there is no frame to draw it in.
pub fn allow_taskbar_minimise(frame: &eframe::Frame) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetWindowLongW, SetWindowLongW, WS_MINIMIZEBOX,
    };
    let Ok(handle) = frame.window_handle() else {
        return;
    };
    if let RawWindowHandle::Win32(h) = handle.as_raw() {
        let hwnd = h.hwnd.get() as *mut core::ffi::c_void;
        // SAFETY: hwnd is this process's live top-level window.
        unsafe {
            let style = GetWindowLongW(hwnd, GWL_STYLE);
            SetWindowLongW(hwnd, GWL_STYLE, style | WS_MINIMIZEBOX as i32);
        }
    }
}
