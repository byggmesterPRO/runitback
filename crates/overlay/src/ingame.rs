//! The main menu drawn to pixels, for the in-game overlay (see
//! `crates/hook`): the same layout as the window's main menu
//! (`crates/ui/src/front.rs`, reference coordinates at 1080p scaled by
//! height / 1080), with the keyboard focus drawn as the hover look.

use resvg::tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Rect, Transform};
use resvg::usvg;
use windows::Win32::Foundation::{COLORREF, SIZE};
use windows::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DIB_RGB_COLORS, DeleteDC, DeleteObject, FF_DONTCARE, GetTextExtentPoint32W, GetTextMetricsW,
    OUT_TT_PRECIS, SelectObject, SetBkMode, SetTextColor, TEXTMETRICW, TRANSPARENT, TextOutW,
};

const PANEL_ALPHA: u8 = 222;
const BOLD: f32 = 17.9;
const STATUS: f32 = 15.6;
const HOTKEY: f32 = 11.4;
const MENU_TEXT: f32 = 15.6;
/// Segoe UI's cap height, as a fraction of the font size.
const CAP: f32 = 0.70;

/// The cells, in reference pixels (x, y, w, h): screenshot, window, screenshot
/// settings; the replay, record and broadcast tiles; performance, gallery,
/// microphone, camera, settings.
pub const CELLS: [(f32, f32, f32, f32); 11] = [
    (320.0, 160.0, 240.0, 80.0),
    (320.0, 240.0, 240.0, 80.0),
    (320.0, 320.0, 240.0, 80.0),
    (600.0, 160.0, 240.0, 240.0),
    (840.0, 160.0, 240.0, 240.0),
    (1080.0, 160.0, 240.0, 240.0),
    (1360.0, 160.0, 240.0, 80.0),
    (1360.0, 240.0, 240.0, 80.0),
    (1360.0, 320.0, 80.0, 80.0),
    (1440.0, 320.0, 80.0, 80.0),
    (1520.0, 320.0, 80.0, 80.0),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RowGlyph {
    Play,
    Stop,
    Pause,
}

#[derive(Clone, Debug)]
pub struct Row {
    pub label: String,
    pub glyph: Option<RowGlyph>,
    pub hotkey: String,
}

/// An open tile's menu: under cell `cell` (3–5, or 8 for the microphone).
#[derive(Clone, Debug)]
pub struct OpenMenu {
    pub cell: usize,
    pub rows: Vec<Row>,
    pub selected: usize,
}

#[derive(Clone, Debug)]
pub struct Tile {
    pub title: &'static str,
    pub status: String,
    pub active: bool,
}

/// Everything the menu shows.
#[derive(Clone, Debug)]
pub struct MenuModel {
    pub title: String,
    pub tint: [u8; 3],
    pub shot_hotkey: String,
    pub window_hotkey: String,
    pub tiles: [Tile; 3],
    pub mic_on: bool,
    /// The cell with the keyboard focus (an index into `CELLS`).
    pub focus: usize,
    pub open: Option<OpenMenu>,
    /// Cells that don't work in a game (drawn dimmed).
    pub disabled: Vec<usize>,
    pub hint: String,
}

const SVG_SCREENSHOT: &str = include_str!("../../ui/assets/menu/screenshot.svg");
const SVG_WINDOW: &str = include_str!("../../ui/assets/menu/window.svg");
const SVG_GEAR: &str = include_str!("../../ui/assets/menu/gear.svg");
const SVG_REPLAY: &str = include_str!("../../ui/assets/menu/replay.svg");
const SVG_RECORD: &str = include_str!("../../ui/assets/menu/record.svg");
const SVG_STREAM: &str = include_str!("../../ui/assets/menu/stream.svg");
const SVG_BARS: &str = include_str!("../../ui/assets/menu/bars.svg");
const SVG_GALLERY: &str = include_str!("../../ui/assets/menu/gallery.svg");
const SVG_MIC: &str = include_str!("../../ui/assets/menu/mic.svg");
const SVG_MIC_OFF: &str = include_str!("../../ui/assets/menu/mic-off.svg");
const SVG_CAMERA_OFF: &str = include_str!("../../ui/assets/menu/camera-off.svg");
const SVG_CLOSE: &str = include_str!("../../ui/assets/menu/close.svg");

/// Reference pixels → frame pixels.
struct Geo {
    k: f32,
    mid: f32,
}

impl Geo {
    fn x(&self, v: f32) -> f32 {
        (self.mid + (v - 960.0) * self.k).round()
    }
    fn y(&self, v: f32) -> f32 {
        (v * self.k).round()
    }
    fn l(&self, v: f32) -> f32 {
        (v * self.k).round()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Align {
    Left,
    Centre,
    Right,
}

fn rgb(c: [u8; 3], a: u8) -> Color {
    Color::from_rgba8(c[0], c[1], c[2], a)
}

fn grey(v: u8) -> [u8; 3] {
    [v, v, v]
}

fn fill(p: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, c: Color) {
    if let Some(r) = Rect::from_xywh(x, y, w, h) {
        let mut paint = Paint::default();
        paint.set_color(c);
        p.fill_rect(r, &paint, Transform::identity(), None);
    }
}

/// A `t`-thick outline drawn inside the rect.
fn outline(p: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, t: f32, c: Color) {
    fill(p, x, y, w, t, c);
    fill(p, x, y + h - t, w, t, c);
    fill(p, x, y + t, t, h - 2.0 * t, c);
    fill(p, x + w - t, y + t, t, h - 2.0 * t, c);
}

/// An SVG in the box (x0, y0)–(x1, y1), reference pixels, recoloured.
fn svg(p: &mut Pixmap, g: &Geo, src: &str, x0: f32, y0: f32, x1: f32, y1: f32, color: [u8; 3], alpha: f32) {
    let hex = format!("#{:02x}{:02x}{:02x}", color[0], color[1], color[2]);
    let src = src.replace("currentColor", &hex).replace("#fff\"", &format!("{hex}\"")).replace("#ffffff", &hex);
    let Ok(tree) = usvg::Tree::from_str(&src, &usvg::Options::default()) else { return };
    let (bw, bh) = (g.l(x1 - x0 + 1.0), g.l(y1 - y0 + 1.0));
    let size = tree.size();
    let Some(mut icon) = Pixmap::new(bw.max(1.0) as u32, bh.max(1.0) as u32) else { return };
    resvg::render(&tree, Transform::from_scale(bw / size.width(), bh / size.height()), &mut icon.as_mut());
    p.draw_pixmap(g.x(x0) as i32, g.y(y0) as i32, icon.as_ref(), &resvg::tiny_skia::PixmapPaint { opacity: alpha, ..Default::default() }, Transform::identity(), None);
}

/// Text whose cap height starts at `cap_top` (frame pixels), like
/// `front::text`; `x` is its left edge, centre or right edge.
fn text(p: &mut Pixmap, s: &str, x: f32, cap_top: f32, size_px: f32, bold: bool, color: [u8; 3], align: Align) {
    if s.is_empty() || size_px < 1.0 {
        return;
    }
    let wide: Vec<u16> = s.encode_utf16().collect();
    unsafe {
        let dc = CreateCompatibleDC(None);
        let font = CreateFontW(
            -(size_px.round() as i32),
            0,
            0,
            0,
            if bold { 700 } else { 400 },
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_TT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            // Greyscale anti-aliasing: the coverage doubles as alpha.
            ANTIALIASED_QUALITY,
            FF_DONTCARE.0 as u32,
            windows::core::w!("Segoe UI"),
        );
        let old_font = SelectObject(dc, font.into());
        let mut ext = SIZE::default();
        let _ = GetTextExtentPoint32W(dc, &wide, &mut ext);
        let mut tm = TEXTMETRICW::default();
        let _ = GetTextMetricsW(dc, &mut tm);
        let (w, h) = (ext.cx.max(1) as usize + 4, ext.cy.max(1) as usize + 2);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w as i32, biHeight: -(h as i32), biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let Ok(bmp) = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            SelectObject(dc, old_font);
            let _ = DeleteObject(font.into());
            let _ = DeleteDC(dc);
            return;
        };
        let old = SelectObject(dc, bmp.into());
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(0x00FF_FFFF));
        let _ = TextOutW(dc, 2, 1, &wide);
        let cov = std::slice::from_raw_parts(bits as *const u8, w * h * 4);
        let left = match align {
            Align::Left => x,
            Align::Centre => x - ext.cx as f32 / 2.0,
            Align::Right => x - ext.cx as f32,
        }
        .round() as i32
            - 2;
        let top = (cap_top - (tm.tmAscent as f32 - CAP * size_px)).round() as i32 - 1;
        blend_coverage(p, cov, w, h, left, top, color);
        SelectObject(dc, old);
        SelectObject(dc, old_font);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteObject(font.into());
        let _ = DeleteDC(dc);
    }
}

/// Paints `color` through a coverage mask (GDI's white-on-black text).
fn blend_coverage(p: &mut Pixmap, cov: &[u8], w: usize, h: usize, left: i32, top: i32, color: [u8; 3]) {
    let (pw, ph) = (p.width() as i32, p.height() as i32);
    let data = p.data_mut();
    for y in 0..h as i32 {
        let py = top + y;
        if py < 0 || py >= ph {
            continue;
        }
        for x in 0..w as i32 {
            let px = left + x;
            if px < 0 || px >= pw {
                continue;
            }
            let i = (y as usize * w + x as usize) * 4;
            let a = cov[i].max(cov[i + 1]).max(cov[i + 2]) as u32;
            if a == 0 {
                continue;
            }
            let d = ((py * pw + px) * 4) as usize;
            for k in 0..3 {
                data[d + k] = ((color[k] as u32 * a + data[d + k] as u32 * (255 - a)) / 255) as u8;
            }
            data[d + 3] = (a + data[d + 3] as u32 * (255 - a) / 255) as u8;
        }
    }
}

fn row_glyph(p: &mut Pixmap, glyph: RowGlyph, cx: f32, cy: f32, s: f32) {
    let mut paint = Paint::default();
    paint.set_color(Color::WHITE);
    paint.anti_alias = true;
    let h = s / 2.0;
    match glyph {
        RowGlyph::Stop => fill(p, cx - h * 0.8, cy - h * 0.8, s * 0.8, s * 0.8, Color::WHITE),
        RowGlyph::Pause => {
            fill(p, cx - h * 0.8, cy - h, s * 0.3, s, Color::WHITE);
            fill(p, cx + h * 0.2, cy - h, s * 0.3, s, Color::WHITE);
        }
        RowGlyph::Play => {
            let mut b = PathBuilder::new();
            b.move_to(cx - h * 0.7, cy - h);
            b.line_to(cx + h, cy);
            b.line_to(cx - h * 0.7, cy + h);
            b.close();
            if let Some(path) = b.finish() {
                p.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
            }
        }
    }
}

/// The menu at `w`×`h`, premultiplied BGRA.
pub fn render_menu(m: &MenuModel, w: u32, h: u32) -> Vec<u8> {
    let Some(mut p) = Pixmap::new(w.max(1), h.max(1)) else { return Vec::new() };
    let g = Geo { k: h as f32 / 1080.0, mid: w as f32 / 2.0 };
    let white = [255, 255, 255];
    let tint = m.tint;
    let black = Color::from_rgba8(0, 0, 0, 255);

    // The dimmed game behind, and the title bar.
    fill(&mut p, 0.0, 0.0, w as f32, h as f32, Color::from_rgba8(0, 0, 0, 128));
    fill(&mut p, 0.0, 0.0, w as f32, g.l(80.0), Color::from_rgba8(0, 0, 0, 235));
    text(&mut p, &m.title, g.x(966.0), g.y(30.0), 31.9 * g.k, true, white, Align::Centre);
    svg(&mut p, &g, SVG_CLOSE, 1872.0, 32.0, 1887.0, 47.0, white, 1.0);

    for (x0, x1) in [(320.0, 560.0), (600.0, 1320.0), (1360.0, 1600.0)] {
        fill(&mut p, g.x(x0), g.y(160.0), g.l(x1 - x0), g.l(240.0), Color::from_rgba8(0, 0, 0, PANEL_ALPHA));
    }

    // Focus and the open tile.
    let open_cell = m.open.as_ref().map(|o| o.cell);
    for (i, &(x0, y0, cw, ch)) in CELLS.iter().enumerate() {
        let (x, y, cw, ch) = (g.x(x0), g.y(y0), g.l(cw), g.l(ch));
        let t = g.l(3.0).max(1.0);
        if open_cell == Some(i) {
            fill(&mut p, x, y, cw, ch, black);
            if ch > g.l(100.0) {
                fill(&mut p, x, y, cw, t, rgb(tint, 255));
            } else {
                outline(&mut p, x, y, cw, ch, t, rgb(tint, 255));
            }
        } else if m.focus == i && open_cell.is_none() {
            fill(&mut p, x, y, cw, ch, black);
            outline(&mut p, x, y, cw, ch, t, rgb(tint, 255));
        }
    }

    let dim = |i: usize| if m.disabled.contains(&i) { 0.35 } else { 1.0 };
    let shade = |c: [u8; 3], i: usize| c.map(|v| (v as f32 * dim(i)) as u8);

    // Left column.
    svg(&mut p, &g, SVG_SCREENSHOT, 349.0, 182.0, 384.0, 217.0, white, dim(0));
    text(&mut p, "Screenshot", g.x(401.0), g.y(185.0), BOLD * g.k, true, shade(white, 0), Align::Left);
    text(&mut p, &m.shot_hotkey, g.x(401.0), g.y(208.0), HOTKEY * g.k, false, grey(128), Align::Left);
    svg(&mut p, &g, SVG_WINDOW, 347.0, 262.0, 386.0, 297.0, white, dim(1));
    text(&mut p, "Window", g.x(401.0), g.y(265.0), BOLD * g.k, true, shade(white, 1), Align::Left);
    text(&mut p, &m.window_hotkey, g.x(401.0), g.y(288.0), HOTKEY * g.k, false, grey(128), Align::Left);
    svg(&mut p, &g, SVG_GEAR, 348.0, 341.0, 385.0, 378.0, white, dim(2));
    text(&mut p, "Settings", g.x(401.0), g.y(345.0), BOLD * g.k, true, shade(white, 2), Align::Left);
    text(&mut p, "Screenshots", g.x(401.0), g.y(368.0), HOTKEY * g.k, false, shade(grey(128), 2), Align::Left);

    // The tiles.
    let icons = [(SVG_REPLAY, 676.0, 225.0, 764.0, 333.0), (SVG_RECORD, 917.0, 236.0, 1014.0, 328.0), (SVG_STREAM, 1150.0, 230.0, 1249.0, 328.0)];
    for (i, t) in m.tiles.iter().enumerate() {
        let cx = 600.0 + 240.0 * i as f32 + 120.0;
        let color = if t.active { tint } else { white };
        text(&mut p, t.title, g.x(cx + 1.0), g.y(185.0), BOLD * g.k, true, shade(white, 3 + i), Align::Centre);
        let (src, x0, y0, x1, y1) = icons[i];
        svg(&mut p, &g, src, x0, y0, x1, y1, color, dim(3 + i));
        text(&mut p, &t.status, g.x(cx), g.y(363.0), STATUS * g.k, t.active, if t.active { tint } else { grey(145) }, Align::Centre);
    }

    // Right column.
    svg(&mut p, &g, SVG_BARS, 1391.0, 184.0, 1422.0, 215.0, white, dim(6));
    text(&mut p, "Performance", g.x(1440.0), g.y(193.0), BOLD * g.k, true, shade(white, 6), Align::Left);
    svg(&mut p, &g, SVG_GALLERY, 1387.0, 260.0, 1426.0, 299.0, white, dim(7));
    text(&mut p, "Gallery", g.x(1440.0), g.y(273.0), BOLD * g.k, true, shade(white, 7), Align::Left);
    svg(&mut p, &g, if m.mic_on { SVG_MIC } else { SVG_MIC_OFF }, 1385.0, 340.0, 1414.0, 379.0, white, dim(8));
    svg(&mut p, &g, SVG_CAMERA_OFF, 1460.0, 345.0, 1499.0, 374.0, white, dim(9));
    svg(&mut p, &g, SVG_GEAR, 1540.0, 340.0, 1579.0, 379.0, white, dim(10));

    // The open menu: 44 px rows, glyph at 15 px, label at 41 px, hotkey
    // ending 14 px from the right, a hairline between rows.
    if let Some(o) = &m.open {
        let x0 = CELLS[o.cell].0;
        let (x, w_) = (g.x(x0), g.l(240.0));
        let t = g.l(3.0).max(1.0);
        for (i, r) in o.rows.iter().enumerate() {
            let y = g.y(400.0 + 44.0 * i as f32);
            let rh = g.l(44.0);
            fill(&mut p, x, y, w_, rh, black);
            if i > 0 {
                fill(&mut p, x, y, w_, 1.0, Color::from_rgba8(40, 40, 40, 255));
            }
            if i == o.selected {
                outline(&mut p, x, y, w_, rh, t, rgb(tint, 255));
            }
            let mid = y + rh / 2.0;
            if let Some(gl) = r.glyph {
                row_glyph(&mut p, gl, x + g.l(15.0) + g.l(7.0), mid, g.l(14.0));
            }
            text(&mut p, &r.label, x + g.l(41.0), mid - CAP * MENU_TEXT * g.k / 2.0, MENU_TEXT * g.k, false, white, Align::Left);
            text(&mut p, &r.hotkey, x + w_ - g.l(14.0), mid - CAP * HOTKEY * g.k / 2.0, HOTKEY * g.k, false, grey(160), Align::Right);
        }
    }

    text(&mut p, &m.hint, g.x(960.0), g.y(1030.0), 15.6 * g.k, false, grey(200), Align::Centre);

    // tiny-skia is RGBA; the hook wants BGRA (both premultiplied).
    let mut out = p.take();
    for px in out.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_renders_at_any_size() {
        let tile = |t| Tile { title: t, status: "Off".into(), active: false };
        let m = MenuModel {
            title: "RunItBack".into(),
            tint: [0x76, 0xB9, 0x00],
            shot_hotkey: "Alt+F1".into(),
            window_hotkey: String::new(),
            tiles: [tile("Instant Replay"), tile("Record"), tile("Broadcast LIVE")],
            mic_on: true,
            focus: 3,
            open: Some(OpenMenu { cell: 3, rows: vec![Row { label: "Turn on".into(), glyph: Some(RowGlyph::Play), hotkey: "Alt+F10".into() }], selected: 0 }),
            disabled: vec![6, 7],
            hint: "Enter select".into(),
        };
        for (w, h) in [(1920, 1080), (1280, 960), (800, 600)] {
            let px = render_menu(&m, w, h);
            assert_eq!(px.len(), (w * h * 4) as usize);
            // The title bar is near-opaque black; the open tile's bar is the tint (BGRA).
            let at = |x: u32, y: u32| &px[((y * w + x) * 4) as usize..][..4];
            assert!(at(5, 5)[3] > 200, "title bar");
            let k = h as f32 / 1080.0;
            let bar_x = (w as f32 / 2.0 + (720.0 - 960.0) * k) as u32;
            assert_eq!(&at(bar_x, (161.0 * k) as u32)[..3], &[0x00, 0xB9, 0x76], "tint bar at {w}x{h}");
        }
    }
}
