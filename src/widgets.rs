//! Reusable custom-painted widgets built on egui primitives only (no icon font, no extra deps).
//! Disabled widgets follow egui's `add_enabled_ui` state: they fade with the ui and never show
//! a hover look, the hand cursor or a keyboard focus ring while `!ui.is_enabled()`.

mod badges;
mod buttons;
mod cards;
mod field;
mod form;
mod hero;
mod icons;
mod items;
mod label_icons;
mod notice;
mod paint;
mod player;
mod rows;
mod top_bar;
mod window;

#[cfg(test)]
mod badges_tests;
#[cfg(test)]
mod form_tests;
#[cfg(test)]
mod hero_tests;
#[cfg(test)]
mod items_tests;
#[cfg(test)]
mod player_tests;
#[cfg(test)]
mod test_kit;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod top_bar_tests;

pub use badges::version_badge;
pub use buttons::{
    button_width, compact_button, expand_button, plain_icon_button, primary_button,
    secondary_button,
};
pub use cards::{
    continue_card_height, continue_card_missing, continue_card_texture, loading_card,
    missing_image_card, missing_image_card_on_window, poster_card_texture, poster_label,
    rank_number, rank_width,
};
pub use field::{search_field, search_field_on_window};
pub use form::{check_box, field_label, select, slider, text_field, SelectResponse, TextField};
pub use hero::{hero, hero_facts, hero_name, hero_overview, sheet_picture, HeroPicture};
pub use icons::{draw_icon, Icon};
pub use label_icons::LabelIcon;
pub use items::{
    list_row, loading_line, menu_item, menu_separator, profile_menu_item, profile_tile,
    sidebar_item, tag_strong, ListRow,
};
pub use notice::{notice, NoticeKind, NoticeResponse};
pub use paint::{cover_uv, paint_texture_cover, paint_vertical_gradient};
pub use player::{
    overlay_button, overlay_icon_button, overlay_loading, overlay_select, paint_seek_bar,
    paint_steady_time, player_message,
};
pub use rows::{row_edges, row_header, RowEdges, RowHeader, RowStep, section_header};
pub use top_bar::{top_bar, TopBar, TopBarProfile, TopBarResponse, TopBarUpdate};
pub use window::{window_frame, WindowFrame};
