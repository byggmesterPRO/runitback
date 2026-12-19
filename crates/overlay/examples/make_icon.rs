//! Renders the logo (crates/ui/assets/runitback.svg) to the app icon
//! (runitback.ico, PNG-compressed sizes 16–256) and a 512 px PNG:
//! `cargo run -p runitback-overlay --example make_icon -- <svg> <ico> <png>`.
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg;

fn png(svg: &usvg::Tree, size: u32) -> Vec<u8> {
    let mut p = Pixmap::new(size, size).unwrap();
    let s = size as f32 / svg.size().width();
    resvg::render(svg, Transform::from_scale(s, s), &mut p.as_mut());
    // tiny-skia is premultiplied; PNG wants straight alpha.
    let mut rgba = p.take();
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            for c in &mut px[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, size, size);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(&rgba).unwrap();
    out
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let svg = usvg::Tree::from_str(&std::fs::read_to_string(&a[1]).unwrap(), &usvg::Options::default()).unwrap();
    let sizes = [16u32, 20, 24, 32, 40, 48, 64, 128, 256];
    let images: Vec<Vec<u8>> = sizes.iter().map(|&s| png(&svg, s)).collect();
    let mut ico = vec![0, 0, 1, 0];
    ico.extend((sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (s, img) in sizes.iter().zip(&images) {
        let b = if *s >= 256 { 0 } else { *s as u8 };
        ico.extend([b, b, 0, 0]);
        ico.extend(1u16.to_le_bytes());
        ico.extend(32u16.to_le_bytes());
        ico.extend((img.len() as u32).to_le_bytes());
        ico.extend(offset.to_le_bytes());
        offset += img.len() as u32;
    }
    for img in &images {
        ico.extend(img);
    }
    std::fs::write(&a[2], ico).unwrap();
    std::fs::write(&a[3], png(&svg, 512)).unwrap();
}
