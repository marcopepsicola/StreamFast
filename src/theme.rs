//! Design tokens for the Midnight Cinema (variant 1 refined) theme.

use eframe::egui::{self, Color32, Rounding, Stroke, Vec2};

// Colors
pub const BG: Color32 = Color32::from_rgb(0x0e, 0x10, 0x16);
pub const SURFACE: Color32 = Color32::from_rgb(0x17, 0x1a, 0x23);
pub const BORDER_HERO: Color32 = Color32::from_rgb(0x26, 0x2b, 0x38);
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(0x1e, 0x23, 0x2e);
pub const BORDER_HOVER: Color32 = Color32::from_rgb(0x39, 0x40, 0x52);
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xee, 0xf0, 0xf5);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0xa3, 0xab, 0xbd);
/// Error text, alert icon and error notice border.
pub const ERROR: Color32 = Color32::from_rgb(0xf2, 0x7a, 0x7a);
pub const ACCENT: Color32 = Color32::from_rgb(0xe8, 0xb8, 0x6d);
pub const ACCENT_TEXT: Color32 = Color32::from_rgb(0x14, 0x12, 0x0f);
// Premultiplied values matching Color32::from_rgba_unmultiplied (not const in egui 0.29).
pub const NAV_ACTIVE_BG: Color32 = Color32::from_rgba_premultiplied(81, 62, 33, 26); // #e8b86d, alpha 26
pub const NAV_ACTIVE_BORDER: Color32 = Color32::from_rgba_premultiplied(131, 103, 59, 72); // #e8b86d, alpha 72
pub const SCRIM_DARK: Color32 = Color32::from_rgba_premultiplied(10, 12, 17, 245); // #0a0c12, alpha 245
pub const SCRIM_MID: Color32 = Color32::from_rgba_premultiplied(4, 5, 9, 110); // #0a0c12, alpha 110
pub const SCRIM_CLEAR: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 0); // #0a0c12, alpha 0
pub const DOT_INACTIVE: Color32 = Color32::from_rgba_premultiplied(160, 160, 160, 90); // #ffffff, alpha 90
pub const BAR_TRACK: Color32 = Color32::from_rgba_premultiplied(9, 10, 15, 155); // #0e1016, alpha 155
pub const SURFACE_HOVER: Color32 = Color32::from_rgb(27, 31, 42); // was lerp_color(SURFACE, BORDER_SUBTLE, 0.6)
pub const BUTTON_HOVER: Color32 = Color32::from_rgb(35, 39, 51); // was lerp_color(SURFACE, BORDER_HOVER, 0.35)
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(234, 191, 124); // was lerp_color(ACCENT, Color32::WHITE, 0.10)
/// Colour of a Top 10 rank number (value of `BORDER_HOVER`).
pub const RANK_COLOR: Color32 = Color32::from_rgb(0x39, 0x40, 0x52);
// No tint: pictures keep their colours.
pub const IMAGE_TINT: Color32 = Color32::WHITE;

/// The 256 pixels of the transparent-to-white vertical ramp used by `paint_rounded_fade`.
pub fn ramp_pixels() -> Vec<Color32> {
    (0..=255u8)
        .map(|i| Color32::from_rgba_premultiplied(i, i, i, i))
        .collect()
}

// Radii
pub const RADIUS_HERO: f32 = 12.0;
pub const RADIUS_CARD: f32 = 10.0;
pub const RADIUS_BTN: f32 = 9.0;
pub const RADIUS_ICON: f32 = 10.0;
pub const RADIUS_DOT: f32 = 3.0;
/// Corner radius of the window frame panel.
pub const RADIUS_WINDOW: f32 = 12.0;

// Spacing and sizing
pub const MAX_WIDTH: f32 = 1380.0;
pub const PAGE_PAD_DESKTOP: f32 = 28.0;
pub const PAGE_PAD_COMPACT: f32 = 20.0;
pub const BREAKPOINT_COMPACT: f32 = 980.0;
pub const TOP_BAR_HEIGHT: f32 = 56.0;
pub const ICON_BTN_SIZE: f32 = 36.0;
pub const HERO_HEIGHT_DESKTOP: f32 = 380.0;
pub const HERO_HEIGHT_COMPACT: f32 = 320.0;
pub const HERO_ARROW_SIZE: f32 = 34.0;
pub const SECTION_GAP: f32 = 28.0;
pub const ROW_TITLE_GAP: f32 = 14.0;
pub const CW_GAP: f32 = 16.0;
pub const POSTER_GAP_DESKTOP: f32 = 14.0;
pub const POSTER_GAP_COMPACT: f32 = 12.0;
pub const PROGRESS_HEIGHT: f32 = 4.0;
pub const MIN_HIT: f32 = 36.0;
pub const BUTTON_HEIGHT: f32 = 42.0;
pub const BUTTON_PAD_X: f32 = 22.0;
pub const BUTTON_PAD_Y: f32 = 10.0;
pub const BUTTON_ICON: f32 = 18.0;
pub const BUTTON_ICON_GAP: f32 = 8.0;
pub const BUTTON_MIN_W: f32 = 84.0;
pub const CARD_TEXT_GAP: f32 = 6.0;
pub const CARD_LINE_GAP: f32 = 2.0;
pub const FOCUS_WIDTH: f32 = 2.0;
/// Icon size of a plain icon button.
pub const ICON_PLAIN: f32 = 18.0;
/// Icon size of small inline icons (clear, notice close).
pub const ICON_SMALL: f32 = 14.0;
/// Height of the search field.
pub const FIELD_HEIGHT: f32 = 36.0;
/// Left padding of the search field.
pub const FIELD_PAD: f32 = 12.0;
/// Size of the search lens icon.
pub const FIELD_ICON: f32 = 16.0;
/// Gap between the search lens and the text.
pub const FIELD_ICON_GAP: f32 = 8.0;
/// Padding of the notice around its text.
pub const NOTICE_PAD: f32 = 14.0;
/// Size of the notice icon.
pub const NOTICE_ICON: f32 = 18.0;
/// Gap between notice parts.
pub const NOTICE_GAP: f32 = 10.0;
/// Minimum width of a notice.
pub const NOTICE_MIN_W: f32 = 200.0;
/// Inner padding of the window frame.
pub const WINDOW_PAD: f32 = 24.0;
/// Gap between the window title row and its contents.
pub const WINDOW_TITLE_GAP: f32 = 16.0;
/// Gap between the two row arrows.
pub const ROW_ARROW_GAP: f32 = 4.0;
/// Size of the row title chevron.
pub const ROW_CHEVRON: f32 = 14.0;
/// Gap between a row title and its chevron.
pub const ROW_CHEVRON_GAP: f32 = 6.0;
/// Inner padding of a nameless card's name.
pub const CARD_NAME_PAD: f32 = 12.0;
/// Maximum rows of a nameless card's name.
pub const CARD_NAME_LINES: usize = 4;
/// Font size of a Top 10 rank number.
pub const RANK_FONT: f32 = 112.0;
/// Width of a one-digit rank number.
pub const RANK_WIDTH: f32 = 76.0;
/// Width of a two-digit rank number.
pub const RANK_WIDTH_WIDE: f32 = 124.0;
/// Letter spacing of a two-digit rank number.
pub const RANK_LETTER_SPACING: f32 = -6.0;

// Font sizes
pub const FONT_BODY: f32 = 14.0;
pub const FONT_SECTION: f32 = 18.0;
pub const FONT_CARD_TITLE: f32 = 14.0;
pub const FONT_META: f32 = 12.0;
pub const FONT_HERO_TITLE: f32 = 38.0;
pub const FONT_HERO_META: f32 = 12.0;
pub const FONT_BUTTON: f32 = 14.0;
/// Font size of the window frame title.
pub const FONT_WINDOW_TITLE: f32 = 20.0;

/// Returns whether the available width uses the compact layout.
pub fn is_compact(width: f32) -> bool {
    width <= BREAKPOINT_COMPACT
}

/// Horizontal page padding for the given viewport width.
pub fn page_padding(width: f32) -> f32 {
    if is_compact(width) {
        PAGE_PAD_COMPACT
    } else {
        PAGE_PAD_DESKTOP
    }
}

/// Loads the app's Inter font families into `ctx`.
pub fn load_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "inter_regular".to_owned(),
        egui::FontData::from_static(include_bytes!("../assets/fonts/Inter-Regular.ttf")).into(),
    );
    fonts.font_data.insert(
        "inter_semi".to_owned(),
        egui::FontData::from_static(include_bytes!("../assets/fonts/Inter-SemiBold.ttf")).into(),
    );
    fonts.font_data.insert(
        "inter_bold".to_owned(),
        egui::FontData::from_static(include_bytes!("../assets/fonts/Inter-Bold.ttf")).into(),
    );
    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .insert(0, "inter_regular".to_owned());
    fonts
        .families
        .insert(
            egui::FontFamily::Name("inter_semi".into()),
            vec!["inter_semi".to_owned(), "inter_regular".to_owned()],
        );
    fonts
        .families
        .insert(
            egui::FontFamily::Name("inter_bold".into()),
            vec!["inter_bold".to_owned(), "inter_regular".to_owned()],
        );
    ctx.set_fonts(fonts);
}

fn named_family(ctx: &egui::Context, name: &str) -> egui::FontFamily {
    let named = egui::FontFamily::Name(name.into());
    if ctx.fonts(|f| f.families().iter().any(|fam| *fam == named)) {
        named
    } else {
        egui::FontFamily::Proportional
    }
}

/// The semi-bold family when loaded, else `Proportional`.
pub fn semi_family(ctx: &egui::Context) -> egui::FontFamily {
    named_family(ctx, "inter_semi")
}

/// The bold family when loaded, else `Proportional`.
pub fn bold_family(ctx: &egui::Context) -> egui::FontFamily {
    named_family(ctx, "inter_bold")
}

/// Applies the base dark theme and widget rounding to an egui context.
/// Does not load fonts: [`load_fonts`] is called once beside it.
pub fn apply_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();

    visuals.panel_fill = BG;
    visuals.window_fill = BG;
    visuals.extreme_bg_color = SURFACE;
    visuals.override_text_color = Some(TEXT_PRIMARY);
    visuals.selection.bg_fill = ACCENT;
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT_TEXT);

    let rounding = Rounding::same(RADIUS_BTN);
    visuals.widgets.noninteractive.rounding = rounding;
    visuals.widgets.inactive.rounding = rounding;
    visuals.widgets.hovered.rounding = rounding;
    visuals.widgets.active.rounding = rounding;
    visuals.widgets.open.rounding = rounding;

    ctx.set_visuals(visuals);
    ctx.style_mut(|style| {
        style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_and_layout_helpers() {
        assert_eq!(BG, Color32::from_rgb(0x0e, 0x10, 0x16));
        assert_eq!(SURFACE, Color32::from_rgb(0x17, 0x1a, 0x23));
        assert_eq!(BORDER_HERO, Color32::from_rgb(0x26, 0x2b, 0x38));
        assert_eq!(BORDER_SUBTLE, Color32::from_rgb(0x1e, 0x23, 0x2e));
        assert_eq!(BORDER_HOVER, Color32::from_rgb(0x39, 0x40, 0x52));
        assert_eq!(TEXT_PRIMARY, Color32::from_rgb(0xee, 0xf0, 0xf5));
        assert_eq!(TEXT_MUTED, Color32::from_rgb(0xa3, 0xab, 0xbd));
        assert_eq!(ACCENT, Color32::from_rgb(0xe8, 0xb8, 0x6d));
        assert_eq!(ACCENT_TEXT, Color32::from_rgb(0x14, 0x12, 0x0f));
        assert_eq!(NAV_ACTIVE_BG, Color32::from_rgba_unmultiplied(0xe8, 0xb8, 0x6d, 26));
        assert_eq!(
            NAV_ACTIVE_BORDER,
            Color32::from_rgba_unmultiplied(0xe8, 0xb8, 0x6d, 72)
        );
        assert_eq!(SCRIM_DARK, Color32::from_rgba_unmultiplied(0x0a, 0x0c, 0x12, 245));
        assert_eq!(SCRIM_MID, Color32::from_rgba_unmultiplied(0x0a, 0x0c, 0x12, 110));
        assert_eq!(SCRIM_CLEAR, Color32::from_rgba_unmultiplied(0x0a, 0x0c, 0x12, 0));
        assert_eq!(DOT_INACTIVE, Color32::from_rgba_unmultiplied(0xff, 0xff, 0xff, 90));
        assert_eq!(BAR_TRACK, Color32::from_rgba_unmultiplied(0x0e, 0x10, 0x16, 155));
        assert!(is_compact(800.0));
        assert!(is_compact(BREAKPOINT_COMPACT));
        assert!(!is_compact(BREAKPOINT_COMPACT + 1.0));
        assert_eq!(page_padding(1400.0), PAGE_PAD_DESKTOP);
        assert_eq!(page_padding(900.0), PAGE_PAD_COMPACT);
    }

    #[test]
    fn apply_theme_uses_base_colors() {
        let ctx = egui::Context::default();
        apply_theme(&ctx);

        let visuals = &ctx.style().visuals;
        assert_eq!(visuals.panel_fill, BG);
        assert_eq!(visuals.window_fill, BG);
        assert_eq!(visuals.extreme_bg_color, SURFACE);
        assert_eq!(visuals.override_text_color, Some(TEXT_PRIMARY));
        assert_eq!(visuals.selection.bg_fill, ACCENT);
        assert_eq!(visuals.widgets.inactive.rounding, Rounding::same(RADIUS_BTN));
    }

    #[test]
    fn fonts_load_and_families_fall_back_until_loaded() {
        let ctx = egui::Context::default();
        // 2x density: at 1x epaint rounds each glyph to whole pixels, and Inter Regular and
        // SemiBold happen to sum to the same width for "StreamFast" at 18 px.
        ctx.set_pixels_per_point(2.0);
        // Fonts are queryable only after a frame; stock fonts have no named families.
        let _ = ctx.run(egui::RawInput::default(), |_| {});
        assert_eq!(semi_family(&ctx), egui::FontFamily::Proportional);
        assert_eq!(bold_family(&ctx), egui::FontFamily::Proportional);

        load_fonts(&ctx);
        let _ = ctx.run(egui::RawInput::default(), |_| {});
        let semi = semi_family(&ctx);
        let bold = bold_family(&ctx);
        assert_eq!(semi, egui::FontFamily::Name("inter_semi".into()));
        assert_eq!(bold, egui::FontFamily::Name("inter_bold".into()));

        let width = |family: egui::FontFamily| {
            let font = egui::FontId::new(18.0, family);
            ctx.fonts(|f| {
                f.layout_no_wrap("StreamFast".to_owned(), font, Color32::WHITE)
                    .size()
                    .x
            })
        };
        let regular_w = width(egui::FontFamily::Proportional);
        let semi_w = width(semi.clone());
        let bold_w = width(bold.clone());
        assert_ne!(regular_w, semi_w);
        assert_ne!(semi_w, bold_w);
        assert_ne!(regular_w, bold_w);
    }
}
