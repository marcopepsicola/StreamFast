use std::collections::HashMap;
use std::time::{Duration, Instant};

use eframe::egui::{Galley, Pos2, Rect, Sense, TextureHandle, Ui, Vec2};

use crate::theme::{IMAGE_TINT, TEXT_PRIMARY};
use crate::types::ImageRgba;

/// Largest drawn banner logo, in points.
pub const BANNER_LOGO_MAX: Vec2 = Vec2::new(420.0, 130.0);
/// Largest drawn sheet logo, in points.
pub const SHEET_LOGO_MAX: Vec2 = Vec2::new(320.0, 72.0);
/// How long the title area stays blank waiting for the logo before showing the name.
pub const NAME_AFTER: Duration = Duration::from_secs(1);

/// Pixels with alpha at or below this are transparent margin.
const VISIBLE_ALPHA: u8 = 16;
/// Logos whose alpha-weighted mean max(r, g, b) is below this are too dark to use.
const MIN_LOGO_BRIGHTNESS: f64 = 60.0;

/// Crops the transparent margin off a downloaded logo and rejects unusable pictures.
pub fn prepare_logo(image: ImageRgba) -> Option<ImageRgba> {
    let w = image.width as usize;
    let h = image.height as usize;
    if w == 0 || h == 0 || image.pixels.len() != w * h * 4 {
        return None;
    }
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0usize;
    let mut max_y = 0usize;
    let mut visible = false;
    let mut weighted_sum = 0.0_f64;
    let mut weight = 0.0_f64;
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 4;
            let px = &image.pixels[i..i + 4];
            let alpha = px[3];
            if alpha > VISIBLE_ALPHA {
                visible = true;
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
                let brightest = px[0].max(px[1]).max(px[2]) as f64;
                weighted_sum += brightest * alpha as f64;
                weight += alpha as f64;
            }
        }
    }
    if !visible || weighted_sum / weight < MIN_LOGO_BRIGHTNESS {
        return None;
    }
    let (x0, y0, x1, y1) = (min_x, min_y, max_x + 1, max_y + 1);
    if x0 == 0 && y0 == 0 && x1 == w && y1 == h {
        return Some(image);
    }
    let out_w = x1 - x0;
    let out_h = y1 - y0;
    let mut pixels = Vec::with_capacity(out_w * out_h * 4);
    for y in y0..y1 {
        let start = (y * w + x0) * 4;
        let end = (y * w + x1) * 4;
        pixels.extend_from_slice(&image.pixels[start..end]);
    }
    Some(ImageRgba {
        width: out_w as u32,
        height: out_h as u32,
        pixels,
    })
}

/// Size of a logo in points: its real size scaled down by one ratio to fit `max`, never enlarged.
pub fn logo_size(pixels: Vec2, max: Vec2, pixels_per_point: f32) -> Vec2 {
    if !(pixels.x > 0.0
        && pixels.y > 0.0
        && max.x > 0.0
        && max.y > 0.0
        && pixels_per_point > 0.0
        && pixels_per_point.is_finite()
        && pixels.is_finite()
        && max.is_finite())
    {
        return Vec2::ZERO;
    }
    let real = pixels / pixels_per_point;
    let ratio = (max.x / real.x).min(max.y / real.y).min(1.0);
    real * ratio
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TitleLook {
    Logo,
    Name,
    Waiting(Duration),
}

#[derive(Debug, Clone, Copy)]
enum WaitState {
    Waiting(Instant),
    NameShown,
}

/// Remembers, per title, whether the title area is waiting for its logo or already shows the name.
#[derive(Default)]
pub struct TitleLogoWaits {
    entries: HashMap<String, WaitState>,
}

impl TitleLogoWaits {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn look(
        &mut self,
        id: &str,
        has_address: bool,
        loaded: bool,
        failed: bool,
        now: Instant,
    ) -> TitleLook {
        if loaded {
            self.entries.remove(id);
            return TitleLook::Logo;
        }
        if !has_address || failed {
            self.entries.insert(id.to_string(), WaitState::NameShown);
            return TitleLook::Name;
        }
        match self.entries.get(id).copied() {
            Some(WaitState::NameShown) => TitleLook::Name,
            Some(WaitState::Waiting(since)) => {
                let elapsed = now.saturating_duration_since(since);
                if elapsed >= NAME_AFTER {
                    self.entries.insert(id.to_string(), WaitState::NameShown);
                    TitleLook::Name
                } else {
                    TitleLook::Waiting(NAME_AFTER - elapsed)
                }
            }
            None => {
                self.entries
                    .insert(id.to_string(), WaitState::Waiting(now));
                TitleLook::Waiting(NAME_AFTER)
            }
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    #[cfg(test)]
    pub(crate) fn set_waiting_since(&mut self, id: &str, since: Instant) {
        self.entries
            .insert(id.to_string(), WaitState::Waiting(since));
    }
}

/// Draws the title area: always reserves the space of the written name, then paints the name,
/// waits for the logo, or paints the logo rising from the bottom of the name's space.
pub fn show_title(
    ui: &mut Ui,
    name: std::sync::Arc<Galley>,
    look: &TitleLook,
    logo: Option<&TextureHandle>,
    full_name: &str,
    max: Vec2,
) {
    let available_width = ui.available_width();
    let name_size = name.size();
    let (rect, _) = ui.allocate_exact_size(name_size, Sense::hover());
    match look {
        TitleLook::Name => {
            ui.painter().galley(rect.min, name, TEXT_PRIMARY);
        }
        TitleLook::Waiting(left) => {
            ui.ctx().request_repaint_after(*left);
        }
        TitleLook::Logo => {
            let Some(tex) = logo else {
                return;
            };
            let max = Vec2::new(max.x.min(available_width), max.y);
            let size = logo_size(tex.size_vec2(), max, ui.ctx().pixels_per_point());
            if size.x <= 0.0 || size.y <= 0.0 {
                return;
            }
            let img_rect = Rect::from_min_max(
                Pos2::new(rect.left(), rect.bottom() - size.y),
                Pos2::new(rect.left() + size.x, rect.bottom()),
            );
            ui.painter().image(
                tex.id(),
                img_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                IMAGE_TINT,
            );
            let response = ui.interact(
                img_rect,
                ui.id().with(("title_logo_hover", full_name)),
                Sense::hover(),
            );
            let _ = response.on_hover_text(full_name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{self, Color32};

    fn solid(w: u32, h: u32, rgba: [u8; 4]) -> ImageRgba {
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

    fn put(img: &mut ImageRgba, x: u32, y: u32, rgba: [u8; 4]) {
        let i = ((y * img.width + x) * 4) as usize;
        img.pixels[i..i + 4].copy_from_slice(&rgba);
    }

    fn get(img: &ImageRgba, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * img.width + x) * 4) as usize;
        [
            img.pixels[i],
            img.pixels[i + 1],
            img.pixels[i + 2],
            img.pixels[i + 3],
        ]
    }

    fn padded_block() -> ImageRgba {
        let mut img = solid(10, 8, [0, 0, 0, 0]);
        for y in 2..5 {
            for x in 3..7 {
                put(&mut img, x, y, [200, 100, 50, 255]);
            }
        }
        img
    }

    #[test]
    fn crop_padded_logo_to_exact_box_and_keep_colours() {
        let mut img = padded_block();
        put(&mut img, 3, 2, [255, 0, 0, 255]);
        put(&mut img, 6, 4, [0, 0, 255, 128]);
        let out = prepare_logo(img.clone()).expect("visible padded logo kept");
        assert_eq!((out.width, out.height), (4, 3));
        assert_eq!(get(&out, 0, 0), [255, 0, 0, 255]);
        assert_eq!(get(&out, 3, 2), [0, 0, 255, 128]);
        assert_eq!(get(&out, 1, 1), [200, 100, 50, 255]);
    }

    #[test]
    fn opaque_image_is_untouched() {
        let img = solid(4, 4, [120, 180, 240, 255]);
        let out = prepare_logo(img.clone()).expect("opaque logo kept");
        assert_eq!(out.width, img.width);
        assert_eq!(out.height, img.height);
        assert_eq!(out.pixels, img.pixels);
    }

    #[test]
    fn empty_invalid_or_nearly_black_logos_are_rejected() {
        assert!(prepare_logo(solid(4, 4, [255, 255, 255, 0])).is_none());
        let mut wrong = solid(4, 4, [255, 255, 255, 255]);
        wrong.pixels.pop();
        assert!(prepare_logo(wrong).is_none());
        assert!(prepare_logo(ImageRgba {
            width: 0,
            height: 0,
            pixels: Vec::new(),
        })
        .is_none());
        assert!(prepare_logo(solid(4, 4, [50, 50, 50, 255])).is_none());
    }

    #[test]
    fn invisible_pixels_do_not_change_the_brightness() {
        // Black transparent margin does not darken a white logo.
        let mut white = solid(6, 6, [0, 0, 0, 0]);
        for y in 2..4 {
            for x in 2..4 {
                put(&mut white, x, y, [255, 255, 255, 255]);
            }
        }
        put(&mut white, 0, 0, [0, 0, 0, 16]);
        assert!(prepare_logo(white).is_some());

        // White transparent margin does not save a black logo.
        let mut black = solid(6, 6, [255, 255, 255, 0]);
        for y in 2..4 {
            for x in 2..4 {
                put(&mut black, x, y, [0, 0, 0, 255]);
            }
        }
        put(&mut black, 0, 0, [255, 255, 255, 16]);
        assert!(prepare_logo(black).is_none());
    }

    #[test]
    fn pure_red_and_pure_blue_logos_are_kept() {
        assert!(prepare_logo(solid(2, 2, [255, 0, 0, 255])).is_some());
        assert!(prepare_logo(solid(2, 2, [0, 0, 255, 255])).is_some());
    }

    fn assert_ratio(size: Vec2, pixels: Vec2, max: Vec2) {
        let ratio = size.x / size.y;
        let expected = pixels.x / pixels.y;
        assert!(
            (ratio / expected - 1.0).abs() < 0.01,
            "ratio {ratio} vs {expected} for size {size:?}"
        );
        assert!(size.x <= max.x + 1e-3 && size.y <= max.y + 1e-3);
    }

    #[test]
    fn logo_size_fits_with_one_ratio_and_never_enlarges() {
        let wide = logo_size(Vec2::new(430.0, 50.0), BANNER_LOGO_MAX, 1.0);
        assert_ratio(wide, Vec2::new(430.0, 50.0), BANNER_LOGO_MAX);
        assert!((wide.x - 420.0).abs() < 1e-3);

        let tall = logo_size(Vec2::new(70.0, 240.0), SHEET_LOGO_MAX, 1.0);
        assert_ratio(tall, Vec2::new(70.0, 240.0), SHEET_LOGO_MAX);
        assert!((tall.y - 72.0).abs() < 1e-3);

        let small = Vec2::new(100.0, 50.0);
        let kept = logo_size(small, BANNER_LOGO_MAX, 1.0);
        assert_eq!(kept, small);

        let hidpi_data = Vec2::new(600.0, 300.0);
        let hidpi = logo_size(hidpi_data, Vec2::new(200.0, 200.0), 1.5);
        let real = hidpi_data / 1.5;
        assert_ratio(hidpi, hidpi_data, Vec2::new(200.0, 200.0));
        assert!(hidpi.x <= real.x + 1e-3 && hidpi.y <= real.y + 1e-3);
        assert!((hidpi.x - 200.0).abs() < 1e-3);

        assert_eq!(logo_size(Vec2::ZERO, BANNER_LOGO_MAX, 1.0), Vec2::ZERO);
        assert_eq!(
            logo_size(Vec2::new(10.0, 10.0), BANNER_LOGO_MAX, 0.0),
            Vec2::ZERO
        );
        assert_eq!(
            logo_size(Vec2::new(10.0, 10.0), Vec2::ZERO, 1.0),
            Vec2::ZERO
        );
    }

    #[test]
    fn look_waits_then_shows_name_and_prefers_logo() {
        let t0 = Instant::now();
        let mut waits = TitleLogoWaits::new();
        assert_eq!(
            waits.look("a", true, false, false, t0),
            TitleLook::Waiting(NAME_AFTER)
        );
        assert_eq!(
            waits.look("a", true, false, false, t0 + Duration::from_millis(400)),
            TitleLook::Waiting(Duration::from_millis(600))
        );
        assert_eq!(
            waits.look("a", true, false, false, t0 + NAME_AFTER),
            TitleLook::Name
        );
        // Remembered as the name shown.
        assert_eq!(
            waits.look("a", true, false, false, t0 + Duration::from_secs(5)),
            TitleLook::Name
        );
        // A logo replaces the name when it arrives.
        assert_eq!(
            waits.look("a", true, true, false, t0 + Duration::from_secs(5)),
            TitleLook::Logo
        );

        // Failed gives the name at once.
        assert_eq!(
            waits.look("b", true, false, true, t0),
            TitleLook::Name
        );
        // No address gives the name at once.
        assert_eq!(waits.look("c", false, false, false, t0), TitleLook::Name);
        // An address arriving after the name was shown keeps the name.
        assert_eq!(
            waits.look("c", true, false, false, t0 + Duration::from_secs(2)),
            TitleLook::Name
        );
    }

    #[test]
    fn shared_look_across_titles_and_clear() {
        let t0 = Instant::now();
        let mut waits = TitleLogoWaits::new();
        assert_eq!(waits.look("a", true, false, false, t0), TitleLook::Waiting(NAME_AFTER));
        assert_eq!(
            waits.look("b", true, false, false, t0 + Duration::from_millis(500)),
            TitleLook::Waiting(NAME_AFTER)
        );
        assert_eq!(
            waits.look("a", true, false, false, t0 + Duration::from_millis(500)),
            TitleLook::Waiting(Duration::from_millis(500))
        );
        waits.clear();
        assert_eq!(
            waits.look("a", true, false, false, t0 + NAME_AFTER),
            TitleLook::Waiting(NAME_AFTER)
        );
    }

    #[test]
    fn scrolled_logo_stays_clipped_to_its_area() {
        let ctx = egui::Context::default();
        let clip = Rect::from_min_max(Pos2::new(0.0, 100.0), Pos2::new(400.0, 300.0));
        let mut logo_clip = None;
        let mut texture = None;
        let out = ctx.run(egui::RawInput::default(), |ctx| {
            let tex = ctx.load_texture(
                "logo_x",
                egui::ColorImage::new([200, 60], Color32::WHITE),
                egui::TextureOptions::LINEAR,
            );
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.set_clip_rect(clip);
                ui.add_space(80.0);
                let name = ui.fonts(|f| {
                    f.layout_no_wrap("Nome".into(), egui::FontId::proportional(26.0), Color32::WHITE)
                });
                show_title(ui, name, &TitleLook::Logo, Some(&tex), "Nome", SHEET_LOGO_MAX);
            });
            texture = Some(tex);
        });
        let id = texture.expect("texture").id();
        for shape in &out.shapes {
            if let egui::Shape::Mesh(mesh) = &shape.shape {
                if mesh.texture_id == id {
                    assert!(mesh.calc_bounds().top() < clip.top(), "the case must overflow the clip");
                    logo_clip = Some(shape.clip_rect);
                }
            }
        }
        assert_eq!(logo_clip, Some(clip));
    }
}
