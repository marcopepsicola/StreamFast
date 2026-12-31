//! Profile choice page and top-bar profile drop-down in the Home style.

use eframe::egui::scroll_area::ScrollBarVisibility;
use eframe::egui::{self, FontId, Margin, Pos2, Rect, Rounding, Stroke, Vec2, Window};

use crate::cache;
use crate::config;
use crate::theme;
use crate::types::Profile;
use crate::widgets::{loading_line, menu_item, menu_separator, profile_menu_item, profile_tile};

use super::{AppMode, StreamFastApp, View};

impl StreamFastApp {
    pub(super) fn render_profiles(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut chosen: Option<Profile> = None;
        let page_layer = ui.layer_id();
        let mut tile_rects: Vec<Rect> = Vec::new();
        let mut scroll_clip: Option<Rect> = None;
        let page = ui.available_rect_before_wrap();
        let page_left = page.left();
        let page_w = page.width();
        let page_h = page.height();
        let avail_w = page_w.max(theme::PROFILE_MIN_W);
        let avail_h = page_h.max(theme::PROFILE_MIN_H);
        let title_font = FontId::new(theme::FONT_HERO_TITLE_LONG, theme::bold_family(ctx));
        let body_font = FontId::proportional(theme::FONT_BODY);
        let body_row_h = ui.fonts(|f| f.row_height(&body_font));
        let count = self.profiles.len();
        let metrics = |count: usize| {
            let ideal_cols = ((avail_w - theme::PROFILE_SIDE_ROOM)
                / (theme::PROFILE_TILE_MAX + theme::PROFILE_GAP))
                .floor()
                .max(1.0) as usize;
            let cols = count.min(ideal_cols).max(1);
            let side = (((avail_w - theme::PROFILE_SIDE_ROOM)
                - (cols.saturating_sub(1) as f32 * theme::PROFILE_GAP))
                / cols as f32)
                .clamp(theme::PROFILE_TILE_MIN, theme::PROFILE_TILE_MAX);
            let tile_h = side + theme::PROFILE_NAME_GAP + body_row_h;
            let rows = count.div_ceil(cols);
            let grid_h = rows as f32 * tile_h + rows.saturating_sub(1) as f32 * theme::PROFILE_GAP;
            let top_pad = ((avail_h - grid_h - theme::PROFILE_TITLE_RESERVE)
                * theme::PROFILE_TOP_RATIO)
                .max(theme::PROFILE_TOP_MIN);
            (cols, side, top_pad)
        };
        let (cols, side, top_pad) = metrics(count.max(1));

        egui::ScrollArea::vertical()
            .id_salt("profiles_scroll")
            .auto_shrink([false, false])
            .scroll_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded)
            .show(ui, |ui| {
                scroll_clip = Some(ui.clip_rect());
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.add_space(top_pad);
                let title = "Chi sta guardando?";
                let title_galley = ui.fonts(|f| {
                    f.layout_no_wrap(title.to_owned(), title_font.clone(), theme::TEXT_PRIMARY)
                });
                let inner_w = ui.available_width().max(0.0);
                let (title_rect, _) = ui.allocate_exact_size(
                    Vec2::new(inner_w, title_galley.size().y),
                    egui::Sense::hover(),
                );
                if ui.is_rect_visible(title_rect) {
                    let x = page_left + page_w * 0.5 - title_galley.size().x * 0.5;
                    ui.painter().galley(
                        Pos2::new(x, title_rect.top()),
                        title_galley,
                        theme::TEXT_PRIMARY,
                    );
                }
                ui.add_space(theme::PROFILE_TITLE_GAP);

                if self.profiles.is_empty() {
                    ui.vertical_centered(|ui| {
                        loading_line(ui, "Caricamento profili...");
                    });
                    return;
                }

                for row in self.profiles.chunks(cols) {
                    let row_w = row.len() as f32 * side
                        + row.len().saturating_sub(1) as f32 * theme::PROFILE_GAP;
                    let lead = (page_left + (page_w - row_w) * 0.5 - ui.cursor().min.x).max(0.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        ui.add_space(lead);
                        for (i, p) in row.iter().enumerate() {
                            let tex = self.profile_textures.get(&p.id);
                            let resp = profile_tile(ui, &p.name, tex, side);
                            tile_rects.push(resp.rect);
                            if resp.clicked() {
                                chosen = Some(p.clone());
                            }
                            if i + 1 < row.len() {
                                ui.add_space(theme::PROFILE_GAP);
                            }
                        }
                    });
                    ui.add_space(theme::PROFILE_GAP);
                }
                if self.pending_profile_choice.is_some() {
                    ui.add_space(theme::PROFILE_GAP);
                    ui.vertical_centered(|ui| {
                        loading_line(ui, "Caricamento profili...");
                    });
                }
            });

        let hover_pos = ctx.pointer_hover_pos();
        let tile_hover = match (hover_pos, scroll_clip) {
            (Some(pos), Some(clip)) => {
                let layer_ok = ctx.layer_id_at(pos) == Some(page_layer);
                clip.contains(pos)
                    && layer_ok
                    && tile_rects.iter().any(|rect| rect.contains(pos))
            }
            _ => false,
        };
        self.profile_hover_pos = hover_pos;
        self.profile_tile_hover = tile_hover;
        self.profile_tiles = tile_rects;
        self.profile_clip = scroll_clip;
        self.profile_layer = Some(page_layer);

        if let Some(p) = chosen {
            self.reload_for_profile(p, ctx);
        }
    }

    pub(super) fn render_profile_menu(&mut self, ctx: &egui::Context) {
        if !self.show_profile_menu {
            return;
        }
        let mut chosen: Option<Profile> = None;
        let mut open_profiles = false;
        let mut open_settings = false;
        let mut logout = false;
        let screen = ctx.screen_rect();
        let below_h = theme::PROFILE_MENU_BELOW_H;
        let menu_room = (screen.height()
            - theme::POPUP_MARGIN
            - theme::TOP_BAR_HEIGHT
            - theme::PROFILE_MENU_PAD_V)
            .max(0.0);
        let list_room = (menu_room - below_h).max(0.0);
        let list_h = self.profiles.len() as f32 * theme::MIN_HIT;
        let list_scrolls = list_h > list_room;

        {
            let profiles = &self.profiles;
            let textures = &self.profile_textures;
            let active_id = self.active_profile_id.as_deref();
            Window::new("Profilo")
                .title_bar(false)
                .collapsible(false)
                .resizable(false)
                .anchor(
                    egui::Align2::RIGHT_TOP,
                    Vec2::new(
                        -theme::page_padding(screen.width()),
                        theme::TOP_BAR_HEIGHT,
                    ),
                )
                .frame(
                    egui::Frame::none()
                        .fill(theme::SURFACE)
                        .stroke(Stroke::NONE)
                        .rounding(Rounding::same(theme::RADIUS_BTN))
                        .shadow(egui::epaint::Shadow::NONE)
                        .inner_margin(Margin::same(theme::POPUP_PAD)),
                )
                .show(ctx, |ui| {
                    ui.set_width(theme::PROFILE_MENU_W);
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    let mut add_profiles = |ui: &mut egui::Ui| {
                        for p in profiles {
                            let selected = active_id == Some(p.id.as_str());
                            let tex = textures.get(&p.id);
                            if profile_menu_item(ui, &p.name, tex, selected).clicked() {
                                chosen = Some(p.clone());
                            }
                        }
                    };
                    if list_scrolls {
                        egui::ScrollArea::vertical()
                            .id_salt("profile_menu_scroll")
                            .max_height(list_room)
                            .auto_shrink([false, false])
                            .scroll_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded)
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing = Vec2::ZERO;
                                add_profiles(ui);
                            });
                    } else {
                        add_profiles(ui);
                    }
                    menu_separator(ui);
                    if menu_item(ui, "Cambia profilo").clicked() {
                        open_profiles = true;
                    }
                    if menu_item(ui, "Impostazioni").clicked() {
                        open_settings = true;
                    }
                    if menu_item(ui, "Disconnetti / Cambia istanza").clicked() {
                        logout = true;
                    }
                });
        }

        if let Some(p) = chosen {
            self.reload_for_profile(p, ctx);
        }
        if open_profiles {
            self.show_profile_menu = false;
            self.view = View::Profiles;
        }
        if open_settings {
            self.show_profile_menu = false;
            self.show_detail_modal = false;
            self.show_versions_modal = false;
            self.show_settings_modal = true;
        }
        if logout {
            self.generation = self.generation.wrapping_add(1);
            self.server_retry_at = None;
            self.forget_tmdb_key();
            self.manifest_loading = false;
            self.catalog_queue.clear();
            self.show_profile_menu = false;
            self.profile_picked = false;
            self.last_versions.clear();
            self.resume_positions.clear();
            self.people_dirty = true;
            if let Some(ref store) = self.watch_store {
                store.clear();
            }
            self.watch_tracker = None;
            self.watch_use = None;
            self.play_reports = None;
            if self.mode == AppMode::Normal {
                config::clear_config();
            }
            if let Some(dir) = self.catalogs_dir.clone() {
                cache::clear_profiles_in(&dir);
                self.forget_saved_catalogs();
                cache::clear_last_versions_in(&dir);
            }
            self.forget_saved_images();
            self.forget_title_index();
            self.clear_saved_home();
            self.profiles.clear();
            self.profile_textures.clear();
            self.profiles_account = None;
            self.view = View::Login;
        }
    }
}
