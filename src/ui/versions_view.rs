//! Versions window: searchable list of streams for a title, in the Home style.

use eframe::egui::scroll_area::ScrollBarVisibility;
use eframe::egui::{
    self, Align, Align2, FontId, Layout, Pos2, Rect, RichText, Vec2,
};

use crate::theme;
use crate::types::StreamVersion;
use crate::version_badges::{
    stream_matches_filter, version_badges_in, BadgeLanguages, BadgePrefs, VersionBadge,
};
use crate::widgets::{
    compact_button, draw_icon, list_row, loading_line, search_field_on_window, tag_strong,
    version_badge, window_frame, Icon,
};

use super::{clean_display_text, find_last_version, truncate_text, StreamFastApp, View};

/// Precomputed badges and filter matches of the versions window rows.
#[derive(Default)]
pub(super) struct VersionRows {
    streams: Vec<StreamVersion>,
    preferred_sub: String,
    prefs: BadgePrefs,
    languages: BadgeLanguages,
    filter: String,
    badges: Vec<Vec<VersionBadge>>,
    shown: Vec<bool>,
    headlines: Vec<String>,
    meta_lines: Vec<String>,
}

impl VersionRows {
    pub(super) fn update(
        &mut self,
        streams: &[StreamVersion],
        preferred_sub: &str,
        filter_q: &str,
        prefs: BadgePrefs,
        languages: &BadgeLanguages,
    ) {
        // Comparing the whole list is on purpose: `streams` is replaced in many
        // places, so none of them has to remember to clear this cache.
        if self.streams.as_slice() != streams
            || self.preferred_sub != preferred_sub
            || self.prefs != prefs
            || self.languages != *languages
        {
            self.streams = streams.to_vec();
            self.preferred_sub = preferred_sub.to_string();
            self.prefs = prefs;
            self.languages = languages.clone();
            self.badges = streams
                .iter()
                .map(|s| {
                    version_badges_in(s, preferred_sub, languages)
                        .into_iter()
                        .filter(|b| prefs.shows(b.group()))
                        .collect()
                })
                .collect();
            self.filter = filter_q.to_string();
            self.shown = shown_rows(streams, filter_q);
            let texts: Vec<(String, String)> = streams
                .iter()
                .map(|s| {
                    let (headline, meta_line) = row_texts(s);
                    (truncate_text(&headline, 76), truncate_text(&meta_line, 76))
                })
                .collect();
            self.headlines = texts.iter().map(|(h, _)| h.clone()).collect();
            self.meta_lines = texts.into_iter().map(|(_, m)| m).collect();
        } else if self.filter != filter_q {
            self.filter = filter_q.to_string();
            self.shown = shown_rows(streams, filter_q);
        }
    }
}

/// Cleaned headline (or the stream name when the title is empty) and meta line of a row.
fn row_texts(stream: &StreamVersion) -> (String, String) {
    let lines: Vec<String> = stream
        .title
        .lines()
        .map(clean_display_text)
        .filter(|l| !l.is_empty())
        .collect();
    let headline = lines
        .first()
        .cloned()
        .unwrap_or_else(|| clean_display_text(&stream.name));
    let meta_line = lines.get(1).cloned().unwrap_or_default();
    (headline, meta_line)
}

fn shown_rows(streams: &[StreamVersion], filter_q: &str) -> Vec<bool> {
    streams
        .iter()
        .map(|s| filter_q.is_empty() || stream_matches_filter(s, filter_q))
        .collect()
}

impl StreamFastApp {
    pub(super) fn render_versions_modal(&mut self, ctx: &egui::Context) {
        if !self.show_versions_modal {
            self.versions_scroll_pending = true;
            return;
        }
        let last_idx: Option<usize> = match self.versions_item_id.as_deref() {
            Some(item_id) => self
                .last_version_for(item_id)
                .and_then(|last| find_last_version(&self.streams, last)),
            None => None,
        };
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut chosen: Option<(usize, StreamVersion)> = None;
        let mut do_refresh = false;
        let mut copied_url: Option<String> = None;
        let mut scroll_done = false;
        let mut filter_text = std::mem::take(&mut self.versions_filter);

        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("versions_modal_backdrop"))
            .order(egui::Order::Tooltip)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, resp) =
                    ui.allocate_exact_size(screen.size(), egui::Sense::click());
                ui.painter().rect_filled(
                    rect,
                    egui::Rounding::same(theme::SQUARE),
                    theme::SCRIM,
                );
                if resp.clicked() {
                    close = true;
                }
            });

        let modal_w = (screen.width() - theme::VERSION_MARGIN_X)
            .clamp(theme::VERSION_MIN_W, theme::VERSION_MAX_W)
            .min((screen.width() - theme::VERSION_SCREEN_MARGIN).max(theme::VERSION_SCREEN_MIN));
        let modal_h = (screen.height() - theme::VERSION_MARGIN_Y)
            .clamp(theme::VERSION_MIN_H, theme::VERSION_MAX_H)
            .min((screen.height() - theme::VERSION_SCREEN_MARGIN).max(theme::VERSION_SCREEN_MIN));
        let filter_q = filter_text.trim().to_ascii_lowercase();
        let title = if self.versions_modal_title.is_empty() {
            "Scegli versione".to_string()
        } else {
            self.versions_modal_title.clone()
        };
        let modal_year = self.versions_modal_year.clone();
        let default_sub_lang = self.default_sub_lang.clone();
        let badge_prefs = self.badge_prefs;
        let streams_loading = self.streams_loading;
        let streams_error = self.streams_error.clone();
        let active_stream_idx = self.active_stream_idx;
        let in_player = self.view == View::Player;
        let scroll_pending = self.versions_scroll_pending;
        if !streams_loading {
            self.versions_rows.update(
                &self.streams,
                &default_sub_lang,
                &filter_q,
                badge_prefs,
                &self.badge_languages,
            );
        }
        let streams = &self.streams;
        let rows = &self.versions_rows;

        egui::Area::new(egui::Id::new("versions_modal_box"))
            .order(egui::Order::Debug)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_max_size(Vec2::new(modal_w, modal_h));
                let frame = window_frame(ui, &title, modal_w, |ui| {
                    let inner = ui.max_rect();
                    let width = inner.width().max(0.0);

                    let refresh_w = compact_button_width(ui, "Aggiorna");
                    let field_w =
                        (width - theme::VERSION_FILTER_GAP - refresh_w).max(0.0);
                    let filter_rect =
                        Rect::from_min_size(inner.min, Vec2::new(width, theme::MIN_HIT));
                    let mut filter_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .id_salt("versions_filter_row")
                            .max_rect(filter_rect)
                            .layout(Layout::left_to_right(Align::Center)),
                    );
                    filter_ui.spacing_mut().item_spacing.x = 0.0;
                    search_field_on_window(
                        &mut filter_ui,
                        "versions_filter",
                        &mut filter_text,
                        "Filtra versioni (es. 4K, 1080p, IT, DV, Atmos)...",
                        field_w,
                    );
                    filter_ui.add_space(theme::VERSION_FILTER_GAP);
                    if compact_button(&mut filter_ui, "Aggiorna").clicked() {
                        do_refresh = true;
                    }

                    let caption_text = if streams_loading {
                        // No count while searching; a space keeps the list height steady.
                        if modal_year.is_empty() {
                            " ".to_string()
                        } else {
                            modal_year.clone()
                        }
                    } else if !modal_year.is_empty() {
                        format!("{}  ·  {} versioni", modal_year, streams.len())
                    } else {
                        format!("{} versioni", streams.len())
                    };
                    let caption_top =
                        inner.top() + theme::MIN_HIT + theme::VERSION_CAPTION_GAP;
                    let caption_font =
                        FontId::new(theme::FONT_META, egui::FontFamily::Proportional);
                    let caption_rect = ui.painter().text(
                        Pos2::new(inner.left(), caption_top),
                        Align2::LEFT_TOP,
                        caption_text,
                        caption_font,
                        theme::TEXT_MUTED,
                    );
                    let list_area = Rect::from_min_max(
                        Pos2::new(inner.left(), caption_rect.max.y + theme::VERSION_LIST_GAP),
                        Pos2::new(inner.right(), inner.bottom()),
                    );

                    if streams_loading {
                        centered_loading(ui, list_area, "Ricerca stream su AIOStreams...");
                    } else if streams.is_empty() {
                        if let Some(err) = streams_error.as_deref() {
                            centered_message(ui, list_area, err, theme::ERROR);
                        } else {
                            centered_message(
                                ui,
                                list_area,
                                "Nessuna versione trovata.",
                                theme::TEXT_MUTED,
                            );
                        }
                    } else {
                        let mut list_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .id_salt("versions_list_area")
                                .max_rect(list_area)
                                .layout(Layout::top_down(Align::Min)),
                        );
                        // Keep scrolled content from painting past the list area.
                        list_ui.visuals_mut().clip_rect_margin = 0.0;
                        let scroll_target = last_idx.unwrap_or(0);
                        let mut cleared_pending = false;
                        egui::ScrollArea::vertical()
                            .id_salt("versions_modal_scroll")
                            .auto_shrink([false, false])
                            .scroll_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded)
                            .max_height(list_area.height())
                            .show(&mut list_ui, |ui| {
                                ui.set_min_height(list_area.height());
                                ui.spacing_mut().item_spacing.y = theme::VERSION_ROW_GAP;
                                for (idx, stream) in streams.iter().enumerate() {
                                    if !rows.shown[idx] {
                                        continue;
                                    }
                                    let active =
                                        active_stream_idx == Some(idx) && in_player;
                                    let is_last = last_idx == Some(idx);
                                    let headline = &rows.headlines[idx];
                                    let meta_line = &rows.meta_lines[idx];

                                    ui.push_id(("stream_row", idx), |ui| {
                                        let row = list_row(
                                            ui,
                                            theme::VERSION_ROW_MIN_H,
                                            active || is_last,
                                            |ui| {
                                                let inner = ui.max_rect();
                                                let inner_w = inner.width().max(0.0);
                                                let copy_w = compact_button_width(ui, "Copia");
                                                let text_w = (inner_w
                                                    - theme::VERSION_PLAY_W
                                                    - 2.0 * theme::VERSION_GAP
                                                    - copy_w)
                                                    .max(0.0);
                                                let text_left = inner.left()
                                                    + theme::VERSION_PLAY_W
                                                    + theme::VERSION_GAP;
                                                let text_top =
                                                    inner.top() + theme::VERSION_ROW_PAD_Y;
                                                let mut text_ui = ui.new_child(
                                                    egui::UiBuilder::new()
                                                        .id_salt("text")
                                                        .max_rect(Rect::from_min_size(
                                                            Pos2::new(text_left, text_top),
                                                            Vec2::new(text_w, 0.0),
                                                        ))
                                                        .layout(Layout::top_down(Align::Min)),
                                                );
                                                text_ui.spacing_mut().item_spacing = Vec2::ZERO;
                                                let headline_font = FontId::new(
                                                    theme::FONT_BODY,
                                                    theme::semi_family(ui.ctx()),
                                                );
                                                text_ui.add(
                                                    egui::Label::new(
                                                        RichText::new(headline.as_str())
                                                        .font(headline_font)
                                                        .color(theme::TEXT_PRIMARY),
                                                    )
                                                    .wrap(),
                                                );
                                                if !meta_line.is_empty() {
                                                    let meta_font = FontId::new(
                                                        theme::FONT_META,
                                                        egui::FontFamily::Proportional,
                                                    );
                                                    text_ui.add(
                                                        egui::Label::new(
                                                            RichText::new(meta_line.as_str())
                                                            .font(meta_font)
                                                            .color(theme::TEXT_MUTED),
                                                        )
                                                        .wrap(),
                                                    );
                                                }
                                                if is_last || !rows.badges[idx].is_empty() {
                                                    text_ui.add_space(theme::VERSION_BADGE_TOP_GAP);
                                                    text_ui.horizontal_wrapped(|ui| {
                                                        ui.spacing_mut().item_spacing = Vec2::new(
                                                            theme::VERSION_BADGE_GAP,
                                                            theme::VERSION_BADGE_GAP,
                                                        );
                                                        if is_last {
                                                            tag_strong(ui, "Ultima versione");
                                                        }
                                                        draw_version_badges(
                                                            ui,
                                                            &rows.badges[idx],
                                                        );
                                                    });
                                                }
                                                let text_h = (text_ui.min_rect().max.y - text_top)
                                                    .max(0.0);
                                                let final_h = (text_h
                                                    + 2.0 * theme::VERSION_ROW_PAD_Y)
                                                    .max(theme::VERSION_ROW_MIN_H);
                                                let center_y = inner.top() + final_h * 0.5;
                                                let copy_rect = Rect::from_min_size(
                                                    Pos2::new(
                                                        inner.right() - copy_w,
                                                        center_y - theme::MIN_HIT * 0.5,
                                                    ),
                                                    Vec2::new(copy_w, theme::MIN_HIT),
                                                );
                                                let mut copy_ui = ui.new_child(
                                                    egui::UiBuilder::new()
                                                        .id_salt("copy")
                                                        .max_rect(copy_rect)
                                                        .layout(Layout::left_to_right(Align::Center)),
                                                );
                                                let copy_resp =
                                                    compact_button(&mut copy_ui, "Copia");
                                                ui.expand_to_include_rect(Rect::from_min_size(
                                                    inner.min,
                                                    Vec2::new(inner_w, final_h),
                                                ));
                                                copy_resp
                                            },
                                        );
                                        let copy_resp = row.inner;
                                        let sign_center = Pos2::new(
                                            row.response.rect.left()
                                                + theme::ITEM_PAD
                                                + theme::VERSION_PLAY_W * 0.5,
                                            row.response.rect.center().y,
                                        );
                                        let sign_rect = Rect::from_center_size(
                                            sign_center,
                                            Vec2::splat(theme::VERSION_PLAY_ICON),
                                        );
                                        {
                                            let painter = ui.painter();
                                            if active {
                                                painter.circle_filled(
                                                    sign_center,
                                                    theme::VERSION_PLAY_DISC_RADIUS,
                                                    theme::BUTTON_LIGHT,
                                                );
                                                draw_icon(
                                                    painter,
                                                    sign_rect,
                                                    Icon::Play,
                                                    theme::BUTTON_LIGHT_TEXT,
                                                );
                                            } else {
                                                let lit = row.response.has_focus()
                                                    || (ui.rect_contains_pointer(
                                                        row.response.rect,
                                                    ) && !copy_resp.hovered());
                                                let color = if lit {
                                                    theme::TEXT_PRIMARY
                                                } else {
                                                    theme::TEXT_MUTED
                                                };
                                                draw_icon(painter, sign_rect, Icon::Play, color);
                                            }
                                        }
                                        if copy_resp.clicked() {
                                            copied_url = Some(stream.url.clone());
                                        } else if row.response.clicked() {
                                            chosen = Some((idx, stream.clone()));
                                        }
                                        if scroll_pending
                                            && !ui.is_sizing_pass()
                                            && idx == scroll_target
                                        {
                                            ui.scroll_to_rect_animation(
                                                row.response.rect,
                                                Some(Align::Center),
                                                egui::style::ScrollAnimation::none(),
                                            );
                                        }
                                    });
                                }
                                if scroll_pending && !ui.is_sizing_pass() {
                                    cleared_pending = true;
                                }
                            });
                        if cleared_pending {
                            scroll_done = true;
                        }
                    }
                    ui.expand_to_include_rect(inner);
                });
                if frame.closed {
                    close = true;
                }
            });

        self.versions_filter = filter_text;
        if let Some(url) = copied_url {
            ctx.copy_text(url);
            self.status_text = "Link copiato".to_string();
        }
        if scroll_done {
            self.versions_scroll_pending = false;
        }
        if do_refresh {
            self.refresh_versions(ctx);
        }
        if close {
            self.show_versions_modal = false;
            self.selected_episode_id = None;
            self.selected_episode_label = None;
        }
        if let Some((idx, s)) = chosen {
            self.open_and_play(&s, Some(idx));
        }
    }
}

fn compact_button_width(ui: &egui::Ui, label: &str) -> f32 {
    let font = FontId::new(theme::FONT_META, theme::semi_family(ui.ctx()));
    let width = ui.fonts(|f| {
        f.layout(label.to_owned(), font, theme::TEXT_PRIMARY, f32::INFINITY)
            .size()
            .x
    });
    width + 2.0 * theme::COMPACT_BUTTON_PAD_X
}

fn centered_message(ui: &mut egui::Ui, area: Rect, text: &str, color: egui::Color32) {
    let width = area.width().max(0.0);
    let font = FontId::new(theme::FONT_BODY, egui::FontFamily::Proportional);
    let galley = ui.fonts(|f| {
        f.layout_job(egui::text::LayoutJob::simple(
            text.to_owned(),
            font,
            color,
            width,
        ))
    });
    let pos = Pos2::new(
        area.center().x - galley.size().x * 0.5,
        area.center().y - galley.size().y * 0.5,
    );
    ui.painter().with_clip_rect(area).galley(pos, galley, color);
}

fn centered_loading(ui: &mut egui::Ui, area: Rect, text: &str) {
    let width = area.width().max(0.0);
    let text_w = (width - theme::SPINNER - theme::SPINNER_GAP).max(0.0);
    let font = FontId::new(theme::FONT_BODY, egui::FontFamily::Proportional);
    let galley = ui.fonts(|f| {
        f.layout_job(egui::text::LayoutJob::simple(
            text.to_owned(),
            font,
            theme::TEXT_MUTED,
            text_w,
        ))
    });
    let height = theme::SPINNER.max(galley.size().y);
    let line_rect = Rect::from_min_size(
        Pos2::new(area.left(), area.center().y - height * 0.5),
        Vec2::new(width, height),
    );
    let mut line_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("versions_loading")
            .max_rect(line_rect)
            .layout(Layout::top_down(Align::Center)),
    );
    loading_line(&mut line_ui, text);
}

pub(super) fn draw_version_badges(ui: &mut egui::Ui, badges: &[VersionBadge]) {
    for b in badges {
        version_badge(ui, b);
    }
}
