//! Design tokens for the app's dark theme.

use eframe::egui::{self, Color32, Rounding, Stroke, Vec2};

// Colors
pub const BG: Color32 = Color32::from_rgb(12, 12, 14); // was Color32::from_rgb(0x0e, 0x10, 0x16)
pub const SURFACE: Color32 = Color32::from_rgb(24, 24, 27); // was Color32::from_rgb(0x17, 0x1a, 0x23)
pub const BORDER_HOVER: Color32 = Color32::from_rgb(74, 74, 82); // was Color32::from_rgb(0x39, 0x40, 0x52)
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(242, 242, 244); // was Color32::from_rgb(0xee, 0xf0, 0xf5)
pub const TEXT_BODY: Color32 = Color32::from_rgb(205, 205, 210);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(161, 161, 169); // was Color32::from_rgb(0xa3, 0xab, 0xbd)
/// Error text, alert icon and error notice border.
pub const ERROR: Color32 = Color32::from_rgb(0xf2, 0x7a, 0x7a);
pub const ACCENT: Color32 = Color32::from_rgb(229, 9, 20); // was Color32::from_rgb(0xe8, 0xb8, 0x6d)
// Premultiplied values matching Color32::from_rgba_unmultiplied (not const in egui 0.29).
pub const SCRIM_NAME: Color32 = Color32::from_rgba_premultiplied(10, 10, 12, 230); // was SCRIM_MID (4, 5, 9, 110)
/// Scrim behind modal windows.
pub const SCRIM: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 128);
/// Dimming over an episode picture standing in for the title's own picture.
pub const SCRIM_STAND_IN: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 90);
/// Dimming over an episode picture while its row is hovered or focused.
pub const SCRIM_THUMB: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 110);
pub const BAR_TRACK: Color32 = Color32::from_rgba_premultiplied(70, 70, 72, 150); // was (9, 10, 15, 155)
pub const SURFACE_HOVER: Color32 = Color32::from_rgb(32, 32, 36); // was Color32::from_rgb(27, 31, 42)
/// Outline of standard egui controls on pages not redrawn yet.
pub const BORDER: Color32 = Color32::from_rgb(56, 56, 63);
pub const CONTROL: Color32 = Color32::from_rgb(40, 40, 45);
pub const CONTROL_HOVER: Color32 = Color32::from_rgb(54, 54, 60);
pub const CONTROL_ACTIVE: Color32 = Color32::from_rgb(68, 68, 76);
pub const BUTTON_LIGHT: Color32 = TEXT_PRIMARY;
pub const BUTTON_LIGHT_HOVER: Color32 = Color32::from_rgb(214, 214, 218);
pub const BUTTON_LIGHT_TEXT: Color32 = Color32::from_rgb(12, 12, 14);
pub const BUTTON_SOFT: Color32 = Color32::from_rgba_premultiplied(38, 38, 38, 38);
pub const BUTTON_SOFT_HOVER: Color32 = Color32::from_rgba_premultiplied(58, 58, 58, 58);
pub const PLAY_DISC: Color32 = Color32::from_rgba_premultiplied(8, 8, 9, 190);
pub const SELECTION: Color32 = Color32::from_rgb(62, 62, 70);
/// Colour of a Top 10 rank number.
pub const RANK_COLOR: Color32 = Color32::from_rgb(58, 58, 64); // was Color32::from_rgb(0x39, 0x40, 0x52)
/// Black fill behind the video.
pub const VIDEO_BG: Color32 = Color32::from_rgb(0, 0, 0);
/// Top of the player's upper shade, over the video.
pub const PLAYER_SHADE_TOP: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 200);
/// Bottom of the player's lower shade, over the video.
pub const PLAYER_SHADE_BOTTOM: Color32 = Color32::from_rgba_premultiplied(11, 11, 13, 232);
/// Fully transparent end of a player shade.
pub const SHADE_CLEAR: Color32 = Color32::TRANSPARENT;
/// Seek bar track: a white veil that stays visible over a bright video.
pub const PLAYER_TRACK: Color32 = Color32::from_rgba_premultiplied(77, 77, 77, 77);
/// Dimming over the start screen picture.
pub const START_SCRIM: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 176);
// No tint: pictures keep their colours.
pub const IMAGE_TINT: Color32 = Color32::WHITE;
/// Badge colour for channels.
pub const BADGE_LIGHT: Color32 = Color32::from_rgb(242, 242, 242);
/// Badge colour for subtitles.
pub const BADGE_GOLD: Color32 = Color32::from_rgb(227, 194, 122);
/// Badge colour for a language read from the file.
pub const BADGE_AUDIO: Color32 = Color32::from_rgb(127, 224, 200);
/// Badge colour for deduced data.
pub const BADGE_INFERRED: Color32 = Color32::from_rgb(240, 180, 76);
/// Fill of the badge box.
pub const BADGE_BOX_FILL: Color32 = Color32::from_rgb(28, 28, 28);
/// Border of the badge box.
pub const BADGE_BOX_BORDER: Color32 = Color32::from_rgb(74, 74, 74);
/// Text colour inside the badge box.
pub const BADGE_BOX_TEXT: Color32 = Color32::from_rgb(229, 229, 229);
/// Muted grey for secondary text inside a badge.
pub const BADGE_GREY: Color32 = Color32::from_rgb(189, 189, 189);
/// Blue badge colour for BluRay source and IMAX.
pub const BADGE_BLUE: Color32 = Color32::from_rgb(89, 180, 255);
/// Green badge colour for WEB-DL source.
pub const BADGE_GREEN: Color32 = Color32::from_rgb(95, 211, 138);
/// Pale green badge colour for WEBRip source.
pub const BADGE_GREEN_LIGHT: Color32 = Color32::from_rgb(159, 217, 176);
/// Fill of the CAM badge box.
pub const BADGE_CAM_FILL: Color32 = Color32::from_rgb(138, 28, 28);
/// Border of the CAM badge box.
pub const BADGE_CAM_BORDER: Color32 = Color32::from_rgb(192, 57, 43);

/// The 256 pixels of the transparent-to-white vertical ramp used by `paint_rounded_fade`.
pub fn ramp_pixels() -> Vec<Color32> {
    (0..=255u8)
        .map(|i| Color32::from_rgba_premultiplied(i, i, i, i))
        .collect()
}

/// Scales a premultiplied colour by `factor` (0 = transparent, 1 = unchanged).
pub fn fade_colour(color: Color32, factor: f32) -> Color32 {
    color.gamma_multiply(factor)
}

// Radii
pub const RADIUS_CARD: f32 = 8.0; // was 10.0
pub const RADIUS_BTN: f32 = 8.0; // was 9.0
pub const RADIUS_ICON: f32 = 8.0; // was 10.0
/// Radius of standard egui controls: they are 14 to 18 px tall, a larger one turns a checkbox into a disc.
pub const RADIUS_CONTROL: f32 = 4.0;
/// Corner radius of the window frame panel.
pub const RADIUS_WINDOW: f32 = 12.0;
/// Square corners: fills that reach the edges of the window or of the video.
pub const SQUARE: f32 = 0.0;

// Spacing and sizing
pub const PAGE_PAD_DESKTOP: f32 = 32.0; // was 28.0
pub const PAGE_PAD_COMPACT: f32 = 20.0;
pub const BREAKPOINT_COMPACT: f32 = 980.0;
pub const TOP_BAR_HEIGHT: f32 = 60.0; // was 56.0
pub const SECTION_GAP: f32 = 32.0; // was 28.0
pub const ROW_TITLE_GAP: f32 = 8.0; // was 14.0
pub const CW_GAP: f32 = 16.0;
pub const POSTER_GAP_DESKTOP: f32 = 14.0;
/// Smallest poster width: posters grow with the window, see [`poster_size`].
pub const POSTER_W: f32 = 212.0; // was 188.0
/// Smallest poster height: posters grow with the window, see [`poster_size`].
pub const POSTER_H: f32 = 318.0; // was 282.0
/// Share of the window width a poster takes on wide windows.
pub const POSTER_SCREEN_W: f32 = 0.125;
/// Share of the window height a poster takes on tall windows.
pub const POSTER_SCREEN_H: f32 = 0.24;
/// Largest poster width on very large windows.
pub const POSTER_MAX_W: f32 = 480.0;
pub const LANDSCAPE_W: f32 = 304.0;
pub const PROGRESS_HEIGHT: f32 = 4.0;
pub const MIN_HIT: f32 = 36.0;
pub const BUTTON_HEIGHT: f32 = 42.0;
pub const BUTTON_PAD_X: f32 = 22.0;
pub const BUTTON_PAD_Y: f32 = 10.0;
/// Side padding of a compact button.
pub const COMPACT_BUTTON_PAD_X: f32 = 14.0;
pub const BUTTON_ICON: f32 = 22.0; // was 18.0
pub const BUTTON_ICON_GAP: f32 = 8.0;
pub const BUTTON_MIN_W: f32 = 84.0;
pub const CARD_TEXT_GAP: f32 = 9.0; // was 6.0
pub const CARD_LINE_GAP: f32 = 2.0;
pub const FOCUS_WIDTH: f32 = 2.0;
/// Icon size of a plain icon button.
pub const ICON_PLAIN: f32 = 24.0; // was 18.0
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
/// Gap under a form field's label.
pub const FIELD_LABEL_GAP: f32 = 6.0;
/// Height of the settings page header.
pub const SETTINGS_HEADER_H: f32 = 76.0;
/// Extra space between groups of lines in a settings section.
pub const SETTINGS_BLOCK_GAP: f32 = 8.0;
/// Width of the settings sidebar on wide windows.
pub const SETTINGS_SIDEBAR_W: f32 = 220.0;
/// Width of the settings sidebar on compact windows.
pub const SETTINGS_SIDEBAR_W_COMPACT: f32 = 160.0;
/// Gap between the settings sidebar and its content column.
pub const SETTINGS_GAP: f32 = 28.0;
/// Gap between the settings sidebar and its content column on compact windows.
pub const SETTINGS_GAP_COMPACT: f32 = 16.0;
/// Maximum width of the settings content column.
pub const SETTINGS_TEXT_W: f32 = 720.0;
/// Width of a settings control in an option row.
pub const SETTINGS_CONTROL_W: f32 = 280.0;
/// Space between settings sidebar groups.
pub const SETTINGS_GROUP_GAP: f32 = 20.0;
/// Space between a settings group name and its first entry.
pub const SETTINGS_GROUP_LABEL_GAP: f32 = 6.0;
/// Space between settings sidebar entries.
pub const SETTINGS_ITEM_GAP: f32 = 2.0;
/// Vertical space between lines in a settings section.
pub const SETTINGS_ROW_GAP: f32 = 8.0;
/// Left inset of the settings section content, keeping focus rings inside the scroll clip.
pub const SETTINGS_CONTENT_INSET: f32 = 4.0;
/// Width of the TMDB logo in the settings info section.
pub const SETTINGS_LOGO_W: f32 = 108.0;
/// Side of a check box square.
pub const CHECK_BOX: f32 = 18.0;
/// Gap between a check box and its label.
pub const CHECK_GAP: f32 = 10.0;
/// Height of a slider widget (egui's handle radius is height / 2.5).
pub const SLIDER_HEIGHT: f32 = 20.0;
/// Height of a slider rail.
pub const SLIDER_RAIL: f32 = 4.0;
/// Height of the player's top shade.
pub const PLAYER_TOP_SHADE_H: f32 = 96.0;
/// Height of the player's bottom shade.
pub const PLAYER_BOTTOM_SHADE_H: f32 = 144.0;
/// Side padding of an unfilled player text button.
pub const PLAYER_TEXT_PAD: f32 = 8.0;
/// Maximum closed width of a player select.
pub const PLAYER_SELECT_MAX_W: f32 = 200.0;
/// Maximum width of an open player select list.
pub const PLAYER_LIST_MAX_W: f32 = 420.0;
/// Height of the player seek bar when hovered or dragged.
pub const PLAYER_BAR_ACTIVE_H: f32 = 6.0;
/// Radius of the player seek bar knob.
pub const PLAYER_KNOB_RADIUS: f32 = 7.0;
/// Minimum width of a player message panel.
pub const PLAYER_MESSAGE_MIN_W: f32 = 280.0;
/// Maximum width of a player message panel.
pub const PLAYER_MESSAGE_MAX_W: f32 = 520.0;
/// Gap between the player play button and the 10 s buttons.
pub const PLAYER_CTRL_GAP: f32 = 4.0;
/// Gap between groups in the player control row.
pub const PLAYER_GROUP_GAP: f32 = 8.0;
/// Gap between the volume button and its slider.
pub const PLAYER_VOLUME_GAP: f32 = 4.0;
/// Width of the player volume slider.
pub const PLAYER_SLIDER_W: f32 = 64.0;
/// Clearance between the player title and its neighbours.
pub const PLAYER_TITLE_GAP: f32 = 20.0; // was 12.0
/// Minimum width available to show the player title.
pub const PLAYER_TITLE_MIN_W: f32 = 60.0;
/// Side inset of the player control row.
pub const PLAYER_CTRL_INSET_X: f32 = 24.0;
/// Bottom inset of the player control row.
pub const PLAYER_CTRL_INSET_BOTTOM: f32 = 8.0;
/// Height of the player control row.
pub const PLAYER_CTRL_H: f32 = 36.0;
/// Icon size of a player overlay icon button.
pub const PLAYER_ICON: f32 = 28.0;
/// Right inset of the player remaining-time label.
pub const PLAYER_TIME_RIGHT: f32 = 24.0;
/// X of the back button centre from the left edge of the player.
pub const PLAYER_BACK_CENTER_X: f32 = 37.0;
/// Y of the back button centre from the top edge of the player.
pub const PLAYER_BACK_CENTER_Y: f32 = 31.5;
/// Top of the error panel over a texture picture.
pub const PLAYER_MSG_TOP: f32 = 33.0;
/// Top bound of the centred player message (below the back button row).
pub const PLAYER_MSG_BOUNDS_TOP: f32 = 60.0;
/// Bottom bound of the centred player message (above the control rows).
pub const PLAYER_MSG_BOUNDS_BOTTOM: f32 = 80.0;
/// Gap between a player message text and its actions row.
pub const PLAYER_MSG_ACTION_GAP: f32 = 16.0;
/// Gap between the buttons of a player message actions row.
pub const PLAYER_MSG_BUTTON_GAP: f32 = 10.0;
/// Gap between the start screen title and its loading line.
pub const START_SCREEN_TITLE_GAP: f32 = 18.0;
/// Gap between the start screen loading line and its cancel button.
pub const START_SCREEN_BUTTON_GAP: f32 = 24.0;
/// Side margin subtracted from the start screen width for the title block.
pub const START_TITLE_MARGIN: f32 = 80.0;
/// Minimum width of the start screen title block.
pub const START_TITLE_MIN_W: f32 = 120.0;
/// Maximum width of the start screen title block.
pub const START_TITLE_MAX_W: f32 = 720.0;
/// Minimum top padding of the start screen block.
pub const START_TOP_MIN: f32 = 12.0;
/// Height of a sidebar entry.
pub const SIDEBAR_ITEM_H: f32 = 38.0;
/// Inner padding of a select option row.
pub const ITEM_PAD: f32 = 12.0;
/// Space above and below the line of a menu separator.
pub const MENU_SEPARATOR_GAP: f32 = 4.0;
/// Side padding of a tag.
pub const TAG_PAD_X: f32 = 8.0;
/// Side of the loading spinner.
pub const SPINNER: f32 = 16.0;
/// Gap between the loading spinner and its text.
pub const SPINNER_GAP: f32 = 10.0;
/// Inner padding of an open select list frame.
pub const POPUP_PAD: f32 = 6.0;
/// Minimum gap between an open select list and the window edge.
pub const POPUP_MARGIN: f32 = 8.0;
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
/// Distance of a poster's label from the poster's left, top and right edges.
pub const POSTER_LABEL_INSET: f32 = 8.0;
/// Fill behind a poster's label.
pub const POSTER_LABEL_FILL: Color32 = SCRIM_NAME;
/// Side of the drawn icon on a poster label.
pub const LABEL_ICON: f32 = 16.0;
/// Gap between a poster label's icon and its text.
pub const LABEL_ICON_GAP: f32 = 5.0;
/// Purple of the screen label icon.
pub const LABEL_PURPLE: Color32 = Color32::from_rgb(178, 140, 255);
/// Pink of the film strip label icon.
pub const LABEL_PINK: Color32 = Color32::from_rgb(244, 143, 188);
/// Orange of the flame label icon.
pub const LABEL_ORANGE: Color32 = Color32::from_rgb(255, 126, 46);
/// Yellow of the flame label icon.
pub const LABEL_YELLOW: Color32 = Color32::from_rgb(255, 214, 92);
/// Dark of the cut-out details inside label icons.
pub const LABEL_ICON_DARK: Color32 = Color32::from_rgb(20, 20, 24);
/// Poster height the Top 10 rank sizes were drawn for; rank sizes scale with the poster height.
pub const RANK_POSTER_H: f32 = 282.0;
/// Font size of a Top 10 rank number.
pub const RANK_FONT: f32 = 112.0;
/// Width of a one-digit rank number.
pub const RANK_WIDTH: f32 = 80.0; // was 76.0
/// Width of a two-digit rank number.
pub const RANK_WIDTH_WIDE: f32 = 132.0; // was 124.0
/// Letter spacing of a two-digit rank number.
pub const RANK_LETTER_SPACING: f32 = -6.0;
/// Base width of the title sheet: a size limit on small screens, see [`sheet_size`].
pub const SHEET_BASE_W: f32 = 860.0;
/// Base height of the title sheet: a size limit on small screens, see [`sheet_size`].
pub const SHEET_BASE_H: f32 = 820.0;
/// Share of the window width the title sheet takes on large screens.
pub const SHEET_SCREEN_W: f32 = 0.55;
/// Share of the window height the title sheet takes on large screens.
pub const SHEET_SCREEN_H: f32 = 0.9;
/// Widest text column of the title sheet (overview, Cast and Genres lines).
pub const SHEET_TEXT_W: f32 = 812.0; // 860 - 2 * WINDOW_PAD
/// Height of the title sheet header picture's bottom fade.
pub const SHEET_HEADER_FADE: f32 = 160.0;
/// Radius of the title sheet close button disc.
pub const SHEET_CLOSE_RADIUS: f32 = 18.0;
/// Distance of the title sheet close disc centre from the header top and right.
pub const SHEET_CLOSE_INSET: f32 = 30.0;
/// Distance from the sheet header bottom to the film title block's top.
pub const SHEET_TITLE_TOP_FILM: f32 = 112.0; // was 104.0
/// Distance from the sheet header bottom to the series title block's top.
pub const SHEET_TITLE_TOP_SERIES: f32 = 80.0;
/// Gap between the sheet title and its play button.
pub const SHEET_TITLE_BUTTON_GAP: f32 = 16.0; // was 8.0
/// Gap between the sheet header and the flowing content below it.
pub const SHEET_HEADER_GAP: f32 = 12.0;
/// Gap between the sheet facts line and the overview.
pub const SHEET_FACTS_GAP: f32 = 8.0;
/// Gap between the sheet overview and the Cast and Genres lines.
pub const SHEET_OVERVIEW_GAP: f32 = 12.0;
/// Gap between the sheet Cast and Genres lines.
pub const SHEET_META_GAP: f32 = 4.0;
/// Gap between a Cast or Genres label and its value.
pub const SHEET_LABEL_GAP: f32 = 8.0;
/// Gap before the series episodes heading in the sheet.
pub const SHEET_SERIES_GAP: f32 = 28.0;
/// Gap between a sheet section heading and its contents.
pub const SHEET_HEADING_GAP: f32 = 12.0;
/// Gap before the similar titles section in the sheet.
pub const SHEET_SIMILAR_GAP: f32 = 28.0;
/// Character limit of a film overview in the sheet.
pub const SHEET_OVERVIEW_CHARS: usize = 340;
/// Minimum column width of the similar titles grid in the sheet.
pub const SHEET_SIMILAR_MIN_W: f32 = 96.0;
/// Maximum columns of the similar titles grid in the sheet.
pub const SHEET_SIMILAR_MAX_COLS: f32 = 4.0;
/// Number of similar titles shown in the sheet.
pub const SHEET_SIMILAR_LIMIT: usize = 8;
/// Width of the season select in the sheet.
pub const SHEET_SEASON_SELECT_W: f32 = 160.0;
/// Number of episode rows shown before expanding the season.
pub const EPISODE_VISIBLE_COUNT: usize = 10;
/// Minimum content height of an episode row (the picture height).
pub const EPISODE_ROW_MIN_H: f32 = 76.0;
/// Vertical padding of an episode row above and below its content.
pub const EPISODE_ROW_PAD_Y: f32 = 12.0;
/// Gap between consecutive episode rows.
pub const EPISODE_ROW_GAP: f32 = 4.0;
/// Width of the episode number column.
pub const EPISODE_NUM_W: f32 = 28.0;
/// Gap between the episode row parts.
pub const EPISODE_GAP: f32 = 14.0;
/// Width of an episode picture.
pub const EPISODE_PIC_W: f32 = 134.0;
/// Height of an episode picture.
pub const EPISODE_PIC_H: f32 = 76.0;
/// Gap between an episode name and its runtime.
pub const EPISODE_RUNTIME_GAP: f32 = 10.0;
/// Gap between an episode name line and its overview.
pub const EPISODE_TEXT_GAP: f32 = 4.0;
/// Character limit of an episode overview in its row.
pub const EPISODE_OVERVIEW_CHARS: usize = 175;
/// Maximum lines of an episode name in its row.
pub const EPISODE_TITLE_LINES: usize = 2;
/// Radius of the play disc over a hovered episode picture.
pub const EPISODE_PLAY_RADIUS: f32 = 18.0;
/// Size of the play icon over a hovered episode picture.
pub const EPISODE_PLAY_ICON: f32 = 20.0;
/// Gap above the round show-more button.
pub const EPISODE_EXPAND_GAP: f32 = 8.0;
/// Radius of the round show-more button disc.
pub const EPISODE_EXPAND_RADIUS: f32 = 16.0;
/// Size of the chevron icon of the round show-more button.
pub const EPISODE_EXPAND_ICON: f32 = 18.0;
/// Horizontal margin between the versions window and the screen.
pub const VERSION_MARGIN_X: f32 = 48.0;
/// Minimum width of the versions window.
pub const VERSION_MIN_W: f32 = 320.0;
/// Maximum width of the versions window.
pub const VERSION_MAX_W: f32 = 900.0;
/// Vertical margin between the versions window and the screen.
pub const VERSION_MARGIN_Y: f32 = 64.0;
/// Minimum height of the versions window.
pub const VERSION_MIN_H: f32 = 320.0;
/// Maximum height of the versions window.
pub const VERSION_MAX_H: f32 = 760.0;
/// Minimum gap kept between the versions window and the screen edge.
pub const VERSION_SCREEN_MARGIN: f32 = 16.0;
/// Smallest side the versions window may shrink to.
pub const VERSION_SCREEN_MIN: f32 = 200.0;
/// Gap between the versions filter field and the refresh button.
pub const VERSION_FILTER_GAP: f32 = 8.0;
/// Gap between the filter row and the versions caption.
pub const VERSION_CAPTION_GAP: f32 = 12.0;
/// Gap between the caption and the versions list area.
pub const VERSION_LIST_GAP: f32 = 8.0;
/// Gap between consecutive version rows.
pub const VERSION_ROW_GAP: f32 = 4.0;
/// Top and bottom padding of a version row's text column.
pub const VERSION_ROW_PAD_Y: f32 = 12.0;
/// Minimum height of a version row.
pub const VERSION_ROW_MIN_H: f32 = 60.0;
/// Width of the play sign column in a version row.
pub const VERSION_PLAY_W: f32 = 36.0;
/// Size of the play icon in a version row.
pub const VERSION_PLAY_ICON: f32 = 20.0;
/// Radius of the disc behind the play icon of the version in use.
pub const VERSION_PLAY_DISC_RADIUS: f32 = 18.0;
/// Gap between the play sign, the text column and the copy button.
pub const VERSION_GAP: f32 = 14.0;
/// Gap above the badges in a version row.
pub const VERSION_BADGE_TOP_GAP: f32 = 8.0;
/// Horizontal and vertical gap between badges in a version row.
pub const VERSION_BADGE_GAP: f32 = 6.0;
/// Height of one version badge.
pub const BADGE_H: f32 = 22.0;
/// Horizontal padding of a badge without box.
pub const BADGE_PAD_X: f32 = 3.0;
/// Horizontal padding of a boxed badge.
pub const BADGE_BOX_PAD_X: f32 = 6.0;
/// Side of a badge icon.
pub const BADGE_ICON: f32 = 14.0;
/// Gap between a badge icon and its text.
pub const BADGE_ICON_GAP: f32 = 5.0;
/// Stroke width of badge icon lines.
pub const BADGE_ICON_STROKE: f32 = 1.4;
/// Height of the coloured line under a badge label.
pub const BADGE_BAR_H: f32 = 2.0;
/// Gap between the badge's bottom and its coloured line.
pub const BADGE_BAR_BOTTOM: f32 = 2.0;
/// Minimum height of a page message line (loading, error or empty).
pub const PAGE_MESSAGE_H: f32 = 20.0;
/// Horizontal margin of the open catalog window from the screen.
pub const CATALOG_MARGIN_X: f32 = 64.0;
/// Minimum width of the open catalog window.
pub const CATALOG_MIN_W: f32 = 360.0;
/// Maximum width of the open catalog window: a limit on small screens.
pub const CATALOG_MAX_W: f32 = 1180.0;
/// Share of the window width the open catalog window takes on large screens.
pub const CATALOG_SCREEN_W: f32 = 0.82;
/// Vertical margin of the open catalog window from the screen.
pub const CATALOG_MARGIN_Y: f32 = 56.0;
/// Minimum height of the open catalog window.
pub const CATALOG_MIN_H: f32 = 320.0;
/// Maximum height of the open catalog window: a limit on small screens.
pub const CATALOG_MAX_H: f32 = 860.0;
/// Share of the window height the open catalog window takes on large screens.
pub const CATALOG_SCREEN_H: f32 = 0.9;
/// Minimum gap kept between the open catalog window and the screen edge.
pub const CATALOG_SCREEN_MARGIN: f32 = 24.0;
/// Smallest side the open catalog window may shrink to.
pub const CATALOG_SCREEN_MIN: f32 = 240.0;
/// Inset of the catalog's scroll bar from the panel's right edge.
pub const CATALOG_BAR_INSET: f32 = 4.0;
/// Gap between the catalog caption and its titles grid.
pub const CATALOG_CAPTION_GAP: f32 = 12.0;
/// Width of the login column.
pub const LOGIN_W: f32 = 440.0;
/// Share of the free vertical room placed above the login column.
pub const LOGIN_TOP_RATIO: f32 = 0.42;
/// Minimum space above the login column.
pub const LOGIN_TOP_MIN: f32 = 8.0;
/// Gap between the login title and its subtitle.
pub const LOGIN_TITLE_GAP: f32 = 4.0;
/// Gap between the login subtitle and the first field label.
pub const LOGIN_SUBTITLE_GAP: f32 = 18.0;
/// Gap between consecutive fields of the login form.
pub const LOGIN_FIELD_GAP: f32 = 12.0;
/// Gap between the last field and the login buttons.
pub const LOGIN_BUTTON_TOP_GAP: f32 = 16.0;
/// Gap between the login buttons and before the loading spinner.
pub const LOGIN_BUTTON_GAP: f32 = 10.0;
/// Gap between the login buttons and the error line.
pub const LOGIN_ERROR_GAP: f32 = 10.0;
/// Gap before the login footer line.
pub const LOGIN_FOOTER_GAP: f32 = 12.0;
/// Gap between profile tiles and between profile rows.
pub const PROFILE_GAP: f32 = 24.0;
/// Minimum side of a profile tile.
pub const PROFILE_TILE_MIN: f32 = 88.0;
/// Maximum side of a profile tile.
pub const PROFILE_TILE_MAX: f32 = 148.0;
/// Horizontal room kept free on both sides of the profile rows.
pub const PROFILE_SIDE_ROOM: f32 = 64.0;
/// Gap between a profile picture and its name.
pub const PROFILE_NAME_GAP: f32 = 10.0;
/// Gap between the profile page title and its rows.
pub const PROFILE_TITLE_GAP: f32 = 32.0;
/// Vertical room reserved for the profile page title block in the top space.
pub const PROFILE_TITLE_RESERVE: f32 = 90.0;
/// Share of the free vertical room placed above the profile page title.
pub const PROFILE_TOP_RATIO: f32 = 0.42;
/// Minimum space above the profile page title.
pub const PROFILE_TOP_MIN: f32 = 24.0;
/// Minimum page width used by the profile page columns formula.
pub const PROFILE_MIN_W: f32 = 320.0;
/// Minimum page height used by the profile page top space formula.
pub const PROFILE_MIN_H: f32 = 260.0;
/// Width of the profile drop-down contents.
pub const PROFILE_MENU_W: f32 = 240.0;
/// Side of a profile picture in the drop-down.
pub const PROFILE_MENU_PIC: f32 = 22.0;
/// Gap between a drop-down profile picture and its name.
pub const PROFILE_MENU_PIC_GAP: f32 = 8.0;
/// Height of the fixed entries below the profile list (separator and three rows).
pub const PROFILE_MENU_BELOW_H: f32 = 2.0 * MENU_SEPARATOR_GAP + 1.0 + 3.0 * MIN_HIT;
/// Vertical padding of the profile drop-down frame, both sides.
pub const PROFILE_MENU_PAD_V: f32 = 2.0 * POPUP_PAD;

// Font sizes
pub const FONT_BODY: f32 = 15.0; // was 14.0
pub const FONT_SECTION: f32 = 20.0; // was 18.0
pub const FONT_CARD_TITLE: f32 = 15.0; // was 14.0
pub const FONT_META: f32 = 13.0; // was 12.0
pub const FONT_HERO_TITLE: f32 = 44.0; // was 38.0
pub const FONT_HERO_TITLE_LONG: f32 = 34.0;
pub const FONT_BUTTON: f32 = 15.0; // was 14.0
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

/// Hero banner height for a viewport of `view_h` pixels.
pub fn hero_height(view_h: f32) -> f32 {
    (view_h * 0.53).clamp(320.0, 580.0).round()
}

/// Poster size for a window of `screen` points: at least the smallest poster (`POSTER_W` by
/// `POSTER_H`), growing with the window and capped at `POSTER_MAX_W` wide.
pub fn poster_size(screen: Vec2) -> Vec2 {
    let w = (screen.x * POSTER_SCREEN_W)
        .min(screen.y * POSTER_SCREEN_H)
        .clamp(POSTER_W, POSTER_MAX_W)
        .floor();
    let h = (w * POSTER_H / POSTER_W).round();
    Vec2::new(w, h)
}

/// Size of the title sheet for a window of `screen` points: at least the base size on small
/// screens, growing with the window and kept inside it.
pub fn sheet_size(screen: Vec2) -> Vec2 {
    let w = (screen.x - 48.0)
        .clamp(320.0, (screen.x * SHEET_SCREEN_W).max(SHEET_BASE_W))
        .min((screen.x - 16.0).max(200.0));
    let h = (screen.y - 40.0)
        .clamp(300.0, (screen.y * SHEET_SCREEN_H).max(SHEET_BASE_H))
        .min((screen.y - 16.0).max(200.0));
    Vec2::new(w.round(), h.round())
}

/// Scale of the title sheet for a sheet `sheet_w` points wide: 1 at `SHEET_BASE_W` or narrower.
pub fn sheet_scale(sheet_w: f32) -> f32 {
    (sheet_w / SHEET_BASE_W).max(1.0)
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
    visuals.window_fill = SURFACE_HOVER;
    visuals.extreme_bg_color = SURFACE;
    visuals.faint_bg_color = SURFACE_HOVER;
    visuals.override_text_color = Some(TEXT_PRIMARY);
    visuals.selection.bg_fill = SELECTION;
    visuals.selection.stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.window_rounding = Rounding::same(RADIUS_WINDOW);
    visuals.menu_rounding = Rounding::same(RADIUS_BTN);
    visuals.window_stroke = Stroke::NONE;
    visuals.window_shadow = egui::epaint::Shadow::NONE;
    visuals.popup_shadow = egui::epaint::Shadow::NONE;

    let rounding = Rounding::same(RADIUS_CONTROL);
    visuals.widgets.noninteractive.rounding = rounding;
    visuals.widgets.noninteractive.bg_fill = SURFACE;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.rounding = rounding;
    visuals.widgets.inactive.bg_fill = CONTROL;
    visuals.widgets.inactive.weak_bg_fill = CONTROL;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.hovered.rounding = rounding;
    visuals.widgets.hovered.bg_fill = CONTROL_HOVER;
    visuals.widgets.hovered.weak_bg_fill = CONTROL_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, BORDER_HOVER);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.active.rounding = rounding;
    visuals.widgets.active.bg_fill = CONTROL_ACTIVE;
    visuals.widgets.active.weak_bg_fill = CONTROL_ACTIVE;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, TEXT_MUTED);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.open.rounding = rounding;
    visuals.widgets.open.bg_fill = CONTROL;
    visuals.widgets.open.weak_bg_fill = CONTROL;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);

    ctx.set_visuals(visuals);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_and_layout_helpers() {
        assert_eq!(BG, Color32::from_rgb(12, 12, 14));
        assert_eq!(SURFACE, Color32::from_rgb(24, 24, 27));
        assert_eq!(SURFACE_HOVER, Color32::from_rgb(32, 32, 36));
        assert_eq!(BORDER, Color32::from_rgb(56, 56, 63));
        assert_eq!(CONTROL, Color32::from_rgb(40, 40, 45));
        assert_eq!(CONTROL_HOVER, Color32::from_rgb(54, 54, 60));
        assert_eq!(CONTROL_ACTIVE, Color32::from_rgb(68, 68, 76));
        assert_eq!(BORDER_HOVER, Color32::from_rgb(74, 74, 82));
        assert_eq!(TEXT_PRIMARY, Color32::from_rgb(242, 242, 244));
        assert_eq!(TEXT_BODY, Color32::from_rgb(205, 205, 210));
        assert_eq!(TEXT_MUTED, Color32::from_rgb(161, 161, 169));
        assert_eq!(ACCENT, Color32::from_rgb(229, 9, 20));
        assert_eq!(SCRIM_NAME, Color32::from_rgba_premultiplied(10, 10, 12, 230));
        assert_eq!(BAR_TRACK, Color32::from_rgba_premultiplied(70, 70, 72, 150));
        assert_eq!(BUTTON_LIGHT, TEXT_PRIMARY);
        assert_eq!(BUTTON_LIGHT_HOVER, Color32::from_rgb(214, 214, 218));
        assert_eq!(BUTTON_LIGHT_TEXT, Color32::from_rgb(12, 12, 14));
        assert_eq!(BUTTON_SOFT, Color32::from_rgba_premultiplied(38, 38, 38, 38));
        assert_eq!(
            BUTTON_SOFT_HOVER,
            Color32::from_rgba_premultiplied(58, 58, 58, 58)
        );
        assert_eq!(PLAY_DISC, Color32::from_rgba_premultiplied(8, 8, 9, 190));
        assert_eq!(SELECTION, Color32::from_rgb(62, 62, 70));
        assert_eq!(RANK_COLOR, Color32::from_rgb(58, 58, 64));
        assert_eq!(RADIUS_CARD, 8.0);
        assert_eq!(RADIUS_BTN, 8.0);
        assert_eq!(RADIUS_ICON, 8.0);
        assert_eq!(PAGE_PAD_DESKTOP, 32.0);
        assert_eq!(TOP_BAR_HEIGHT, 60.0);
        assert_eq!(SECTION_GAP, 32.0);
        assert_eq!(ROW_TITLE_GAP, 8.0);
        assert_eq!(CW_GAP, 16.0);
        assert_eq!(POSTER_GAP_DESKTOP, 14.0);
        assert_eq!(ICON_PLAIN, 24.0);
        assert_eq!(CARD_TEXT_GAP, 9.0);
        assert_eq!(POSTER_W, 212.0);
        assert_eq!(POSTER_H, 318.0);
        assert_eq!(LANDSCAPE_W, 304.0);
        assert_eq!(FONT_HERO_TITLE, 44.0);
        assert_eq!(FONT_HERO_TITLE_LONG, 34.0);
        assert_eq!(FONT_SECTION, 20.0);
        assert_eq!(FONT_BODY, 15.0);
        assert_eq!(FONT_BUTTON, 15.0);
        assert_eq!(FONT_CARD_TITLE, 15.0);
        assert_eq!(FONT_META, 13.0);
        assert!(is_compact(800.0));
        assert!(is_compact(BREAKPOINT_COMPACT));
        assert!(!is_compact(BREAKPOINT_COMPACT + 1.0));
        assert_eq!(page_padding(1400.0), PAGE_PAD_DESKTOP);
        assert_eq!(page_padding(900.0), PAGE_PAD_COMPACT);
    }

    #[test]
    fn poster_size_grows_with_window_and_stays_bounded() {
        for (screen, want) in [
            (Vec2::new(900.0, 560.0), Vec2::new(212.0, 318.0)),
            (Vec2::new(1240.0, 760.0), Vec2::new(212.0, 318.0)),
            (Vec2::new(1920.0, 1080.0), Vec2::new(240.0, 360.0)),
            (Vec2::new(2560.0, 1440.0), Vec2::new(320.0, 480.0)),
            (Vec2::new(3440.0, 1440.0), Vec2::new(345.0, 518.0)),
        ] {
            assert_eq!(poster_size(screen), want, "poster size at {screen:?}");
        }
        for screen in [
            Vec2::new(320.0, 240.0),
            Vec2::new(640.0, 480.0),
            Vec2::new(900.0, 560.0),
            Vec2::new(1920.0, 1080.0),
            Vec2::new(3840.0, 2160.0),
            Vec2::new(7680.0, 4320.0),
        ] {
            let size = poster_size(screen);
            assert!(
                size.x >= POSTER_W && size.x <= POSTER_MAX_W,
                "poster width {} out of bounds at {screen:?}",
                size.x
            );
            assert!(
                size.y >= POSTER_H
                    && size.y <= (POSTER_MAX_W * POSTER_H / POSTER_W).round(),
                "poster height {} out of bounds at {screen:?}",
                size.y
            );
        }
    }

    #[test]
    fn sheet_size_grows_with_window_and_stays_bounded() {
        for (screen, want) in [
            (Vec2::new(900.0, 560.0), Vec2::new(852.0, 520.0)),
            (Vec2::new(1240.0, 760.0), Vec2::new(860.0, 720.0)),
            (Vec2::new(1920.0, 1080.0), Vec2::new(1056.0, 972.0)),
            (Vec2::new(2560.0, 1440.0), Vec2::new(1408.0, 1296.0)),
        ] {
            assert_eq!(sheet_size(screen), want, "sheet size at {screen:?}");
        }
        assert_eq!(sheet_scale(860.0), 1.0);
        assert_eq!(sheet_scale(760.0), 1.0);
        assert!((sheet_scale(1408.0) - 1408.0 / 860.0).abs() < 1e-6);
    }

    #[test]
    fn apply_theme_uses_base_colors() {
        let ctx = egui::Context::default();
        apply_theme(&ctx);

        let visuals = &ctx.style().visuals;
        assert_eq!(visuals.panel_fill, BG);
        assert_eq!(visuals.window_fill, SURFACE_HOVER);
        assert_eq!(visuals.window_stroke, Stroke::NONE);
        assert_eq!(visuals.extreme_bg_color, SURFACE);
        assert_eq!(visuals.override_text_color, Some(TEXT_PRIMARY));
        assert_eq!(visuals.selection.bg_fill, SELECTION);
        assert_eq!(visuals.selection.stroke, Stroke::new(1.0_f32, TEXT_PRIMARY));
        assert_eq!(visuals.widgets.inactive.rounding, Rounding::same(RADIUS_CONTROL));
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
