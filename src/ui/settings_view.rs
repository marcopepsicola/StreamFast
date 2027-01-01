//! Full-window settings page: header, scrolling sidebar and scrolling section column.

use std::time::Instant;

use eframe::egui::{self, Align, Color32, Layout, Pos2, Rect, RichText, Sense, Vec2};

use crate::cache;
use crate::config;
use crate::theme;
use crate::title_index::TitleIndex;
use crate::types::SearchSource;
use crate::tmdb::{
    state_text, TmdbKeyState, ATTRIBUTION, ATTRIBUTION_IT, KEY_MEMORY, KEY_PURPOSE, KEY_WHERE,
};
use crate::updater;
use crate::version_badges::{example_badges, BadgeGroup, BadgePrefs, LanguageList};
use crate::widgets::{
    check_box, loading_line, plain_icon_button, primary_button, secondary_button, section_header,
    select, sidebar_item, slider, Icon,
};

use super::badge_languages_view::badge_language_list;
use super::versions_view::draw_version_badges;
use super::{AppMode, StreamFastApp, View, AUDIO_LANG_OPTIONS, SUB_LANG_OPTIONS};

fn section_title(tab: usize) -> &'static str {
    match tab {
        0 => "Riproduzione",
        1 => "Lettore",
        2 => "Audio",
        3 => "Sottotitoli",
        4 => "Esplorazione",
        5 => "Account",
        6 => "Cache",
        8 => "Badge",
        _ => "Informazioni",
    }
}

fn sidebar_group_label(ui: &mut egui::Ui, ctx: &egui::Context, text: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(theme::ITEM_PAD);
        ui.label(
            RichText::new(text)
                .font(egui::FontId::new(theme::FONT_META, theme::semi_family(ctx)))
                .color(theme::TEXT_MUTED),
        );
    });
}

pub(super) fn body_text(ui: &mut egui::Ui, text: &str, color: Color32) {
    ui.add(
        egui::Label::new(
            RichText::new(text)
                .size(theme::FONT_BODY)
                .color(color),
        )
        .wrap(),
    );
}

/// A row `MIN_HIT` high with its label at the left and a right-aligned control.
pub(super) fn option_row(
    ui: &mut egui::Ui,
    text: &str,
    control_size: Vec2,
    add_control: impl FnOnce(&mut egui::Ui),
) {
    let row_w = ui.available_width().max(0.0);
    let (row_rect, _) = ui.allocate_exact_size(Vec2::new(row_w, theme::MIN_HIT), Sense::hover());
    let control_rect = Rect::from_min_size(
        Pos2::new(
            row_rect.right() - control_size.x,
            row_rect.center().y - control_size.y * 0.5,
        ),
        control_size,
    );
    let text_w = (control_rect.left() - row_rect.left() - theme::SETTINGS_ROW_GAP).max(0.0);
    let text_rect = Rect::from_min_size(row_rect.min, Vec2::new(text_w, theme::MIN_HIT));
    let mut text_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(("settings_option_text", text))
            .max_rect(text_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    text_ui.set_clip_rect(ui.clip_rect());
    text_ui.add(
        egui::Label::new(
            RichText::new(text)
                .size(theme::FONT_BODY)
                .color(theme::TEXT_PRIMARY),
        )
        .truncate(),
    );
    let mut control_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(("settings_option_control", text))
            .max_rect(control_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    control_ui.set_clip_rect(ui.clip_rect());
    add_control(&mut control_ui);
}

impl StreamFastApp {
    pub(super) fn render_settings_modal(&mut self, ctx: &egui::Context) {
        if !self.show_settings_modal {
            return;
        }
        let screen = ctx.screen_rect();
        let pad = theme::page_padding(screen.width());
        let compact = theme::is_compact(screen.width());
        let sidebar_w = if compact {
            theme::SETTINGS_SIDEBAR_W_COMPACT
        } else {
            theme::SETTINGS_SIDEBAR_W
        };
        let gap = if compact {
            theme::SETTINGS_GAP_COMPACT
        } else {
            theme::SETTINGS_GAP
        };

        let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let popup_open = ctx.memory(|m| m.any_popup_open());
        let mut close = esc && !popup_open;
        // Esc with a drop-down open only closes the drop-down, not the page.
        if esc && popup_open {
            ctx.memory_mut(|m| m.close_popup());
        }
        let mut changed = false;

        egui::Area::new(egui::Id::new("settings_modal"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .fade_in(false)
            .constrain(false)
            .show(ctx, |ui| {
                ui.set_clip_rect(screen);
                ui.visuals_mut().clip_rect_margin = 0.0;
                let _ = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(screen, theme::SQUARE, theme::BG);

                let header_rect = Rect::from_min_max(
                    Pos2::new(screen.left(), screen.top()),
                    Pos2::new(screen.right(), screen.top() + theme::SETTINGS_HEADER_H),
                );
                let title_rect = Rect::from_min_max(
                    Pos2::new(screen.left() + pad, screen.top()),
                    Pos2::new(screen.right(), screen.top() + theme::SETTINGS_HEADER_H),
                );
                let mut title_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("settings_title")
                        .max_rect(title_rect)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                title_ui.set_clip_rect(header_rect);
                title_ui.label(
                    RichText::new("Impostazioni")
                        .size(theme::FONT_HERO_TITLE_LONG)
                        .family(theme::bold_family(ctx))
                        .color(theme::TEXT_PRIMARY),
                );

                let icon_margin = (theme::MIN_HIT - theme::ICON_PLAIN) * 0.5;
                let close_left = screen.right() - pad + icon_margin - theme::MIN_HIT;
                let close_rect = Rect::from_min_size(
                    Pos2::new(
                        close_left,
                        screen.top() + (theme::SETTINGS_HEADER_H - theme::MIN_HIT) * 0.5,
                    ),
                    Vec2::splat(theme::MIN_HIT),
                );
                let mut close_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("settings_close")
                        .max_rect(close_rect)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                close_ui.set_clip_rect(header_rect);
                if plain_icon_button(&mut close_ui, Icon::Close, theme::ICON_PLAIN, "Chiudi")
                    .clicked()
                {
                    close = true;
                }

                let body_top = screen.top() + theme::SETTINGS_HEADER_H + theme::WINDOW_TITLE_GAP;

                let sidebar_rect = Rect::from_min_max(
                    Pos2::new(screen.left() + pad, body_top),
                    Pos2::new(screen.left() + pad + sidebar_w, screen.bottom()),
                );
                let mut sidebar_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("settings_sidebar_ui")
                        .max_rect(sidebar_rect)
                        .layout(Layout::top_down(Align::LEFT)),
                );
                sidebar_ui.set_clip_rect(sidebar_rect);
                sidebar_ui.visuals_mut().clip_rect_margin = 0.0;
                egui::ScrollArea::vertical()
                    .id_salt("settings_sidebar")
                    .auto_shrink([false, false])
                    .show(&mut sidebar_ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let groups: [(&str, &[(usize, &str)]); 3] = [
                            (
                                "VISIONE",
                                &[
                                    (0, "Riproduzione"),
                                    (1, "Lettore"),
                                    (2, "Audio"),
                                    (3, "Sottotitoli"),
                                ],
                            ),
                            ("ASPETTO E STILE", &[(4, "Esplorazione"), (8, "Badge")]),
                            (
                                "APP",
                                &[(5, "Account"), (6, "Cache"), (7, "Informazioni")],
                            ),
                        ];
                        for (gi, (group, entries)) in groups.iter().enumerate() {
                            if gi > 0 {
                                ui.add_space(theme::SETTINGS_GROUP_GAP);
                            }
                            sidebar_group_label(ui, ctx, group);
                            ui.add_space(theme::SETTINGS_GROUP_LABEL_GAP);
                            for (ei, (idx, label)) in entries.iter().enumerate() {
                                if ei > 0 {
                                    ui.add_space(theme::SETTINGS_ITEM_GAP);
                                }
                                if sidebar_item(ui, label, self.settings_tab == *idx).clicked()
                                    && self.settings_tab != *idx
                                {
                                    self.settings_tab = *idx;
                                    ctx.memory_mut(|m| m.close_popup());
                                }
                            }
                        }
                        ui.add_space(theme::WINDOW_PAD);
                    });

                let content_left = screen.left() + pad + sidebar_w + gap;
                let content_w =
                    theme::SETTINGS_TEXT_W.min((screen.right() - pad - content_left).max(0.0));

                let title_rect = Rect::from_min_max(
                    Pos2::new(content_left, body_top),
                    Pos2::new(content_left + content_w, screen.bottom()),
                );
                let mut section_header_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("settings_section_header")
                        .max_rect(title_rect)
                        .layout(Layout::top_down(Align::LEFT)),
                );
                section_header_ui.set_clip_rect(title_rect);
                section_header(&mut section_header_ui, section_title(self.settings_tab));
                let section_title_h = section_header_ui.min_rect().height();
                let scroll_top = body_top + section_title_h + theme::WINDOW_TITLE_GAP;

                let viewport = Rect::from_min_max(
                    Pos2::new(content_left - theme::SETTINGS_CONTENT_INSET, scroll_top),
                    Pos2::new(screen.right(), screen.bottom()),
                );
                let mut content_parent = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("settings_content_parent")
                        .max_rect(viewport)
                        .layout(Layout::top_down(Align::LEFT)),
                );
                content_parent.set_clip_rect(viewport);
                content_parent.visuals_mut().clip_rect_margin = 0.0;
                let tab = self.settings_tab;
                egui::ScrollArea::vertical()
                    .id_salt(("settings_content", tab))
                    .auto_shrink([false, false])
                    .show(&mut content_parent, |ui| {
                        let origin = ui.max_rect().min;
                        let body_rect = Rect::from_min_size(
                            Pos2::new(content_left, origin.y),
                            Vec2::new(content_w.max(0.0), ui.max_rect().height().max(1.0)),
                        );
                        let mut body_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .id_salt("settings_section_body")
                                .max_rect(body_rect)
                                .layout(Layout::top_down(Align::LEFT)),
                        );
                        body_ui.spacing_mut().item_spacing.y = theme::SETTINGS_ROW_GAP;
                        body_ui.set_clip_rect(ui.clip_rect());
                        self.render_settings_tab_content(
                            &mut body_ui,
                            ctx,
                            &mut changed,
                            &mut close,
                        );
                        let used = body_ui.min_rect();
                        ui.advance_cursor_after_rect(Rect::from_min_max(
                            Pos2::new(origin.x, origin.y),
                            Pos2::new(
                                origin.x + content_w.max(1.0) + theme::SETTINGS_CONTENT_INSET,
                                used.bottom(),
                            ),
                        ));
                    });
            });

        if changed {
            self.save_preferences();
        }
        if close {
            self.show_settings_modal = false;
            ctx.memory_mut(|m| m.close_popup());
        }
    }

    /// Badge settings: the poster labels switch and which badge groups the versions
    /// window shows, with a live example.
    /// Returns true when the choice changed.
    fn render_badge_settings(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        if check_box(ui, &mut self.poster_labels_enabled, "Etichette sui poster").changed() {
            changed = true;
        }
        body_text(
            ui,
            "Una scritta sul poster segnala le nuove uscite, i nuovi episodi e i registi e gli attori che conosci già.",
            theme::TEXT_MUTED,
        );
        ui.add_space(theme::SETTINGS_BLOCK_GAP);
        body_text(ui, "Badge delle versioni", theme::TEXT_PRIMARY);
        body_text(
            ui,
            "Scegli quali badge vedere accanto a ogni versione. Quelli nascosti si trovano comunque scrivendoli nel filtro.",
            theme::TEXT_MUTED,
        );
        let columns: [&[BadgeGroup]; 2] = [
            &[
                BadgeGroup::Languages,
                BadgeGroup::Subtitles,
                BadgeGroup::Resolution,
                BadgeGroup::Source,
                BadgeGroup::Hdr,
            ],
            &[
                BadgeGroup::Audio,
                BadgeGroup::Channels,
                BadgeGroup::Codec,
                BadgeGroup::Size,
                BadgeGroup::Service,
            ],
        ];
        let avail = ui.available_rect_before_wrap();
        let col_w = (avail.width() * 0.5).max(0.0);
        let mut bottom = avail.top();
        for (ci, groups) in columns.iter().enumerate() {
            let rect = Rect::from_min_size(
                Pos2::new(avail.left() + col_w * ci as f32, avail.top()),
                Vec2::new(col_w, avail.height().max(0.0)),
            );
            let mut col_ui = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(("settings_badge_col", ci))
                    .max_rect(rect)
                    .layout(Layout::top_down(Align::LEFT)),
            );
            col_ui.set_clip_rect(ui.clip_rect());
            col_ui.spacing_mut().item_spacing.y = 0.0;
            for group in groups.iter() {
                if check_box(
                    &mut col_ui,
                    self.badge_prefs.group_mut(*group),
                    group.label(),
                )
                .changed()
                {
                    changed = true;
                }
            }
            bottom = bottom.max(col_ui.min_rect().bottom());
        }
        ui.advance_cursor_after_rect(Rect::from_min_max(
            avail.min,
            Pos2::new(avail.right(), bottom),
        ));

        ui.add_space(theme::SETTINGS_BLOCK_GAP);
        ui.horizontal(|ui| {
            if secondary_button(ui, "Scelta iniziale", None).clicked() {
                let initial = BadgePrefs::default();
                if self.badge_prefs != initial {
                    self.badge_prefs = initial;
                    changed = true;
                }
            }
            if secondary_button(ui, "Mostra tutti", None).clicked() {
                let all = BadgePrefs::all();
                if self.badge_prefs != all {
                    self.badge_prefs = all;
                    changed = true;
                }
            }
        });

        ui.add_space(theme::SETTINGS_BLOCK_GAP);
        body_text(ui, "Lingue nei badge", theme::TEXT_PRIMARY);
        body_text(
            ui,
            "Scegli quali lingue vedere accanto a ogni versione. Quelle nascoste si trovano comunque scrivendole nel filtro.",
            theme::TEXT_MUTED,
        );
        if badge_language_list(
            ui,
            LanguageList::Audio,
            &mut self.badge_languages,
            &mut self.badge_audio_open,
        ) {
            changed = true;
        }
        if badge_language_list(
            ui,
            LanguageList::Subtitles,
            &mut self.badge_languages,
            &mut self.badge_subtitles_open,
        ) {
            changed = true;
        }

        ui.add_space(theme::SETTINGS_BLOCK_GAP);
        body_text(ui, "Esempio", theme::TEXT_PRIMARY);
        let badges: Vec<_> = example_badges(&self.badge_languages)
            .into_iter()
            .filter(|b| self.badge_prefs.shows(b.group()))
            .collect();
        if badges.is_empty() {
            body_text(
                ui,
                "Nessun badge: resta solo il nome della versione.",
                theme::TEXT_MUTED,
            );
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing =
                    Vec2::new(theme::VERSION_BADGE_GAP, theme::VERSION_BADGE_GAP);
                draw_version_badges(ui, &badges);
            });
        }
        changed
    }

    pub(super) fn render_settings_tab_content(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        changed: &mut bool,
        close: &mut bool,
    ) {
        match self.settings_tab {
            0 => {
                if check_box(
                    ui,
                    &mut self.auto_play_first_stream,
                    "Riproduci automaticamente la prima versione",
                )
                .changed()
                {
                    *changed = true;
                }
                if check_box(
                    ui,
                    &mut self.prepare_ahead,
                    "Prepara i video in anticipo quando apri una scheda",
                )
                .changed()
                {
                    *changed = true;
                }
            }
            1 => {
                let mut volume = self.default_volume;
                let mut volume_changed = false;
                let label = format!("Volume iniziale: {volume}%");
                option_row(
                    ui,
                    &label,
                    Vec2::new(theme::SETTINGS_CONTROL_W, theme::SLIDER_HEIGHT),
                    |row_ui| {
                        volume_changed = slider(
                            row_ui,
                            &mut volume,
                            0..=100,
                            theme::SETTINGS_CONTROL_W,
                            true,
                        )
                        .changed();
                    },
                );
                if volume_changed {
                    self.default_volume = volume;
                    self.volume = self.default_volume as f32;
                    self.player.set_volume(self.volume as f64);
                    *changed = true;
                }

                let backend_name = self.player.capabilities().backend_name.to_string();
                body_text(
                    ui,
                    &format!("Backend attivo: {backend_name}"),
                    theme::TEXT_BODY,
                );

                if backend_name != "libmpv" {
                    ui.add_space(theme::SETTINGS_BLOCK_GAP);
                    if self.libmpv_installing {
                        loading_line(ui, "");
                    } else if secondary_button(ui, "Installa libmpv (codec universali)", None)
                        .clicked()
                    {
                        self.install_libmpv_async(ctx);
                    }
                }
            }
            2 => {
                let selected = AUDIO_LANG_OPTIONS
                    .iter()
                    .position(|opt| *opt == self.default_audio_lang.as_str());
                let picked = select(
                    ui,
                    "pref_audio_lang",
                    &self.default_audio_lang,
                    AUDIO_LANG_OPTIONS,
                    selected,
                    theme::SETTINGS_CONTROL_W,
                )
                .picked;
                if let Some(i) = picked {
                    let lang = AUDIO_LANG_OPTIONS[i];
                    if self.default_audio_lang != lang {
                        self.default_audio_lang = lang.to_string();
                        *changed = true;
                    }
                }
            }
            3 => {
                let selected = SUB_LANG_OPTIONS
                    .iter()
                    .position(|opt| *opt == self.default_sub_lang.as_str());
                let picked = select(
                    ui,
                    "pref_sub_lang",
                    &self.default_sub_lang,
                    SUB_LANG_OPTIONS,
                    selected,
                    theme::SETTINGS_CONTROL_W,
                )
                .picked;
                if let Some(i) = picked {
                    let lang = SUB_LANG_OPTIONS[i];
                    if self.default_sub_lang != lang {
                        self.default_sub_lang = lang.to_string();
                        *changed = true;
                    }
                }
            }
            4 => {
                let source_labels = ["Entrambi", "Solo TMDB", "Solo AIOStreams"];
                let source_current = match self.search_source {
                    SearchSource::Both => "Entrambi",
                    SearchSource::Tmdb => "Solo TMDB",
                    SearchSource::AioStreams => "Solo AIOStreams",
                };
                let source_selected = match self.search_source {
                    SearchSource::Both => Some(0),
                    SearchSource::Tmdb => Some(1),
                    SearchSource::AioStreams => Some(2),
                };
                let mut source_picked = None;
                option_row(
                    ui,
                    "Fonte della ricerca",
                    Vec2::new(theme::SETTINGS_CONTROL_W, theme::FIELD_HEIGHT),
                    |row_ui| {
                        source_picked = select(
                            row_ui,
                            "search_source_combo",
                            source_current,
                            &source_labels,
                            source_selected,
                            theme::SETTINGS_CONTROL_W,
                        )
                        .picked;
                    },
                );
                if let Some(i) = source_picked {
                    let value =
                        [SearchSource::Both, SearchSource::Tmdb, SearchSource::AioStreams][i];
                    if self.search_source != value {
                        self.search_source = value;
                        *changed = true;
                        self.refresh_open_search(ctx);
                    }
                }
                let description = match self.search_source {
                    SearchSource::Both => {
                        "Mentre scrivi, StreamFast cerca nei tuoi cataloghi AIOStreams e su TMDB."
                    }
                    SearchSource::Tmdb => {
                        "Mentre scrivi, StreamFast cerca solo su TMDB. I titoli si aprono comunque con AIOStreams."
                    }
                    SearchSource::AioStreams => {
                        "Mentre scrivi, StreamFast cerca solo nei tuoi cataloghi AIOStreams."
                    }
                };
                body_text(ui, description, theme::TEXT_MUTED);
                if matches!(
                    self.search_source,
                    SearchSource::Both | SearchSource::Tmdb
                ) {
                    let key_note = match self.tmdb_key {
                        TmdbKeyState::Missing => Some(
                            "Manca la chiave TMDB: per ora la ricerca usa solo AIOStreams. Vedi Informazioni.",
                        ),
                        TmdbKeyState::Unreadable => Some(
                            "La chiave TMDB non si è potuta leggere: per ora la ricerca usa solo AIOStreams. Vedi Informazioni.",
                        ),
                        TmdbKeyState::Rejected => Some(
                            "TMDB ha rifiutato la chiave: per ora la ricerca usa solo AIOStreams. Vedi Informazioni.",
                        ),
                        _ => None,
                    };
                    if let Some(note) = key_note {
                        body_text(ui, note, theme::TEXT_MUTED);
                    }
                }
                ui.add_space(theme::SETTINGS_BLOCK_GAP);
                if self.search_source != SearchSource::AioStreams {
                    body_text(ui, "Ricerca su TMDB", theme::TEXT_PRIMARY);
                    body_text(
                        ui,
                        "Questi filtri valgono solo per i titoli trovati su TMDB, non per quelli dei tuoi cataloghi.",
                        theme::TEXT_MUTED,
                    );
                    let filters_changed = self.render_tmdb_filters(ui);
                    if filters_changed {
                        *changed = true;
                        self.tmdb_index = TitleIndex::default();
                        if !self.search_submitted.is_empty() {
                            let q = self.search_submitted.clone();
                            self.show_local_results(&q);
                            self.run_search(ctx, &q, true);
                        }
                    }
                    ui.add_space(theme::SETTINGS_BLOCK_GAP);
                }
                let current = match self.top10_mode.as_str() {
                    "auto" => "Automatico",
                    "manual" => "Manuale",
                    _ => "Disattivato",
                };
                let selected = match self.top10_mode.as_str() {
                    "auto" => Some(1),
                    "manual" => Some(2),
                    _ => Some(0),
                };
                let labels = ["Disattivato", "Automatico", "Manuale"];
                let mut picked = None;
                option_row(
                    ui,
                    "Cataloghi con numeroni Top 10",
                    Vec2::new(theme::SETTINGS_CONTROL_W, theme::FIELD_HEIGHT),
                    |row_ui| {
                        picked = select(
                            row_ui,
                            "top10_mode_combo",
                            current,
                            &labels,
                            selected,
                            theme::SETTINGS_CONTROL_W,
                        )
                        .picked;
                    },
                );
                if let Some(i) = picked {
                    let value = ["off", "auto", "manual"][i];
                    if self.top10_mode != value {
                        self.top10_mode = value.to_string();
                        *changed = true;
                    }
                }
                if self.top10_mode == "manual" {
                    if let Some(ref m) = self.manifest {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for cat in &m.catalogs {
                            let mut checked = self.top10_catalog_ids.contains(&cat.id);
                            if check_box(ui, &mut checked, &cat.name).changed() {
                                if checked {
                                    if !self.top10_catalog_ids.contains(&cat.id) {
                                        self.top10_catalog_ids.push(cat.id.clone());
                                    }
                                } else {
                                    self.top10_catalog_ids.retain(|id| id != &cat.id);
                                }
                                *changed = true;
                            }
                        }
                        ui.spacing_mut().item_spacing.y = theme::SETTINGS_ROW_GAP;
                    }
                }
            }
            5 => {
                if let Some(p) = self
                    .profiles
                    .iter()
                    .find(|p| self.active_profile_id.as_deref() == Some(p.id.as_str()))
                {
                    let name = p.name.clone();
                    body_text(
                        ui,
                        &format!("Profilo attivo: {name}"),
                        theme::TEXT_BODY,
                    );
                    ui.add_space(theme::SETTINGS_BLOCK_GAP);
                }
                ui.horizontal(|ui| {
                    if secondary_button(ui, "Cambia profilo", None).clicked() {
                        self.profile_picked = false;
                        self.view = View::Profiles;
                        *close = true;
                    }
                    if secondary_button(ui, "Disconnetti", None).clicked() {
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
                        *close = true;
                    }
                });
            }
            6 => {
                if secondary_button(ui, "Svuota cache", None).clicked() {
                    self.forget_saved_catalogs();
                    self.forget_saved_images();
                    self.streams_cache.clear();
                    self.seasons_cache.clear();
                    self.episodes_cache.clear();
                    self.episodes_from_disk.clear();
                    self.episodes_fetching.clear();
                    self.series_fresh.clear();
                    self.open_title_index();
                }
            }
            8 => {
                if self.render_badge_settings(ui) {
                    *changed = true;
                }
            }
            _ => {
                let backend_name = self.player.capabilities().backend_name.to_string();
                body_text(
                    ui,
                    &format!("Versione: {}", updater::CURRENT_VERSION),
                    theme::TEXT_BODY,
                );
                body_text(ui, &format!("Backend: {backend_name}"), theme::TEXT_BODY);
                body_text(ui, &format!("Server: {}", self.base_url), theme::TEXT_BODY);

                ui.add_space(theme::SETTINGS_BLOCK_GAP);
                if secondary_button(ui, "Cerca aggiornamenti", None).clicked() {
                    self.last_update_check = Instant::now();
                    self.check_update_async(ctx);
                }

                if let Some(s) = self.update_status.clone() {
                    body_text(ui, &s, theme::TEXT_BODY);
                }

                if let Some(upd) = self.available_update.clone() {
                    if primary_button(ui, &format!("Aggiorna v{}", upd.version), None).clicked()
                    {
                        self.install_update_async(upd, ctx);
                    }
                }

                ui.add_space(theme::SETTINGS_BLOCK_GAP);
                body_text(ui, state_text(&self.tmdb_key), theme::TEXT_PRIMARY);
                body_text(ui, KEY_PURPOSE, theme::TEXT_BODY);
                body_text(ui, KEY_WHERE, theme::TEXT_BODY);
                body_text(ui, KEY_MEMORY, theme::TEXT_BODY);
                ui.add_space(theme::SETTINGS_BLOCK_GAP);
                if let Some(tex) = self.tmdb_logo_texture(ctx) {
                    let ts = tex.size_vec2();
                    let draw_w = theme::SETTINGS_LOGO_W;
                    let draw_h = if ts.x > 0.0 {
                        draw_w * ts.y / ts.x
                    } else {
                        0.0
                    };
                    let (rect, _) = ui.allocate_exact_size(
                        Vec2::new(draw_w, draw_h),
                        Sense::hover(),
                    );
                    ui.painter().image(
                        tex.id(),
                        rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        theme::IMAGE_TINT,
                    );
                    ui.add_space(theme::SETTINGS_BLOCK_GAP);
                }
                body_text(ui, ATTRIBUTION, theme::TEXT_BODY);
                body_text(ui, ATTRIBUTION_IT, theme::TEXT_MUTED);
            }
        }
        ui.add_space(theme::WINDOW_PAD);
    }
}
