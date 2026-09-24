//! Artwork derivatives computed in Rust (never with CSS filters): a blurred
//! background and a color palette with an accent readable on dark themes.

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
}
