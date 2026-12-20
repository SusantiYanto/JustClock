use justclock_core::Rgba;
use tiny_skia::{Color, Pixmap, PremultipliedColorU8};

/// Converts `justclock_core::Rgba` into a `tiny_skia::Color`.
#[must_use]
pub fn to_skia_color(c: Rgba) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, c.a)
}

/// Converts straight RGBA into premultiplied RGBA u8.
#[must_use]
pub fn premultiply(c: Rgba) -> PremultipliedColorU8 {
    let a = u16::from(c.a);
    let r = ((u16::from(c.r) * a + 127) / 255) as u8;
    let g = ((u16::from(c.g) * a + 127) / 255) as u8;
    let b = ((u16::from(c.b) * a + 127) / 255) as u8;
    PremultipliedColorU8::from_rgba(r, g, b, c.a).unwrap_or(PremultipliedColorU8::TRANSPARENT)
}

/// Fast tight-bounds separable box blur approximating Gaussian blur on premultiplied RGBA data.
/// Only processes the active non-transparent ink bounding box (+ blur margin), making it 5-10x faster.
pub fn gaussian_blur_pixmap(pixmap: &mut Pixmap, radius: f32) {
    let r = radius.round().clamp(0.0, 36.0) as usize;
    if r == 0 {
        return;
    }

    let w = pixmap.width() as usize;
    let h = pixmap.height() as usize;
    if w == 0 || h == 0 {
        return;
    }

    // Find tight non-transparent bounding box so empty canvas space costs zero CPU.
    let data = pixmap.data();
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0_usize;
    let mut max_y = 0_usize;
    for y in 0..h {
        let row = y * w * 4;
        for x in 0..w {
            if data[row + x * 4 + 3] > 0 {
                if x < min_x {
                    min_x = x;
                }
                if x > max_x {
                    max_x = x;
                }
                if y < min_y {
                    min_y = y;
                }
                if y > max_y {
                    max_y = y;
                }
            }
        }
    }
    if min_x > max_x || min_y > max_y {
        return;
    }

    let pass_r = ((r as f32) * 0.6).round().max(1.0) as usize;
    let pad = pass_r * 2 + 2;
    let bx0 = min_x.saturating_sub(pad);
    let by0 = min_y.saturating_sub(pad);
    let bx1 = (max_x + pad + 1).min(w);
    let by1 = (max_y + pad + 1).min(h);
    let bw = bx1 - bx0;
    let bh = by1 - by0;

    let mut roi = vec![0_u8; bw * bh * 4];
    let mut scratch = vec![0_u8; bw * bh * 4];

    // Copy ROI out.
    let full = pixmap.data_mut();
    for y in 0..bh {
        let src_start = ((by0 + y) * w + bx0) * 4;
        let dst_start = y * bw * 4;
        roi[dst_start..dst_start + bw * 4].copy_from_slice(&full[src_start..src_start + bw * 4]);
    }

    // 2 passes of separable box blur give crisp tent/quadratic falloff at high speed.
    for _ in 0..2 {
        box_blur_h(&roi, &mut scratch, bw, bh, pass_r);
        box_blur_v(&scratch, &mut roi, bw, bh, pass_r);
    }

    // Copy ROI back.
    for y in 0..bh {
        let src_start = y * bw * 4;
        let dst_start = ((by0 + y) * w + bx0) * 4;
        full[dst_start..dst_start + bw * 4].copy_from_slice(&roi[src_start..src_start + bw * 4]);
    }
}

fn box_blur_h(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize) {
    let window = (2 * r + 1) as u32;
    for y in 0..h {
        let row = y * w;
        let mut acc = [0_u32; 4];

        // Initialize window centered at x = 0.
        let first_px = row * 4;
        for c in 0..4 {
            acc[c] = u32::from(src[first_px + c]) * (r as u32 + 1);
        }
        for dx in 1..=r {
            let sx = dx.min(w - 1);
            let idx = (row + sx) * 4;
            for c in 0..4 {
                acc[c] += u32::from(src[idx + c]);
            }
        }

        for x in 0..w {
            let out_idx = (row + x) * 4;
            for c in 0..4 {
                dst[out_idx + c] = (acc[c] / window).min(255) as u8;
            }
            let add_x = (x + r + 1).min(w - 1);
            let sub_x = x.saturating_sub(r);
            let add_idx = (row + add_x) * 4;
            let sub_idx = (row + sub_x) * 4;
            for c in 0..4 {
                acc[c] = acc[c] + u32::from(src[add_idx + c]) - u32::from(src[sub_idx + c]);
            }
        }
    }
}

fn box_blur_v(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize) {
    let window = (2 * r + 1) as u32;
    for x in 0..w {
        let mut acc = [0_u32; 4];
        let first_idx = x * 4;
        for c in 0..4 {
            acc[c] = u32::from(src[first_idx + c]) * (r as u32 + 1);
        }
        for dy in 1..=r {
            let sy = dy.min(h - 1);
            let idx = (sy * w + x) * 4;
            for c in 0..4 {
                acc[c] += u32::from(src[idx + c]);
            }
        }

        for y in 0..h {
            let out_idx = (y * w + x) * 4;
            for c in 0..4 {
                dst[out_idx + c] = (acc[c] / window).min(255) as u8;
            }
            let add_y = (y + r + 1).min(h - 1);
            let sub_y = y.saturating_sub(r);
            let add_idx = (add_y * w + x) * 4;
            let sub_idx = (sub_y * w + x) * 4;
            for c in 0..4 {
                acc[c] = acc[c] + u32::from(src[add_idx + c]) - u32::from(src[sub_idx + c]);
            }
        }
    }
}

/// Replaces RGB channels of `pixmap` with `color` scaled by existing pixel alpha (premultiplied).
pub fn tint_pixmap_from_alpha(pixmap: &mut Pixmap, color: Rgba, alpha_boost: f32) {
    let boost = alpha_boost.clamp(0.0, 2.5);
    let color_a = f32::from(color.a) / 255.0;
    let cr = f32::from(color.r);
    let cg = f32::from(color.g);
    let cb = f32::from(color.b);

    for px in pixmap.data_mut().as_chunks_mut::<4>().0.iter_mut() {
        let src_a = f32::from(px[3]) / 255.0;
        if src_a <= 0.001 {
            px.copy_from_slice(&[0, 0, 0, 0]);
            continue;
        }
        let out_a = (src_a * color_a * boost).clamp(0.0, 1.0);
        px[0] = (cr * out_a).round().clamp(0.0, 255.0) as u8;
        px[1] = (cg * out_a).round().clamp(0.0, 255.0) as u8;
        px[2] = (cb * out_a).round().clamp(0.0, 255.0) as u8;
        px[3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blur_spreads_center_pixel_into_neighbors() {
        let Some(mut pix) = Pixmap::new(32, 32) else {
            panic!("valid pixmap size");
        };
        let center = (16 * 32 + 16) * 4;
        pix.data_mut()[center..center + 4].copy_from_slice(&[255, 255, 255, 255]);
        gaussian_blur_pixmap(&mut pix, 4.0);
        let neighbor = (16 * 32 + 18) * 4;
        assert!(pix.data()[neighbor + 3] > 0, "blur must spread alpha to neighbors");
    }
}
