use crate::types::ImageRgba;

/// Shrinks `image` to fit within `max_size`, keeping its proportions.
/// Returns the image unchanged when it already fits or its buffer length does not match its size.
pub fn shrink_to_fit(image: ImageRgba, (max_w, max_h): (u32, u32)) -> ImageRgba {
    let (w, h) = (image.width, image.height);
    if w <= max_w && h <= max_h {
        return image;
    }
    let expected = (w as u64) * (h as u64) * 4;
    if w == 0 || h == 0 || image.pixels.len() as u64 != expected {
        return image;
    }
    let ratio = (max_w as f64 / w as f64).min(max_h as f64 / h as f64);
    let new_w = ((w as f64 * ratio).round() as u32).clamp(1, max_w.max(1));
    let new_h = ((h as f64 * ratio).round() as u32).clamp(1, max_h.max(1));
    let transparent = image.pixels.chunks_exact(4).any(|pixel| pixel[3] < 255);
    let mut pixels = image.pixels;
    if transparent {
        // Premultiply so transparent pixels do not bleed their colour into the thumbnail.
        for pixel in pixels.chunks_exact_mut(4) {
            let alpha = pixel[3] as u32;
            pixel[0] = ((pixel[0] as u32 * alpha + 127) / 255) as u8;
            pixel[1] = ((pixel[1] as u32 * alpha + 127) / 255) as u8;
            pixel[2] = ((pixel[2] as u32 * alpha + 127) / 255) as u8;
        }
    }
    let buffer = image::RgbaImage::from_raw(w, h, pixels).expect("buffer length checked above");
    let resized = image::imageops::thumbnail(&buffer, new_w, new_h);
    let (out_w, out_h) = resized.dimensions();
    let mut out = resized.into_raw();
    if transparent {
        for pixel in out.chunks_exact_mut(4) {
            let alpha = pixel[3] as u32;
            if alpha > 0 {
                pixel[0] = ((pixel[0] as u32 * 255 + alpha / 2) / alpha).min(255) as u8;
                pixel[1] = ((pixel[1] as u32 * 255 + alpha / 2) / alpha).min(255) as u8;
                pixel[2] = ((pixel[2] as u32 * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
    ImageRgba {
        width: out_w,
        height: out_h,
        pixels: out,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filled(w: u32, h: u32, rgba: [u8; 4]) -> ImageRgba {
        let mut pixels = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..w * h {
            pixels.extend_from_slice(&rgba);
        }
        ImageRgba {
            width: w,
            height: h,
            pixels,
        }
    }

    #[test]
    fn fitting_image_is_untouched() {
        let image = filled(100, 50, [10, 20, 30, 255]);
        assert_eq!(shrink_to_fit(image.clone(), (100, 50)), image);
    }

    #[test]
    fn too_wide_keeps_proportions() {
        let out = shrink_to_fit(filled(100, 50, [1, 2, 3, 255]), (50, 50));
        assert_eq!((out.width, out.height), (50, 25));
        assert_eq!(out.pixels.len(), 50 * 25 * 4);
    }

    #[test]
    fn too_tall_keeps_proportions() {
        let out = shrink_to_fit(filled(50, 100, [1, 2, 3, 255]), (50, 50));
        assert_eq!((out.width, out.height), (25, 50));
        assert_eq!(out.pixels.len(), 25 * 50 * 4);
    }

    #[test]
    fn one_pixel_side_stays_at_least_one_pixel() {
        let wide = shrink_to_fit(filled(1000, 1, [1, 2, 3, 255]), (10, 10));
        assert_eq!((wide.width, wide.height), (10, 1));
        let tall = shrink_to_fit(filled(1, 1000, [1, 2, 3, 255]), (10, 10));
        assert_eq!((tall.width, tall.height), (1, 10));
    }

    #[test]
    fn wrong_buffer_length_is_untouched() {
        let image = ImageRgba {
            width: 100,
            height: 50,
            pixels: vec![0; 3],
        };
        assert_eq!(shrink_to_fit(image.clone(), (10, 10)), image);
    }

    #[test]
    fn white_shape_on_transparent_black_stays_white() {
        let (w, h) = (64u32, 64u32);
        let mut pixels = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                let inside = (16..48).contains(&x) && (16..48).contains(&y);
                if inside {
                    pixels.extend_from_slice(&[255, 255, 255, 255]);
                } else {
                    pixels.extend_from_slice(&[0, 0, 0, 0]);
                }
            }
        }
        let out = shrink_to_fit(ImageRgba { width: w, height: h, pixels }, (16, 16));
        assert_eq!((out.width, out.height), (16, 16));
        let mut visible = 0;
        for pixel in out.pixels.chunks_exact(4) {
            if pixel[3] > 0 {
                visible += 1;
                assert!(
                    pixel[0] >= 250 && pixel[1] >= 250 && pixel[2] >= 250,
                    "coloured edge: {pixel:?}"
                );
            }
        }
        assert!(visible > 0, "shape vanished");
    }
}
