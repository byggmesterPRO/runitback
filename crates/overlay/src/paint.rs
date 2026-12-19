//! Pixels of the notification, measured from the reference capture at 100 %
//! scale (1080p, 48 px taskbar): a 300×90 panel of 82 % black whose top edge
//! is 105 px down and whose right edge touches the screen's, a 5 px #76B900
//! accent on its left, a 48 px glyph centred 56 px in, and 15 px light-grey
//! text from 107 px in. Everything is in DIPs and multiplied by the
//! monitor's scale.

use runitback_core::{Glyph, Notice, Thumb};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DIB_RGB_COLORS, DT_CALCRECT, DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE,
    DT_VCENTER, DT_WORDBREAK, DeleteDC, DeleteObject, DrawTextW, FF_DONTCARE, FW_NORMAL, HDC, OUT_TT_PRECIS, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};

pub const W: f32 = 300.0;
pub const H: f32 = 90.0;
pub const TOP: f32 = 105.0;
pub const ACCENT: f32 = 5.0;
const ICON: f32 = 48.0;
const ICON_CX: f32 = 56.0;
const TEXT_X: f32 = 107.0;
const FONT_PX: f32 = 15.0;
/// Wider panel for long error messages.
const MAX_W: f32 = 460.0;

pub const GREEN: [u8; 3] = [0x76, 0xB9, 0x00];
const DIM: [u8; 3] = [0x8C, 0x8C, 0x8C];
const RED: [u8; 3] = [0xE5, 0x48, 0x4D];
const TEXT: [u8; 3] = [0xE6, 0xE6, 0xE6];
const PANEL_ALPHA: f32 = 0.82;

// Animation, from the reference at 30 fps: the green bar slides in from the
// right, collapses leftwards into the accent uncovering the dark panel, then
// the content fades in. Leaving reverses it: the content goes at once, the
// bar grows back over the panel and slides out to the right.
pub const SLIDE_IN: f32 = 0.165;
pub const COLLAPSE: f32 = 0.135;
pub const FADE: f32 = 0.13;
pub const EXPAND: f32 = 0.13;
pub const SLIDE_OUT: f32 = 0.10;

/// One frame's state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// The bar's left edge, as a fraction of the panel width.
    pub bar_off: f32,
    /// The bar's width in DIPs.
    pub bar_w: f32,
    pub panel: bool,
    pub content: f32,
}

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

fn ease_in_out(t: f32) -> f32 {
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
}

/// The entrance, `t` seconds in; `None` once it's finished.
pub fn look_in(t: f32, w: f32) -> Option<Look> {
    if t < SLIDE_IN {
        Some(Look { bar_off: 1.0 - ease_out(t / SLIDE_IN), bar_w: w, panel: false, content: 0.0 })
    } else if t < SLIDE_IN + COLLAPSE {
        let k = ease_in_out((t - SLIDE_IN) / COLLAPSE);
        Some(Look { bar_off: 0.0, bar_w: w + (ACCENT - w) * k, panel: true, content: 0.0 })
    } else if t < SLIDE_IN + COLLAPSE + FADE {
        Some(Look { bar_off: 0.0, bar_w: ACCENT, panel: true, content: (t - SLIDE_IN - COLLAPSE) / FADE })
    } else {
        None
    }
}

/// The exit, `t` seconds in; `None` once it's gone.
pub fn look_out(t: f32, w: f32) -> Option<Look> {
    if t < EXPAND {
        Some(Look { bar_off: 0.0, bar_w: ACCENT + (w - ACCENT) * ease_in_out(t / EXPAND), panel: true, content: 0.0 })
    } else if t < EXPAND + SLIDE_OUT {
        let k = (t - EXPAND) / SLIDE_OUT;
        Some(Look { bar_off: k * k, bar_w: w, panel: false, content: 0.0 })
    } else {
        None
    }
}

pub const SHOWN: Look = Look { bar_off: 0.0, bar_w: ACCENT, panel: true, content: 1.0 };

/// A notice rendered once (glyph + text, premultiplied BGRA); frames are
/// composed from it.
pub struct Card {
    pub w: usize,
    pub h: usize,
    pub scale: f32,
    /// Panel width in DIPs.
    pub w_dip: f32,
    content: Vec<[f32; 4]>,
}

impl Card {
    pub fn new(notice: &Notice, scale: f32) -> Self {
        let text = notice.text();
        let long = matches!(notice, Notice::Error(_));
        let (w_dip, h_dip) = if long {
            let (tw, th) = measure(&text, scale, (MAX_W - TEXT_X - 20.0) * scale);
            ((TEXT_X + tw / scale + 20.0).clamp(W, MAX_W), (th / scale + 36.0).max(H))
        } else {
            (W, H)
        };
        let (w, h) = ((w_dip * scale).round() as usize, (h_dip * scale).round() as usize);
        let mut content = vec![[0.0f32; 4]; w * h];
        let cy = h_dip / 2.0;
        match notice.glyph() {
            Glyph::Thumb => draw_thumb(&mut content, w, scale, notice.thumb().unwrap(), cy),
            Glyph::Ring { dim } => draw_glyph(&mut content, w, h, scale, cy, if dim { DIM } else { GREEN }, false),
            Glyph::Error => draw_glyph(&mut content, w, h, scale, cy, RED, true),
        }
        draw_text(&mut content, w, h, scale, &text, long);
        Self { w, h, scale, w_dip, content }
    }

    /// The frame for a look, premultiplied BGRA bytes.
    pub fn compose(&self, look: Look) -> Vec<u8> {
        let mut out = vec![0u8; self.w * self.h * 4];
        let bar_x0 = look.bar_off * self.w as f32;
        let bar_x1 = bar_x0 + look.bar_w * self.scale;
        for y in 0..self.h {
            for x in 0..self.w {
                let i = y * self.w + x;
                let mut px = if look.panel { [0.0, 0.0, 0.0, PANEL_ALPHA] } else { [0.0; 4] };
                if look.content > 0.0 {
                    let c = self.content[i].map(|v| v * look.content);
                    px = [c[0] + px[0] * (1.0 - c[3]), c[1] + px[1] * (1.0 - c[3]), c[2] + px[2] * (1.0 - c[3]), c[3] + px[3] * (1.0 - c[3])];
                }
                // The bar, with its edges anti-aliased.
                let fx = x as f32;
                let cov = ((fx + 1.0).min(bar_x1) - fx.max(bar_x0)).clamp(0.0, 1.0);
                if cov > 0.0 {
                    let g = GREEN.map(|v| v as f32 / 255.0);
                    px = [g[2] * cov + px[0] * (1.0 - cov), g[1] * cov + px[1] * (1.0 - cov), g[0] * cov + px[2] * (1.0 - cov), cov + px[3] * (1.0 - cov)];
                }
                for (k, v) in px.iter().enumerate() {
                    out[i * 4 + k] = (v * 255.0).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
        out
    }
}

fn over(dst: &mut [f32; 4], rgb: [u8; 3], a: f32) {
    let s = [rgb[2], rgb[1], rgb[0]].map(|v| v as f32 / 255.0 * a);
    for k in 0..3 {
        dst[k] = s[k] + dst[k] * (1.0 - a);
    }
    dst[3] = a + dst[3] * (1.0 - a);
}

/// The record ring (a circular arrow round a dot), or the error mark: drawn
/// from geometry with 4×4 supersampling so it's sharp at any scale.
fn draw_glyph(buf: &mut [[f32; 4]], w: usize, h: usize, scale: f32, cy: f32, rgb: [u8; 3], error: bool) {
    use std::f32::consts::PI;
    const R: f32 = 15.0;
    const STROKE: f32 = 3.2;
    // The arc runs clockwise from just past the bottom round to the right,
    // leaving the lower-right open; an arrowhead caps its end.
    let (a_start, a_end) = (100f32.to_radians(), (360.0f32 - 4.0).to_radians());
    let tip_angle = a_end - 2.0 * PI;
    let inside = |x: f32, y: f32| -> bool {
        let r = (x * x + y * y).sqrt();
        if error {
            let ring = (r - R).abs() < STROKE / 2.0;
            let bar = x.abs() < 1.7 && (-8.0..=2.5).contains(&y);
            let dot = x * x + (y - 6.5).powi(2) < 2.0f32.powi(2);
            return ring || bar || dot;
        }
        if r < 5.2 {
            return true;
        }
        let mut ang = y.atan2(x);
        if ang < a_start {
            ang += 2.0 * PI;
        }
        if (r - R).abs() < STROKE / 2.0 && ang <= a_end {
            return true;
        }
        // Round dot at the arc's start.
        let (sx, sy) = (R * a_start.cos(), R * a_start.sin());
        if (x - sx).powi(2) + (y - sy).powi(2) < 2.6f32.powi(2) {
            return true;
        }
        // Arrowhead at the end, pointing along the clockwise tangent.
        let (cx0, cy0) = (R * tip_angle.cos(), R * tip_angle.sin());
        let (nx, ny) = (tip_angle.cos(), tip_angle.sin()); // outward
        // Between the clockwise tangent (y is down) and outward, as drawn in the reference.
        let (tx, ty) = ((-ny + nx) * std::f32::consts::FRAC_1_SQRT_2, (nx + ny) * std::f32::consts::FRAC_1_SQRT_2);
        let (px, py) = (x - cx0, y - cy0);
        let along = px * tx + py * ty;
        let across = -px * ty + py * tx;
        (-1.0..7.0).contains(&along) && across.abs() < 5.5 * (1.0 - (along + 1.0) / 8.0)
    };
    let (cx_px, cy_px) = (ICON_CX * scale, cy * scale);
    let half = ICON / 2.0 * scale;
    let (x0, x1) = ((cx_px - half).floor().max(0.0) as usize, ((cx_px + half).ceil() as usize).min(w));
    let (y0, y1) = ((cy_px - half).floor().max(0.0) as usize, ((cy_px + half).ceil() as usize).min(h));
    for y in y0..y1 {
        for x in x0..x1 {
            let mut hits = 0;
            for sy in 0..4 {
                for sx in 0..4 {
                    let gx = (x as f32 + (sx as f32 + 0.5) / 4.0 - cx_px) / scale;
                    let gy = (y as f32 + (sy as f32 + 0.5) / 4.0 - cy_px) / scale;
                    hits += inside(gx, gy) as u32;
                }
            }
            if hits > 0 {
                over(&mut buf[y * w + x], rgb, hits as f32 / 16.0);
            }
        }
    }
}

/// The saved clip's last frame, squeezed into the 48 px square as in the reference.
fn draw_thumb(buf: &mut [[f32; 4]], w: usize, scale: f32, t: &Thumb, cy: f32) {
    let size = (ICON * scale).round() as usize;
    let x0 = ((ICON_CX - ICON / 2.0) * scale).round() as usize;
    let y0 = ((cy - ICON / 2.0) * scale).round() as usize;
    for y in 0..size {
        for x in 0..size {
            // Bilinear sample of the source.
            let fx = ((x as f32 + 0.5) / size as f32 * t.width as f32 - 0.5).max(0.0);
            let fy = ((y as f32 + 0.5) / size as f32 * t.height as f32 - 0.5).max(0.0);
            let (ix, iy) = (fx as usize, fy as usize);
            let (ix1, iy1) = ((ix + 1).min(t.width as usize - 1), (iy + 1).min(t.height as usize - 1));
            let (dx, dy) = (fx - ix as f32, fy - iy as f32);
            let at = |xx: usize, yy: usize, k: usize| t.bgra[(yy * t.width as usize + xx) * 4 + k] as f32 / 255.0;
            let mut px = [0.0; 4];
            for (k, v) in px.iter_mut().enumerate().take(3) {
                *v = at(ix, iy, k) * (1.0 - dx) * (1.0 - dy) + at(ix1, iy, k) * dx * (1.0 - dy) + at(ix, iy1, k) * (1.0 - dx) * dy + at(ix1, iy1, k) * dx * dy;
            }
            px[3] = 1.0;
            if let Some(d) = buf.get_mut((y0 + y) * w + x0 + x) {
                *d = px;
            }
        }
    }
}

fn font(scale: f32) -> windows::Win32::Graphics::Gdi::HFONT {
    unsafe {
        CreateFontW(
            -(FONT_PX * scale).round() as i32,
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_TT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            // Grayscale anti-aliasing: the coverage then doubles as alpha.
            ANTIALIASED_QUALITY,
            FF_DONTCARE.0 as u32,
            windows::core::w!("Segoe UI"),
        )
    }
}

/// A w×h 32-bit DIB selected into a fresh memory DC, black, with Segoe UI
/// selected; hands its DC and pixels to `f`.
fn with_dib<R>(w: usize, h: usize, scale: f32, f: impl FnOnce(HDC, &mut [u8]) -> R) -> R {
    unsafe {
        let dc = CreateCompatibleDC(None);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w.max(1) as i32,
                biHeight: -(h.max(1) as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0).expect("CreateDIBSection");
        let old = SelectObject(dc, bmp.into());
        let f_ = font(scale);
        let old_font = SelectObject(dc, f_.into());
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, windows::Win32::Foundation::COLORREF(0x00FF_FFFF));
        let px = std::slice::from_raw_parts_mut(bits as *mut u8, w.max(1) * h.max(1) * 4);
        let r = f(dc, px);
        SelectObject(dc, old_font);
        SelectObject(dc, old);
        let _ = DeleteObject(f_.into());
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
        r
    }
}

/// Size in pixels of `text` wrapped at `max_w` pixels.
fn measure(text: &str, scale: f32, max_w: f32) -> (f32, f32) {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    with_dib(1, 1, scale, |dc, _| {
        let mut r = RECT { left: 0, top: 0, right: max_w as i32, bottom: 0 };
        unsafe { DrawTextW(dc, &mut wide, &mut r, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX) };
        ((r.right - r.left) as f32, (r.bottom - r.top) as f32)
    })
}

fn draw_text(buf: &mut [[f32; 4]], w: usize, h: usize, scale: f32, text: &str, wrap: bool) {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    with_dib(w, h, scale, |dc, px| {
        let left = (TEXT_X * scale) as i32;
        let right = w as i32 - (16.0 * scale) as i32;
        unsafe {
            if wrap {
                let (_, th) = measure(text, scale, (right - left) as f32);
                let top = ((h as f32 - th) / 2.0).round() as i32;
                let mut r = RECT { left, top, right, bottom: top + th as i32 };
                DrawTextW(dc, &mut wide, &mut r, DT_WORDBREAK | DT_NOPREFIX);
            } else {
                let mut r = RECT { left, top: 0, right, bottom: h as i32 };
                DrawTextW(dc, &mut wide, &mut r, DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX);
            }
        }
        for (i, d) in buf.iter_mut().enumerate() {
            let cov = px[i * 4..i * 4 + 3].iter().copied().max().unwrap_or(0) as f32 / 255.0;
            if cov > 0.0 {
                over(d, TEXT, cov);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entrance_and_exit_are_continuous_and_finish() {
        assert_eq!(look_in(0.0, W).unwrap().bar_off, 1.0);
        let end_in = look_in(SLIDE_IN + COLLAPSE + FADE - 0.001, W).unwrap();
        assert!((end_in.bar_w - ACCENT).abs() < 0.01 && end_in.content > 0.99);
        assert!(look_in(1.0, W).is_none());
        assert!((look_out(0.0, W).unwrap().bar_w - ACCENT).abs() < 0.01, "exit starts from the shown accent");
        assert!(look_out(EXPAND + SLIDE_OUT + 0.01, W).is_none());
    }

    #[test]
    fn card_has_accent_text_and_glyph() {
        let card = Card::new(&Notice::RecordingStarted, 1.0);
        assert_eq!((card.w, card.h), (300, 90));
        let px = card.compose(SHOWN);
        let at = |x: usize, y: usize| &px[(y * 300 + x) * 4..(y * 300 + x) * 4 + 4];
        assert_eq!(at(2, 45), [0x00, 0xB9, 0x76, 255], "accent is #76B900 (BGRA)");
        assert_eq!(at(290, 5)[3], (PANEL_ALPHA * 255.0).round() as u8, "panel is translucent black");
        assert!(at(56, 45)[1] > 150, "green centre dot of the ring");
        let text_px = (107..200).flat_map(|x| (35..55).map(move |y| (x, y))).filter(|&(x, y)| at(x, y)[0] > 150).count();
        assert!(text_px > 50, "text drawn ({text_px} bright pixels)");
        // Scales with DPI.
        let big = Card::new(&Notice::ReplayOn, 1.5);
        assert_eq!((big.w, big.h), (450, 135));
    }
}
