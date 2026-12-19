//! gpu-screen-recorder-ui's theme (`src/Theme.cpp`): sizes are fractions of
//! the overlay's height in physical pixels, colours are its `ColorTheme`, and
//! icons are its PNGs, tinted where it tints them.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use gpui_kit::*;

/// GSR's colours. `tint` is the GPU vendor's colour unless the user picked one.
#[derive(Clone, Copy)]
pub struct Colors {
    pub tint: Rgba,
    pub page_bg: Rgba,
    pub panel_bg: Rgba,
    pub widget_bg: Rgba,
    pub text: Rgba,
}

pub fn rgba8(r: u8, g: u8, b: u8, a: u8) -> Rgba {
    Rgba { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: a as f32 / 255.0 }
}

/// `tint_color` from the config ("amd" red, "nvidia" green, "intel" blue),
/// else the GPU vendor's colour, as `gpu_vendor_to_color`.
pub fn tint_for(setting: &str, vendor: Option<&str>) -> Rgba {
    let key = if setting.is_empty() { vendor.unwrap_or("") } else { setting };
    match key.to_ascii_lowercase().as_str() {
        "nvidia" => rgba8(118, 185, 0, 255),
        "intel" => rgba8(8, 109, 183, 255),
        _ => rgba8(221, 0, 49, 255),
    }
}

pub fn colors(tint: Rgba) -> Colors {
    Colors { tint, page_bg: rgba8(38, 43, 47, 255), panel_bg: rgba8(25, 30, 34, 255), widget_bg: rgba8(0, 0, 0, 120), text: rgba8(255, 255, 255, 255) }
}

/// Lengths for one frame: GSR multiplies fractions by the window height in
/// physical pixels and floors; GPUI wants logical pixels.
#[derive(Clone, Copy)]
pub struct Scale {
    /// Window height in physical pixels (GSR's `scale_height`).
    pub h: f32,
    /// Physical pixels per logical pixel.
    pub sf: f32,
    pub rounded: bool,
}

impl Scale {
    pub fn new(window: &Window, rounded: bool) -> Self {
        let vp = window.viewport_size();
        let sf = window.scale_factor();
        Self { h: f32::from(vp.height) * sf, sf, rounded }
    }

    /// `floor(fraction × height)` in logical pixels.
    pub fn s(&self, fraction: f32) -> Pixels {
        px((fraction * self.h).floor() / self.sf)
    }

    /// Physical pixels → logical.
    pub fn p(&self, physical: f32) -> Pixels {
        px(physical / self.sf)
    }

    /// GSR's font descriptions: `max(min, h·k)/1.8` points, at 96 dpi.
    fn font(&self, min: f32, k: f32) -> Pixels {
        let pt = ((min.max(self.h * k)) / 1.8).round();
        px(pt * 96.0 / 72.0 / self.sf)
    }

    pub fn title(&self) -> Pixels {
        self.font(16.0, 0.019)
    }

    pub fn top_bar(&self) -> Pixels {
        self.font(23.0, 0.03)
    }

    pub fn body(&self) -> Pixels {
        self.font(13.0, 0.015)
    }

    /// `get_text_widget_padding`: (horizontal, vertical).
    pub fn text_padding(&self) -> (Pixels, Pixels) {
        (self.p((0.008333 * self.h).round()), self.p((0.00463 * self.h).round()))
    }

    /// The squircle radius GSR's shader uses (`radius_scale` 0.015).
    pub fn radius(&self) -> Pixels {
        if self.rounded { self.s(0.015) } else { px(0.0) }
    }

    /// A little less for small widgets, as the shader caps it at ¾ of the short side.
    pub fn radius_small(&self) -> Pixels {
        if self.rounded { self.s(0.005) } else { px(0.0) }
    }
}

pub const FONT: &str = "Segoe UI";

// --- Icons -------------------------------------------------------------------

macro_rules! icons {
    ($($name:ident),* $(,)?) => {
        #[allow(non_camel_case_types, dead_code)]
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
        pub enum Icon { $($name),* }
        impl Icon {
            fn bytes(self) -> &'static [u8] {
                match self { $(Icon::$name => include_bytes!(concat!("../assets/gsr/", stringify!($name), ".png")),)* }
            }
        }
    };
}

icons!(
    checkbox_background,
    checkbox_circle,
    combobox_arrow,
    cross,
    folder,
    up_arrow,
    gpu_screen_recorder_logo,
    masked,
    unmasked,
    pause,
    play,
    record,
    replay,
    stream,
    save,
    screenshot,
    screenshot_small,
    settings,
    settings_extra_small,
    settings_small,
    stop,
    trash,
    info,
    warning,
    tray_idle,
    tray_paused,
    tray_recording,
);

struct Decoded {
    rgba: image::RgbaImage,
}

fn decoded(icon: Icon) -> &'static Decoded {
    static CACHE: OnceLock<Mutex<HashMap<Icon, &'static Decoded>>> = OnceLock::new();
    let mut map = CACHE.get_or_init(Default::default).lock().unwrap();
    map.entry(icon)
        .or_insert_with(|| {
            let rgba = image::load_from_memory(icon.bytes()).map(|i| i.to_rgba8()).unwrap_or_else(|_| image::RgbaImage::new(1, 1));
            Box::leak(Box::new(Decoded { rgba }))
        })
}

/// Width/height of an icon, for sizing it by height as GSR's sprites do.
pub fn aspect(icon: Icon) -> f32 {
    let d = &decoded(icon).rgba;
    d.width() as f32 / d.height().max(1) as f32
}

/// The icon multiplied by `color` (GSR's `sprite.set_color`), cached.
pub fn image(icon: Icon, color: Rgba) -> Arc<Image> {
    static CACHE: OnceLock<Mutex<HashMap<(Icon, [u8; 4]), Arc<Image>>>> = OnceLock::new();
    let key = [color.r, color.g, color.b, color.a].map(|v| (v * 255.0).round() as u8);
    let mut map = CACHE.get_or_init(Default::default).lock().unwrap();
    map.entry((icon, key))
        .or_insert_with(|| {
            let mut img = decoded(icon).rgba.clone();
            if key != [255; 4] {
                for p in img.pixels_mut() {
                    for c in 0..4 {
                        p.0[c] = ((p.0[c] as u16 * key[c] as u16) / 255) as u8;
                    }
                }
            }
            let mut png = Vec::new();
            let _ = img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png);
            Arc::new(Image::from_bytes(ImageFormat::Png, png))
        })
        .clone()
}

/// An icon element `height` tall, tinted.
pub fn icon(icon: Icon, height: Pixels, color: Rgba) -> Img {
    img(image(icon, color)).h(height).w(height * aspect(icon)).flex_none()
}

pub fn white() -> Rgba {
    rgba8(255, 255, 255, 255)
}

/// `color` with its alpha replaced.
pub fn with_alpha(c: Rgba, a: u8) -> Rgba {
    Rgba { a: a as f32 / 255.0, ..c }
}

/// GSR's `color_multiply_ignore_alpha`.
pub fn darken(c: Rgba, k: f32) -> Rgba {
    Rgba { r: c.r * k, g: c.g * k, b: c.b * k, a: c.a }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: that brings gpui's `#[test]` attribute along.
    use super::{Icon, Scale, aspect, image, rgba8, white};

    #[test]
    fn sizes_match_gsr_at_1080p() {
        let s = Scale { h: 1080.0, sf: 1.0, rounded: true };
        assert_eq!(f32::from(s.s(0.2)), 216.0, "front page tile: height / 5");
        assert_eq!(f32::from(s.s(0.06)), 64.0, "top bar");
        // 11 pt, 18 pt and 9 pt at 96 dpi.
        assert!((f32::from(s.title()) - 14.67).abs() < 0.01);
        assert!((f32::from(s.top_bar()) - 24.0).abs() < 0.01);
        assert!((f32::from(s.body()) - 12.0).abs() < 0.01);
        // A 150 % monitor: same physical sizes, in logical pixels.
        let s2 = Scale { h: 1620.0, sf: 1.5, rounded: true };
        assert_eq!(f32::from(s2.s(0.2)), 216.0);
    }

    #[test]
    fn icons_decode_and_tint() {
        assert!((aspect(Icon::checkbox_background) - 2.0).abs() < 0.01);
        let a = image(Icon::play, white());
        let b = image(Icon::play, rgba8(118, 185, 0, 255));
        assert_ne!(a.id, b.id);
        assert_eq!(image(Icon::play, white()).id, a.id, "cached");
    }
}
