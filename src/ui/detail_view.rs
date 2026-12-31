//! Title sheet: header with cover picture and title block, facts, overview, credits,
//! episode list with season select and similar titles.

use std::sync::Arc;
use std::time::Instant;

use eframe::egui::scroll_area::ScrollBarVisibility;
use eframe::egui::{
    self, Align, Align2, FontId, Layout, Margin, Pos2, Rect, RichText, Rounding, TextureHandle,
    Vec2,
};

use crate::home_view::draw_poster_card;
use crate::poster_labels::PosterLabels;
use crate::posters::{ImageKind, ImageShelf, Priority};
use crate::theme;
use crate::title_logo::{show_title, TitleLook, SHEET_LOGO_MAX};
use crate::types::{CatalogItem, Episode, Season};
use crate::widgets::{
    draw_icon, expand_button, hero_facts, hero_overview, list_row, loading_line,
    paint_texture_cover, plain_icon_button, primary_button, section_header, select, sheet_picture,
    Icon,
};

use super::{
    format_duration_minutes, is_series, near_rect, select_similar_movies, truncate_text,
    want_wide_picture, StreamFastApp,
};

impl StreamFastApp {
    pub(super) fn render_detail_modal(&mut self, ctx: &egui::Context) {
        if !self.show_detail_modal {
            return;
        }
        let Some(item_id) = self.selected_item_id.clone() else {
            self.show_detail_modal = false;
            return;
        };
        let Some(item) = self.items_by_id.get(&item_id).cloned() else {
            self.show_detail_modal = false;
            return;
        };

        let header_picture = want_wide_picture(&mut self.images, &item);
        self.images.want(
            ImageKind::Logo,
            &item.id,
            item.logo.as_slice(),
            Priority::Featured,
        );
        self.images
            .note_missing(ImageKind::Logo, &item.id, item.logo.as_slice());

        let logo_tex = self.images.get(ImageKind::Logo, &item.id).cloned();
        let logo_cannot = self
            .images
            .cannot_come(ImageKind::Logo, &item.id, item.logo.as_slice());
        let title_look = self.title_logos.look(
            &item.id,
            !logo_cannot,
            logo_tex.is_some(),
            logo_cannot,
            Instant::now(),
        );

        let series_mode = is_series(&item.media_type);
        if series_mode {
            self.release_held_series_if_clear(ctx);
        }
        let mut close = !self.show_versions_modal && ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut fetch_movie_versions = false;
        let mut next_season: Option<(usize, Season)> = None;
        let mut clicked_ep: Option<Episode> = None;
        let mut switch_detail_id: Option<String> = None;

        let screen = ctx.screen_rect();
        // Scrim MUST be strictly BELOW the modal box (Middle < Foreground) so clicks work!
        egui::Area::new(egui::Id::new("detail_modal_backdrop"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
                ui.painter()
                    .rect_filled(rect, Rounding::same(theme::SQUARE), theme::SCRIM);
                if resp.clicked() && !self.show_versions_modal && !self.show_settings_modal {
                    close = true;
                }
            });

        let sheet = theme::sheet_size(screen.size());
        let modal_w = sheet.x;
        let modal_h = sheet.y;
        let scale = theme::sheet_scale(modal_w);
        let bd_h = if series_mode {
            (240.0 * scale).round()
        } else {
            (modal_h * 0.42).clamp(210.0, 320.0 * scale)
        };

        let similar = select_similar_movies(&item, &self.items_by_id, theme::SHEET_SIMILAR_LIMIT);
        let mut episode_list_rect: Option<Rect> = None;
        let mut scroll_decided: Option<String> = None;
        let highlight_episode = self.reached_episode_id.clone();
        // Never scroll under a pointer that is moving over the episodes.
        let series_can_scroll = !self.season_by_hand
            && !self.series_user_scrolled
            && !self.series_list_engaged;
        let scrolled_for = self.series_scrolled_for.clone();

        egui::Area::new(egui::Id::new("detail_modal_box"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(theme::SURFACE)
                    .rounding(Rounding::same(theme::RADIUS_WINDOW))
                    .stroke(egui::Stroke::NONE)
                    .inner_margin(Margin::ZERO)
                    .show(ui, |ui| {
                        ui.set_width(modal_w);
                        ui.set_max_height(modal_h);

                        // Keep scrolled content from painting past the sheet's edges.
                        ui.visuals_mut().clip_rect_margin = 0.0;
                        let viewport =
                            Rect::from_min_size(ui.cursor().min, Vec2::new(modal_w, modal_h));
                        egui::ScrollArea::vertical()
                            .id_salt(("detail_modal_scroll", &item.id, self.open_id))
                            .scroll_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded)
                            .max_height(modal_h)
                            .scroll_bar_rect(viewport.shrink2(Vec2::new(
                                0.0,
                                theme::RADIUS_WINDOW,
                            )))
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing = Vec2::ZERO;
                                let header_top = ui.cursor().min;
                                let header_full = Rect::from_min_size(
                                    header_top,
                                    Vec2::new(modal_w, bd_h),
                                );
                                let content_bottom = detail_header(
                                    ui,
                                    &item,
                                    header_full,
                                    series_mode,
                                    header_picture.as_ref(),
                                    logo_tex.as_ref(),
                                    &title_look,
                                    &mut fetch_movie_versions,
                                    scale,
                                );
                                // Take only the height down to the title block; the picture and
                                // fade still cover the full header rect painted above.
                                let header_h = (content_bottom - header_top.y).max(0.0);
                                let _ = ui.allocate_exact_size(
                                    Vec2::new(modal_w, header_h),
                                    egui::Sense::hover(),
                                );
                                ui.add_space(theme::SHEET_HEADER_GAP);
                                padded_block(ui, theme::WINDOW_PAD, |ui| {
                                    detail_facts_line(ui, &item, series_mode);
                                });
                                ui.add_space(theme::SHEET_FACTS_GAP);
                                if let Some(ref desc) = item.description {
                                    let shown = if series_mode {
                                        desc.clone()
                                    } else {
                                        truncate_text(desc, theme::SHEET_OVERVIEW_CHARS)
                                    };
                                    text_block(ui, |ui| {
                                        hero_overview(ui, &shown, usize::MAX);
                                    });
                                }
                                ui.add_space(theme::SHEET_OVERVIEW_GAP);
                                if !item.cast.is_empty() || !item.genres.is_empty() {
                                    text_block(ui, |ui| {
                                        detail_credit_lines(ui, &item);
                                    });
                                }

                                if series_mode {
                                    ui.add_space(theme::SHEET_SERIES_GAP);
                                    let seasons = &self.seasons;
                                    let selected_idx = self.selected_season_idx;
                                    padded_block(ui, theme::WINDOW_PAD, |ui| {
                                        detail_series_heading(
                                            ui,
                                            seasons,
                                            selected_idx,
                                            &mut next_season,
                                        );
                                    });
                                    ui.add_space(theme::SHEET_HEADING_GAP);
                                    if self.episodes_loading {
                                        padded_block(ui, theme::WINDOW_PAD, |ui| {
                                            loading_line(ui, "Caricamento episodi...");
                                        });
                                    } else if let Some(ref err) = self.episodes_error {
                                        let text = err.clone();
                                        padded_block(ui, theme::WINDOW_PAD, |ui| {
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(text)
                                                        .size(theme::FONT_BODY)
                                                        .color(theme::ERROR),
                                                )
                                                .wrap(),
                                            );
                                        });
                                    } else if self.episodes.is_empty() {
                                        padded_block(ui, theme::WINDOW_PAD, |ui| {
                                            ui.label(
                                                RichText::new("Nessun episodio disponibile.")
                                                    .size(theme::FONT_BODY)
                                                    .color(theme::TEXT_MUTED),
                                            );
                                        });
                                    } else {
                                        let season_key = format!(
                                            "{}:{}",
                                            item.id,
                                            self.selected_season_id.as_deref().unwrap_or("default")
                                        );
                                        let has_more =
                                            self.episodes.len() > theme::EPISODE_VISIBLE_COUNT;
                                        let is_expanded =
                                            self.expanded_seasons.contains(&season_key);
                                        let visible_count = if has_more && !is_expanded {
                                            theme::EPISODE_VISIBLE_COUNT
                                        } else {
                                            self.episodes.len()
                                        };
                                        {
                                            let episodes = &self.episodes;
                                            let images = &mut self.images;
                                            let expanded = &mut self.expanded_seasons;
                                            for (idx, ep) in
                                                episodes.iter().take(visible_count).enumerate()
                                            {
                                                let is_reached = highlight_episode
                                                    .as_deref()
                                                    == Some(ep.id.as_str());
                                                let row_rect = wide_block(
                                                    ui,
                                                    theme::WINDOW_PAD,
                                                    theme::ITEM_PAD,
                                                    |row_ui| {
                                                        episode_row(
                                                            row_ui,
                                                            images,
                                                            &item,
                                                            ep,
                                                            idx,
                                                            is_reached,
                                                            &mut clicked_ep,
                                                            scale,
                                                        )
                                                    },
                                                );
                                                let clip = ui.clip_rect();
                                                let visible = row_rect.intersect(clip);
                                                if visible.width() > 0.0 && visible.height() > 0.0 {
                                                    episode_list_rect = Some(match episode_list_rect
                                                    {
                                                        Some(rect) => rect.union(visible),
                                                        None => visible,
                                                    });
                                                }
                                                if is_reached && !ui.is_sizing_pass() {
                                                    let fresh = series_can_scroll
                                                        && scrolled_for.as_deref()
                                                            != Some(ep.id.as_str());
                                                    if fresh {
                                                        let fully_visible =
                                                            row_rect.min.y >= clip.top()
                                                                && row_rect.max.y <= clip.bottom()
                                                                && row_rect.min.x >= clip.left()
                                                                && row_rect.max.x <= clip.right();
                                                        if idx > 0 && !fully_visible {
                                                            ui.scroll_to_rect_animation(
                                                                row_rect,
                                                                None,
                                                                egui::style::ScrollAnimation::none(),
                                                            );
                                                        }
                                                        scroll_decided = Some(ep.id.clone());
                                                    }
                                                }
                                                ui.add_space(theme::EPISODE_ROW_GAP);
                                            }
                                            if has_more {
                                                ui.add_space(theme::EPISODE_EXPAND_GAP);
                                                let expanded_now = is_expanded;
                                                let mut toggle = false;
                                                let expand_rect = padded_block(
                                                    ui,
                                                    theme::WINDOW_PAD,
                                                    |ui| {
                                                        ui.push_id(
                                                            ("ep_expand", &season_key),
                                                            |ui| {
                                                                let resp =
                                                                    expand_button(ui, expanded_now);
                                                                if resp.clicked() {
                                                                    toggle = true;
                                                                }
                                                                resp.rect
                                                            },
                                                        )
                                                        .inner
                                                    },
                                                );
                                                let visible = expand_rect.intersect(ui.clip_rect());
                                                if visible.width() > 0.0
                                                    && visible.height() > 0.0
                                                {
                                                    episode_list_rect = Some(match episode_list_rect
                                                    {
                                                        Some(old) => old.union(visible),
                                                        None => visible,
                                                    });
                                                }
                                                if toggle {
                                                    if expanded_now {
                                                        expanded.remove(&season_key);
                                                    } else {
                                                        expanded.insert(season_key.clone());
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }

                                if !similar.is_empty() {
                                    ui.add_space(theme::SHEET_SIMILAR_GAP);
                                    let images = &mut self.images;
                                    let labels = &mut self.poster_labels;
                                    padded_block(ui, theme::WINDOW_PAD, |ui| {
                                        section_header(ui, "Altri titoli simili");
                                        ui.add_space(theme::SHEET_HEADING_GAP);
                                        detail_similar(
                                            ui,
                                            &similar,
                                            images,
                                            labels,
                                            &mut switch_detail_id,
                                        );
                                    });
                                }
                                ui.add_space(theme::WINDOW_PAD);
                            });
                        // Painted after the scrolled content: fixed at the sheet's corner.
                        sheet_close_button(ui, viewport, &mut close);
                    });
            });

        if series_mode {
            if let Some(id) = scroll_decided {
                self.series_scrolled_for = Some(id);
            }
            self.note_series_list_pointer(ctx, episode_list_rect);
        }
        if let Some(next_id) = switch_detail_id {
            self.open_detail(next_id, ctx);
            return;
        }
        if close {
            self.show_detail_modal = false;
            if !self.show_versions_modal {
                self.selected_episode_id = None;
                self.selected_episode_label = None;
            }
        }
        if fetch_movie_versions {
            self.selected_episode_id = None;
            self.selected_episode_label = None;
            let yr = item.release_info.as_deref().unwrap_or("");
            self.load_streams(&item.media_type, &item.id, &item.name, yr, ctx);
        }
        if let Some((idx, s)) = next_season {
            self.pick_season(&item.id, idx, s, ctx);
        }
        if let Some(ep) = clicked_ep {
            // Choosing an episode fixes its season: a late answer that changed season would
            // empty the versions window just opened.
            self.season_by_hand = true;
            let lbl = format!(
                "S{:02}E{:02} · {}",
                ep.season_number, ep.episode_number, ep.name
            );
            let yr = item.release_info.as_deref().unwrap_or("");
            self.selected_episode_id = Some(ep.id.clone());
            self.selected_episode_label = Some(lbl.clone());
            self.load_streams("series", &ep.id, &lbl, yr, ctx);
        }
    }
}

fn padded_block<R>(
    ui: &mut egui::Ui,
    pad: f32,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    block_with_overhang(ui, pad, 0.0, add)
}

/// Left-aligned block of flowing text: at most `SHEET_TEXT_W` wide, inside the sheet padding.
fn text_block<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let avail = ui.available_rect_before_wrap();
    let left = avail.left() + theme::WINDOW_PAD;
    let right = (avail.right() - theme::WINDOW_PAD)
        .min(left + theme::SHEET_TEXT_W)
        .max(left);
    let rect = Rect::from_min_max(Pos2::new(left, avail.top()), Pos2::new(right, avail.bottom()));
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::LEFT)),
        |ui| {
            ui.set_width(right - left);
            add(ui)
        },
    )
    .inner
}

fn wide_block<R>(
    ui: &mut egui::Ui,
    pad: f32,
    overhang: f32,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    block_with_overhang(ui, pad, overhang, add)
}

fn block_with_overhang<R>(
    ui: &mut egui::Ui,
    pad: f32,
    overhang: f32,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let avail = ui.available_rect_before_wrap();
    let left = avail.left() + pad - overhang;
    let right = (avail.right() - pad + overhang).max(left);
    let rect = Rect::from_min_max(
        Pos2::new(left, avail.top()),
        Pos2::new(right, avail.bottom()),
    );
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::LEFT)),
        |ui| {
            ui.set_width(right - left);
            add(ui)
        },
    )
    .inner
}

fn sheet_title_galley(ui: &egui::Ui, name: &str, max_w: f32) -> Arc<egui::Galley> {
    let bold = theme::bold_family(ui.ctx());
    let long_font = FontId::new(theme::FONT_HERO_TITLE_LONG, bold.clone());
    let long = ui.fonts(|f| {
        f.layout_job(egui::text::LayoutJob::simple_singleline(
            name.to_owned(),
            long_font,
            theme::TEXT_PRIMARY,
        ))
    });
    if long.size().x <= max_w {
        return long;
    }
    let short_font = FontId::new(theme::FONT_WINDOW_TITLE, bold);
    let mut job =
        egui::text::LayoutJob::simple_singleline(name.to_owned(), short_font, theme::TEXT_PRIMARY);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_w.max(0.0));
    ui.fonts(|f| f.layout_job(job))
}

/// Close disc and button fixed at the sheet's top right. Called on the sheet's own ui after the
/// scrolled content, so it stays put and takes the click over a row or field beneath it.
fn sheet_close_button(ui: &mut egui::Ui, viewport: Rect, close: &mut bool) {
    let close_center = Pos2::new(
        viewport.right() - theme::SHEET_CLOSE_INSET,
        viewport.top() + theme::SHEET_CLOSE_INSET,
    );
    ui.painter()
        .circle_filled(close_center, theme::SHEET_CLOSE_RADIUS, theme::PLAY_DISC);
    let close_square = Rect::from_center_size(close_center, Vec2::splat(theme::MIN_HIT));
    let mut close_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(close_square)
            .id_salt("detail_close_btn"),
    );
    if plain_icon_button(&mut close_ui, Icon::Close, theme::ICON_PLAIN, "Chiudi").clicked() {
        *close = true;
    }
}

fn detail_header(
    ui: &mut egui::Ui,
    item: &CatalogItem,
    full: Rect,
    series_mode: bool,
    header_picture: Option<&TextureHandle>,
    logo_tex: Option<&TextureHandle>,
    title_look: &TitleLook,
    fetch_movie_versions: &mut bool,
    scale: f32,
) -> f32 {
    let view_top = ui.clip_rect().top();
    sheet_picture(ui.painter(), full, view_top, header_picture);

    let pad = theme::WINDOW_PAD;
    let top_offset = if series_mode {
        theme::SHEET_TITLE_TOP_SERIES
    } else {
        theme::SHEET_TITLE_TOP_FILM
    };
    let left = full.left() + pad;
    let right = (full.right() - pad).max(left);
    let title_rect = Rect::from_min_max(
        Pos2::new(left, full.bottom() - top_offset),
        Pos2::new(right, full.bottom()),
    );
    let mut title_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(title_rect)
            .id_salt("detail_title_block")
            .layout(Layout::top_down(Align::LEFT)),
    );
    title_ui.spacing_mut().item_spacing = Vec2::ZERO;
    let name_galley = sheet_title_galley(&title_ui, &item.name, title_rect.width());
    show_title(
        &mut title_ui,
        name_galley,
        title_look,
        logo_tex,
        &item.name,
        SHEET_LOGO_MAX * scale,
    );
    if !series_mode {
        title_ui.add_space(theme::SHEET_TITLE_BUTTON_GAP);
        if primary_button(&mut title_ui, "Riproduci", Some(Icon::Play)).clicked() {
            *fetch_movie_versions = true;
        }
    }
    // Bottom of the title block: the button for films, the reserved name space for series.
    title_ui.min_rect().bottom()
}

fn detail_facts_line(ui: &mut egui::Ui, item: &CatalogItem, series_mode: bool) {
    let mut facts: Vec<String> = Vec::new();
    facts.push(if series_mode {
        "Serie TV".to_string()
    } else {
        "Film".to_string()
    });
    if let Some(ref yr) = item.release_info {
        facts.push(yr.clone());
    }
    if let Some(ref r) = item.imdb_rating {
        facts.push(format!("IMDb {r}"));
    }
    let refs: Vec<&str> = facts.iter().map(|s| s.as_str()).collect();
    hero_facts(ui, &refs);
}

fn detail_credit_lines(ui: &mut egui::Ui, item: &CatalogItem) {
    let line_font = FontId::new(theme::FONT_META, egui::FontFamily::Proportional);
    if !item.cast.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing =
                Vec2::new(theme::SHEET_LABEL_GAP, theme::SHEET_META_GAP);
            ui.label(
                RichText::new("Cast:")
                    .font(line_font.clone())
                    .color(theme::TEXT_MUTED),
            );
            ui.label(
                RichText::new(item.cast.join(", "))
                    .font(line_font.clone())
                    .color(theme::TEXT_BODY),
            );
        });
    }
    if !item.genres.is_empty() {
        if !item.cast.is_empty() {
            ui.add_space(theme::SHEET_META_GAP);
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing =
                Vec2::new(theme::SHEET_LABEL_GAP, theme::SHEET_META_GAP);
            ui.label(
                RichText::new("Generi:")
                    .font(line_font.clone())
                    .color(theme::TEXT_MUTED),
            );
            ui.label(
                RichText::new(item.genres.join(", "))
                    .font(line_font)
                    .color(theme::TEXT_BODY),
            );
        });
    }
}

fn detail_series_heading(
    ui: &mut egui::Ui,
    seasons: &[Season],
    selected_idx: usize,
    next_season: &mut Option<(usize, Season)>,
) {
    let width = ui.available_width().max(0.0);
    let (row_rect, _) =
        ui.allocate_exact_size(Vec2::new(width, theme::FIELD_HEIGHT), egui::Sense::hover());
    let has_select = !seasons.is_empty();
    let select_left = if has_select {
        (row_rect.right() - theme::SHEET_SEASON_SELECT_W).max(row_rect.left())
    } else {
        row_rect.right()
    };
    let title_rect = Rect::from_min_max(
        row_rect.min,
        Pos2::new(select_left, row_rect.bottom()),
    );
    let mut title_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("detail_series_title")
            .max_rect(title_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    section_header(&mut title_ui, "Episodi");
    if !has_select {
        return;
    }

    let select_rect = Rect::from_min_size(
        Pos2::new(select_left, row_rect.top()),
        Vec2::new(theme::SHEET_SEASON_SELECT_W, theme::FIELD_HEIGHT),
    );
    let mut select_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("detail_season_select")
            .max_rect(select_rect)
            .layout(Layout::top_down(Align::LEFT)),
    );
    let cur_name = seasons
        .get(selected_idx)
        .map(|s| s.name.clone())
        .unwrap_or_else(|| "Stagione".to_string());
    let names: Vec<&str> = seasons.iter().map(|s| s.name.as_str()).collect();
    let res = select(
        &mut select_ui,
        "detail_season_dropdown",
        &cur_name,
        &names,
        Some(selected_idx),
        theme::SHEET_SEASON_SELECT_W,
    );
    if let Some(idx) = res.picked {
        if let Some(season) = seasons.get(idx) {
            *next_season = Some((idx, season.clone()));
        }
    }
}

fn episode_row(
    ui: &mut egui::Ui,
    images: &mut ImageShelf,
    item: &CatalogItem,
    ep: &Episode,
    idx: usize,
    highlighted: bool,
    clicked_ep: &mut Option<Episode>,
    scale: f32,
) -> Rect {
    let pic_w = (theme::EPISODE_PIC_W * scale).round();
    let pic_h = (theme::EPISODE_PIC_H * scale).round();
    let row_min_h = (theme::EPISODE_ROW_MIN_H * scale).round();
    let avail_w = ui.available_width().max(0.0);
    let column_w = (avail_w - 2.0 * theme::ITEM_PAD).max(0.0);
    let text_w = (column_w
        - theme::EPISODE_NUM_W
        - 2.0 * theme::EPISODE_GAP
        - pic_w)
        .max(0.0);

    let name_font = FontId::new(theme::FONT_BODY, theme::bold_family(ui.ctx()));
    let meta_font = FontId::new(theme::FONT_META, egui::FontFamily::Proportional);
    let runtime_text = ep.runtime_minutes.map(format_duration_minutes);
    let runtime_galley = runtime_text.as_ref().map(|rt| {
        let mut job = egui::text::LayoutJob::simple_singleline(
            rt.clone(),
            meta_font.clone(),
            theme::TEXT_MUTED,
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(text_w.max(0.0));
        ui.fonts(|f| f.layout_job(job))
    });
    let runtime_w = runtime_galley
        .as_ref()
        .map(|g| g.size().x)
        .unwrap_or(0.0);
    let name_w = (text_w
        - if runtime_galley.is_some() {
            runtime_w + theme::EPISODE_RUNTIME_GAP
        } else {
            0.0
        })
        .max(0.0);
    let name_galley = {
        let mut job = egui::text::LayoutJob::default();
        job.append(
            &ep.name,
            0.0,
            egui::text::TextFormat {
                font_id: name_font,
                color: theme::TEXT_PRIMARY,
                ..Default::default()
            },
        );
        job.wrap = egui::text::TextWrapping {
            max_width: name_w,
            max_rows: theme::EPISODE_TITLE_LINES,
            ..Default::default()
        };
        ui.fonts(|f| f.layout_job(job))
    };
    let desc_text = ep
        .description
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|s| truncate_text(s, theme::EPISODE_OVERVIEW_CHARS))
        .or_else(|| ep.premiere_date.as_deref().map(|d| format!("In arrivo: {d}")));
    let overview_galley = desc_text.map(|text| {
        let mut job = egui::text::LayoutJob::default();
        job.append(
            &text,
            0.0,
            egui::text::TextFormat {
                font_id: meta_font,
                color: theme::TEXT_MUTED,
                ..Default::default()
            },
        );
        job.wrap = egui::text::TextWrapping {
            max_width: text_w.max(0.0),
            ..Default::default()
        };
        ui.fonts(|f| f.layout_job(job))
    });

    let name_size = name_galley.size();
    let overview_h = overview_galley
        .as_ref()
        .map(|g| g.size().y + theme::EPISODE_TEXT_GAP)
        .unwrap_or(0.0);
    let text_h = name_size.y + overview_h;
    let content_h = row_min_h.max(text_h);
    let min_h = content_h + 2.0 * theme::EPISODE_ROW_PAD_Y;
    let first_line_offset = name_galley
        .rows
        .first()
        .map(|r| r.rect.center().y)
        .unwrap_or(name_size.y * 0.5);

    ui.push_id(("ep_row", idx, &ep.id), |ui| {
        let row = list_row(ui, min_h, highlighted, |ui| {
            let rect = ui.max_rect();
            let inner = Rect::from_min_size(rect.min, Vec2::new(rect.width().max(0.0), min_h));
            let center_y = inner.center().y;
            let painter = ui.painter();

            let number_color = if highlighted {
                theme::TEXT_PRIMARY
            } else {
                theme::TEXT_MUTED
            };
            painter.text(
                Pos2::new(inner.left() + theme::EPISODE_NUM_W * 0.5, center_y),
                Align2::CENTER_CENTER,
                format!("{}", ep.episode_number),
                FontId::new(theme::FONT_BODY, theme::semi_family(ui.ctx())),
                number_color,
            );

            let picture = Rect::from_min_size(
                Pos2::new(
                    inner.left() + theme::EPISODE_NUM_W + theme::EPISODE_GAP,
                    center_y - pic_h * 0.5,
                ),
                Vec2::new(pic_w, pic_h),
            );
            let episode_priority = if picture.intersects(ui.clip_rect()) {
                Some(Priority::Featured)
            } else if picture.intersects(near_rect(ui)) {
                Some(Priority::Near)
            } else {
                None
            };
            if let Some(priority) = episode_priority {
                images.want(
                    ImageKind::Episode,
                    &ep.id,
                    ep.image_url.as_slice(),
                    priority,
                );
                if priority != Priority::Near {
                    images.note_missing(ImageKind::Episode, &ep.id, ep.image_url.as_slice());
                }
                let episode_tex = images.get(ImageKind::Episode, &ep.id);
                let stand_in = images
                    .get(ImageKind::Backdrop, &item.id)
                    .or_else(|| images.get(ImageKind::Poster, &item.id));
                if let Some(tex) = episode_tex {
                    paint_texture_cover(painter, picture, tex, theme::RADIUS_CARD, 0.5);
                } else if let Some(tex) = stand_in {
                    paint_texture_cover(painter, picture, tex, theme::RADIUS_CARD, 0.5);
                    painter.rect_filled(
                        picture,
                        Rounding::same(theme::RADIUS_CARD),
                        theme::SCRIM_STAND_IN,
                    );
                } else {
                    painter.rect_filled(
                        picture,
                        Rounding::same(theme::RADIUS_CARD),
                        theme::CONTROL,
                    );
                }
            }

            let text_left = picture.right() + theme::EPISODE_GAP;
            let text_top = center_y - text_h * 0.5;
            painter.galley(
                Pos2::new(text_left, text_top),
                name_galley.clone(),
                theme::TEXT_PRIMARY,
            );
            if let Some(ref rt_galley) = runtime_galley {
                let first_center = text_top + first_line_offset;
                let after_name = text_left + name_size.x + theme::EPISODE_RUNTIME_GAP;
                let max_x = (text_left + text_w - rt_galley.size().x).max(text_left);
                let rt_x = after_name.min(max_x);
                painter.galley(
                    Pos2::new(rt_x, first_center - rt_galley.size().y * 0.5),
                    rt_galley.clone(),
                    theme::TEXT_MUTED,
                );
            }
            if let Some(ref ov_galley) = overview_galley {
                painter.galley(
                    Pos2::new(
                        text_left,
                        text_top + name_size.y + theme::EPISODE_TEXT_GAP,
                    ),
                    ov_galley.clone(),
                    theme::TEXT_MUTED,
                );
            }
            picture
        });
        let lit = ui.rect_contains_pointer(row.response.rect) || row.response.has_focus();
        if lit {
            let picture = row.inner;
            let painter = ui.painter();
            painter.rect_filled(
                picture,
                Rounding::same(theme::RADIUS_CARD),
                theme::SCRIM_THUMB,
            );
            painter.circle_filled(
                picture.center(),
                theme::EPISODE_PLAY_RADIUS,
                theme::PLAY_DISC,
            );
            draw_icon(
                painter,
                Rect::from_center_size(picture.center(), Vec2::splat(theme::EPISODE_PLAY_ICON)),
                Icon::Play,
                theme::TEXT_PRIMARY,
            );
        }
        if row.response.clicked() {
            *clicked_ep = Some(ep.clone());
        }
        row.response.rect
    })
    .inner
}

fn detail_similar(
    ui: &mut egui::Ui,
    similar: &[CatalogItem],
    images: &mut ImageShelf,
    labels: &mut PosterLabels,
    switch_detail_id: &mut Option<String>,
) {
    let avail_w = ui.available_width();
    let gap = theme::POSTER_GAP_DESKTOP;
    let aspect = theme::POSTER_W / theme::POSTER_H;
    let cols = ((avail_w + gap) / (theme::SHEET_SIMILAR_MIN_W + gap))
        .floor()
        .clamp(1.0, theme::SHEET_SIMILAR_MAX_COLS);
    let sim_w = ((avail_w - gap * (cols - 1.0)) / cols).floor();
    let sim_h = (sim_w / aspect).round();
    let near = near_rect(ui);
    for chunk in similar.chunks(cols as usize) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for sim in chunk {
                if draw_poster_card(
                    ui,
                    sim,
                    images,
                    labels,
                    Priority::Featured,
                    near,
                    Vec2::new(sim_w, sim_h),
                    true,
                ) {
                    *switch_detail_id = Some(sim.id.clone());
                }
            }
        });
        ui.add_space(gap - ui.spacing().item_spacing.y);
    }
}
