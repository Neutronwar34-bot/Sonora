//! Artwork derivatives computed in Rust (never with CSS filters): a blurred
//! background, a color palette with an accent readable on dark themes, and a
//! two-color (duotone) print for themes that want it.

use std::io::Cursor;

use image::imageops::FilterType;
use image::{ImageFormat, RgbImage};

use crate::images::{Palette, Swatch};
use crate::{Error, Result};

fn decode(bytes: &[u8]) -> Result<image::DynamicImage> {
    image::load_from_memory(bytes).map_err(|e| Error::Invalid(format!("image decode: {e}")))
}

/// 64×64 gaussian-blurred PNG.
pub fn blur(bytes: &[u8]) -> Result<Vec<u8>> {
    let img = decode(bytes)?
        .resize_to_fill(64, 64, FilterType::Triangle)
        .to_rgb8();
    let blurred = image::imageops::blur(&img, 6.0);
    let mut out = Vec::new();
    blurred
        .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
        .map_err(|e| Error::Invalid(format!("png encode: {e}")))?;
    Ok(out)
}

/// Parses `rrggbb` (no `#`).
pub fn parse_hex(text: &str) -> Option<[u8; 3]> {
    if text.len() != 6 {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(text.get(i..i + 2)?, 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

/// Two-color print: luminance with auto-levels (2nd–98th percentile) and a
/// contrast curve, mapped from `dark` to `light`. JPEG, `px` square.
pub fn duotone(bytes: &[u8], px: u32, dark: [u8; 3], light: [u8; 3]) -> Result<Vec<u8>> {
    let img = decode(bytes)?
        .resize_to_fill(px, px, FilterType::Triangle)
        .to_luma8();
    let mut hist = [0u32; 256];
    for p in img.pixels() {
        hist[usize::from(p[0])] += 1;
    }
    let total = img.width() * img.height();
    let level = |fraction: f32| {
        let target = (total as f32 * fraction) as u32;
        let mut acc = 0;
        for (v, n) in hist.iter().enumerate() {
            acc += n;
            if acc >= target {
                return v as f32;
            }
        }
        255.0
    };
    let (lo, hi) = (level(0.02), level(0.98).max(level(0.02) + 1.0));
    let mut out = RgbImage::new(img.width(), img.height());
    for (x, y, p) in img.enumerate_pixels() {
        let t = ((f32::from(p[0]) - lo) / (hi - lo)).clamp(0.0, 1.0);
        // Smoothstep pushes mid-tones apart, like a photocopy.
        let t = t * t * (3.0 - 2.0 * t);
        let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
        out.put_pixel(
            x,
            y,
            image::Rgb([
                mix(dark[0], light[0]),
                mix(dark[1], light[1]),
                mix(dark[2], light[2]),
            ]),
        );
    }
    let mut buf = Vec::new();
    let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 85);
    out.write_with_encoder(encoder)
        .map_err(|e| Error::Invalid(format!("jpeg encode: {e}")))?;
    Ok(buf)
}

/// Size of an aurora blob.
pub const BLOB_PX: u32 = 128;

/// An aurora blob (Aurora theme): `color` fading out radially with a
/// Gaussian profile, fully transparent at the edges. PNG with alpha; scaled
/// up by the page, never blurred live.
pub fn blob(color: [u8; 3]) -> Result<Vec<u8>> {
    let px = BLOB_PX;
    let c = (px as f32 - 1.0) / 2.0;
    let sigma = px as f32 * 0.2;
    let mut img = image::RgbaImage::new(px, px);
    for (x, y, p) in img.enumerate_pixels_mut() {
        let (dx, dy) = (x as f32 - c, y as f32 - c);
        let d2 = dx * dx + dy * dy;
        let a = (-d2 / (2.0 * sigma * sigma)).exp();
        // Fade the last ring to zero so no square edge shows when scaled up.
        let edge = (1.0 - (d2.sqrt() / c)).clamp(0.0, 1.0).min(0.25) / 0.25;
        *p = image::Rgba([
            color[0],
            color[1],
            color[2],
            (a * edge * 255.0).round() as u8,
        ]);
    }
    let mut buf = Vec::new();
    img.write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
        .map_err(|e| Error::Invalid(format!("png encode: {e}")))?;
    Ok(buf)
}

/// Characters from empty to full, for light text on a dark screen.
const ASCII_RAMP: &[u8] = b" .:-=+*#%@";

/// ASCII art: `cols` characters wide and half as many rows (terminal cells
/// are about twice as tall as wide), brighter pixels as denser characters.
pub fn ascii(bytes: &[u8], cols: u32) -> Result<String> {
    let cols = cols.clamp(8, 160);
    let rows = cols.div_ceil(2);
    let img = decode(bytes)?
        .resize_exact(cols, rows, FilterType::Triangle)
        .to_luma8();
    let (mut lo, mut hi) = (255u8, 0u8);
    for p in img.pixels() {
        lo = lo.min(p[0]);
        hi = hi.max(p[0]);
    }
    let span = f32::from(hi.saturating_sub(lo)).max(1.0);
    let last = (ASCII_RAMP.len() - 1) as f32;
    let mut out = String::with_capacity(((cols + 1) * rows) as usize);
    for y in 0..rows {
        for x in 0..cols {
            let t = f32::from(img.get_pixel(x, y)[0] - lo) / span;
            out.push(char::from(ASCII_RAMP[(t * last).round() as usize]));
        }
        out.push('\n');
    }
    Ok(out)
}

fn hex(c: [f32; 3]) -> String {
    format!(
        "#{:02x}{:02x}{:02x}",
        c[0].round() as u8,
        c[1].round() as u8,
        c[2].round() as u8
    )
}

// --- sRGB ↔ CIELAB (D65), enough precision for UI colors -------------------

fn to_linear(c: f32) -> f32 {
    let c = c / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn from_linear(c: f32) -> f32 {
    let c = if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (c.clamp(0.0, 1.0)) * 255.0
}

fn rgb_to_lab(c: [f32; 3]) -> [f32; 3] {
    let [r, g, b] = c.map(to_linear);
    let x = (0.412_456_4 * r + 0.357_576_1 * g + 0.180_437_5 * b) / 0.950_47;
    let y = 0.212_672_9 * r + 0.715_152_2 * g + 0.072_175 * b;
    let z = (0.019_333_9 * r + 0.119_192 * g + 0.950_304_1 * b) / 1.088_83;
    let f = |t: f32| {
        if t > 0.008_856 {
            t.cbrt()
        } else {
            7.787 * t + 16.0 / 116.0
        }
    };
    let (fx, fy, fz) = (f(x), f(y), f(z));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

/// Linear-light RGB (unclamped) for a Lab color.
fn lab_to_linear(lab: [f32; 3]) -> [f32; 3] {
    let fy = (lab[0] + 16.0) / 116.0;
    let fx = fy + lab[1] / 500.0;
    let fz = fy - lab[2] / 200.0;
    let inv = |t: f32| {
        if t.powi(3) > 0.008_856 {
            t.powi(3)
        } else {
            (t - 16.0 / 116.0) / 7.787
        }
    };
    let (x, y, z) = (inv(fx) * 0.950_47, inv(fy), inv(fz) * 1.088_83);
    [
        3.240_454_2 * x - 1.537_138_5 * y - 0.498_531_4 * z,
        -0.969_266 * x + 1.876_010_8 * y + 0.041_556 * z,
        0.055_643_4 * x - 0.204_025_9 * y + 1.057_225_2 * z,
    ]
}

/// Lab → sRGB keeping lightness: chroma is reduced until the color fits the gamut.
fn lab_to_rgb_in_gamut(lab: [f32; 3]) -> [f32; 3] {
    for step in 0..=40 {
        let k = 1.0 - step as f32 / 40.0;
        let lin = lab_to_linear([lab[0], lab[1] * k, lab[2] * k]);
        if lin.iter().all(|c| (-0.001..=1.001).contains(c)) {
            return lin.map(from_linear);
        }
    }
    lab_to_rgb(lab)
}

fn lab_to_rgb(lab: [f32; 3]) -> [f32; 3] {
    let fy = (lab[0] + 16.0) / 116.0;
    let fx = fy + lab[1] / 500.0;
    let fz = fy - lab[2] / 200.0;
    let inv = |t: f32| {
        if t.powi(3) > 0.008_856 {
            t.powi(3)
        } else {
            (t - 16.0 / 116.0) / 7.787
        }
    };
    let (x, y, z) = (inv(fx) * 0.950_47, inv(fy), inv(fz) * 1.088_83);
    let r = 3.240_454_2 * x - 1.537_138_5 * y - 0.498_531_4 * z;
    let g = -0.969_266 * x + 1.876_010_8 * y + 0.041_556 * z;
    let b = 0.055_643_4 * x - 0.204_025_9 * y + 1.057_225_2 * z;
    [from_linear(r), from_linear(g), from_linear(b)]
}

/// Chroma of a Lab color (how colorful it is).
fn chroma(lab: [f32; 3]) -> f32 {
    (lab[1] * lab[1] + lab[2] * lab[2]).sqrt()
}

/// K-means (k = 5) over a 32×32 thumbnail, deterministic initialization.
fn kmeans(img: &RgbImage) -> Vec<([f32; 3], usize)> {
    let pixels: Vec<[f32; 3]> = img
        .pixels()
        .map(|p| [p[0] as f32, p[1] as f32, p[2] as f32])
        .collect();
    let k = 5.min(pixels.len());
    if k == 0 {
        return Vec::new();
    }
    // Spread initial centers along the brightness-sorted pixels.
    let mut sorted = pixels.clone();
    sorted.sort_by(|a, b| (a[0] + a[1] + a[2]).total_cmp(&(b[0] + b[1] + b[2])));
    let mut centers: Vec<[f32; 3]> = (0..k)
        .map(|i| sorted[(i * 2 + 1) * sorted.len() / (k * 2)])
        .collect();
    let mut assign = vec![0usize; pixels.len()];
    for _ in 0..10 {
        for (i, p) in pixels.iter().enumerate() {
            assign[i] = (0..k)
                .min_by(|a, b| {
                    let d = |c: &[f32; 3]| (0..3).map(|j| (p[j] - c[j]).powi(2)).sum::<f32>();
                    d(&centers[*a]).total_cmp(&d(&centers[*b]))
                })
                .unwrap_or(0);
        }
        let mut sums = vec![[0f32; 3]; k];
        let mut counts = vec![0usize; k];
        for (p, &c) in pixels.iter().zip(&assign) {
            for j in 0..3 {
                sums[c][j] += p[j];
            }
            counts[c] += 1;
        }
        for c in 0..k {
            if counts[c] > 0 {
                centers[c] = sums[c].map(|s| s / counts[c] as f32);
            }
        }
    }
    let mut counts = vec![0usize; k];
    for &c in &assign {
        counts[c] += 1;
    }
    let mut out: Vec<([f32; 3], usize)> = centers
        .into_iter()
        .zip(counts)
        .filter(|c| c.1 > 0)
        .collect();
    out.sort_by_key(|c| std::cmp::Reverse(c.1));
    out
}

/// Palette with an accent: the most colorful significant swatch, moved to
/// L* 70 so it reads on the dark Neo background (spec: L* 65–75).
pub fn palette(bytes: &[u8]) -> Result<Palette> {
    let img = decode(bytes)?
        .resize_exact(32, 32, FilterType::Triangle)
        .to_rgb8();
    let clusters = kmeans(&img);
    let total: usize = clusters.iter().map(|c| c.1).sum::<usize>().max(1);
    let colors: Vec<Swatch> = clusters
        .iter()
        .map(|(c, n)| Swatch {
            hex: hex(*c),
            weight: *n as f32 / total as f32,
        })
        .collect();
    let accent = clusters
        .iter()
        .map(|(c, n)| (rgb_to_lab(*c), *n as f32 / total as f32))
        .filter(|(_, w)| *w >= 0.05)
        .max_by(|a, b| (chroma(a.0) * a.1.sqrt()).total_cmp(&(chroma(b.0) * b.1.sqrt())))
        .map(|(lab, _)| {
            // Grey artwork: keep the theme's default accent tone instead of a flat grey.
            if chroma(lab) < 12.0 {
                "#7d95ff".to_owned()
            } else {
                hex(lab_to_rgb_in_gamut([
                    lab[0].clamp(70.0, 75.0),
                    lab[1],
                    lab[2],
                ]))
            }
        })
        .unwrap_or_else(|| "#7d95ff".to_owned());
    Ok(Palette { colors, accent })
}

#[cfg(test)]
mod tests {
    use image::Rgb;

    use super::*;

    fn png(f: impl Fn(u32, u32) -> [u8; 3]) -> Vec<u8> {
        let img = RgbImage::from_fn(64, 64, |x, y| Rgb(f(x, y)));
        let mut out = Vec::new();
        img.write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
            .unwrap();
        out
    }

    #[test]
    fn lab_roundtrip() {
        for c in [
            [255.0, 0.0, 0.0],
            [20.0, 120.0, 200.0],
            [128.0, 128.0, 128.0],
        ] {
            let back = lab_to_rgb(rgb_to_lab(c));
            for j in 0..3 {
                assert!((back[j] - c[j]).abs() < 1.5, "{c:?} → {back:?}");
            }
        }
    }

    #[test]
    fn palette_finds_dominant_colors_and_a_bright_accent() {
        // 75% dark blue background, 25% red stripe.
        let img = png(|x, _| if x < 48 { [10, 20, 60] } else { [220, 30, 30] });
        let p = palette(&img).unwrap();
        assert!(p.colors.len() >= 2);
        assert!(p.colors[0].weight > 0.6);
        let accent_lab = {
            let h = &p.accent[1..];
            let v: Vec<f32> = (0..3)
                .map(|i| u8::from_str_radix(&h[i * 2..i * 2 + 2], 16).unwrap() as f32)
                .collect();
            rgb_to_lab([v[0], v[1], v[2]])
        };
        assert!(
            (65.0..=76.0).contains(&accent_lab[0]),
            "L* {}",
            accent_lab[0]
        );
    }

    #[test]
    fn grey_artwork_falls_back_to_default_accent() {
        let p = palette(&png(|x, y| {
            let v = ((x + y) * 2) as u8;
            [v, v, v]
        }))
        .unwrap();
        assert_eq!(p.accent, "#7d95ff");
    }

    #[test]
    fn blur_outputs_small_png() {
        let out = blur(&png(|x, _| {
            if x % 2 == 0 {
                [0, 0, 0]
            } else {
                [255, 255, 255]
            }
        }))
        .unwrap();
        let img = image::load_from_memory(&out).unwrap();
        assert_eq!((img.width(), img.height()), (64, 64));
        // Stripes become a flat grey.
        let px = img.to_rgb8().get_pixel(32, 32)[0];
        assert!((90..=165).contains(&px), "{px}");
    }

    #[test]
    fn duotone_maps_dark_and_light_to_the_two_colors() {
        let mut img = RgbImage::new(8, 8);
        for (x, _, p) in img.enumerate_pixels_mut() {
            *p = if x < 4 {
                image::Rgb([0, 0, 0])
            } else {
                image::Rgb([255, 255, 255])
            };
        }
        let mut png = Vec::new();
        img.write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
            .unwrap();
        let out = duotone(&png, 64, [0x14, 0x14, 0x14], [0xff, 0x3e, 0xa5]).unwrap();
        let back = image::load_from_memory(&out).unwrap().to_rgb8();
        assert_eq!(back.dimensions(), (64, 64));
        let near =
            |p: &image::Rgb<u8>, c: [u8; 3]| p.0.iter().zip(c).all(|(a, b)| a.abs_diff(b) < 24);
        assert!(near(back.get_pixel(4, 32), [0x14, 0x14, 0x14]));
        assert!(near(back.get_pixel(60, 32), [0xff, 0x3e, 0xa5]));
    }

    #[test]
    fn hex_colors() {
        assert_eq!(parse_hex("FF3EA5"), Some([0xff, 0x3e, 0xa5]));
        assert_eq!(parse_hex("141414"), Some([0x14, 0x14, 0x14]));
        assert_eq!(parse_hex("xyz"), None);
        assert_eq!(parse_hex("12345G"), None);
    }

    #[test]
    fn ascii_art_has_the_grid_and_maps_brightness() {
        let mut img = RgbImage::new(16, 16);
        for (x, _, p) in img.enumerate_pixels_mut() {
            *p = if x < 8 {
                image::Rgb([0, 0, 0])
            } else {
                image::Rgb([255, 255, 255])
            };
        }
        let mut png = Vec::new();
        img.write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
            .unwrap();
        let art = ascii(&png, 16).unwrap();
        let lines: Vec<&str> = art.lines().collect();
        assert_eq!(lines.len(), 8);
        assert!(lines.iter().all(|l| l.len() == 16));
        assert!(lines[4].starts_with(' '), "dark → blank: {:?}", lines[4]);
        assert!(lines[4].ends_with('@'), "bright → dense: {:?}", lines[4]);
    }

    #[test]
    fn blob_is_opaque_in_the_middle_and_clear_at_the_edges() {
        let png = blob([0xff, 0x3e, 0xa5]).unwrap();
        let img = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(img.dimensions(), (BLOB_PX, BLOB_PX));
        let centre = img.get_pixel(64, 64);
        assert_eq!(&centre.0[..3], &[0xff, 0x3e, 0xa5]);
        assert!(centre.0[3] > 240, "{centre:?}");
        assert_eq!(img.get_pixel(0, 0).0[3], 0);
        assert_eq!(img.get_pixel(127, 64).0[3], 0);
    }
}
