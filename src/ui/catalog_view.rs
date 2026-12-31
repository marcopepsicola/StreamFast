//! Open catalog window: a catalog's titles in the Home style.

use eframe::egui::scroll_area::ScrollBarVisibility;
use eframe::egui::{self, Align, Align2, FontId, Layout, Pos2, Rect, Vec2};

use crate::theme;
use crate::types::{CatalogItem, CatalogRef};
use crate::widgets::window_frame;

use super::{draw_poster_grid, page_message, PageMessage, StreamFastApp};

impl StreamFastApp {
    pub(super) fn render_catalog_modal(&mut self, ctx: &egui::Context) {
        let Some((cat_id, cat_name)) = self.catalog_modal.clone() else {
            return;
        };
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape))
            && !self.show_detail_modal
            && !self.show_versions_modal
            && !self.show_settings_modal;
        let mut open_detail_id: Option<String> = None;

        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("catalog_modal_backdrop"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
                ui.painter().rect_filled(
                    rect,
                    egui::Rounding::same(theme::SQUARE),
                    theme::SCRIM,
                );
                if resp.clicked()
                    && !self.show_detail_modal
                    && !self.show_versions_modal
                    && !self.show_settings_modal
                {
                    close = true;
                }
            });

        let modal_w = (screen.width() - theme::CATALOG_MARGIN_X)
            .clamp(
                theme::CATALOG_MIN_W,
                theme::CATALOG_MAX_W.max(screen.width() * theme::CATALOG_SCREEN_W),
            )
            .min((screen.width() - theme::CATALOG_SCREEN_MARGIN).max(theme::CATALOG_SCREEN_MIN));
        let modal_h = (screen.height() - theme::CATALOG_MARGIN_Y)
            .clamp(
                theme::CATALOG_MIN_H,
                theme::CATALOG_MAX_H.max(screen.height() * theme::CATALOG_SCREEN_H),
            )
            .min((screen.height() - theme::CATALOG_SCREEN_MARGIN).max(theme::CATALOG_SCREEN_MIN));

        let has_rows = self.catalog_rows.contains_key(&cat_id);
        let items: Vec<CatalogItem> = self
            .catalog_rows
            .get(&cat_id)
            .cloned()
            .unwrap_or_default();
        let has_titles = !items.is_empty();
        let error_text = if has_rows {
            None
        } else {
            self.catalog_errors.get(&cat_id).map(|reason| {
                let catalog = self
                    .manifest
                    .as_ref()
                    .and_then(|m| m.catalogs.iter().find(|c| c.id == cat_id).cloned())
                    .unwrap_or_else(|| CatalogRef {
                        media_type: String::new(),
                        id: cat_id.clone(),
                        name: cat_name.clone(),
                    });
                self.catalog_error_texts(std::slice::from_ref(&catalog), false)
                    .into_iter()
                    .next()
                    .map(|(_, text)| text)
                    .unwrap_or_else(|| {
                        format!(
                            "Impossibile caricare il catalogo \"{}\". {}",
                            cat_name, reason
                        )
                    })
            })
        };

        egui::Area::new(egui::Id::new("catalog_modal_box"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_max_size(Vec2::new(modal_w, modal_h));
                let frame = window_frame(ui, &cat_name, modal_w, |ui| {
                    let inner = ui.max_rect();
                    if has_titles {
                        let caption_font =
                            FontId::new(theme::FONT_META, egui::FontFamily::Proportional);
                        let caption_rect = ui.painter().text(
                            inner.min,
                            Align2::LEFT_TOP,
                            format!("({} titoli)", items.len()),
                            caption_font,
                            theme::TEXT_MUTED,
                        );
                        let list_top = caption_rect.max.y + theme::CATALOG_CAPTION_GAP;
                        let panel_right = inner.right() + theme::WINDOW_PAD;
                        let scroll_rect = Rect::from_min_max(
                            Pos2::new(inner.left(), list_top),
                            Pos2::new(panel_right - theme::CATALOG_BAR_INSET, inner.bottom()),
                        );
                        let mut scroll_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .id_salt("catalog_scroll_area")
                                .max_rect(scroll_rect)
                                .layout(Layout::top_down(Align::Min)),
                        );
                        scroll_ui.set_clip_rect(scroll_rect);
                        scroll_ui.visuals_mut().clip_rect_margin = 0.0;
                        egui::ScrollArea::vertical()
                            .id_salt(("catalog_modal_scroll", &cat_id))
                            .auto_shrink([false, false])
                            .scroll_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded)
                            .max_height(scroll_rect.height())
                            .show(&mut scroll_ui, |ui| {
                                let content_max = ui.max_rect();
                                let grid_rect = Rect::from_min_size(
                                    Pos2::new(inner.left(), content_max.top()),
                                    Vec2::new(inner.width(), content_max.height().max(0.0)),
                                );
                                let clip = ui.clip_rect();
                                let grid_clip = Rect::from_min_max(
                                    Pos2::new(inner.left().max(clip.left()), clip.top()),
                                    Pos2::new(inner.right().min(clip.right()), clip.bottom()),
                                );
                                let mut grid_ui = ui.new_child(
                                    egui::UiBuilder::new()
                                        .id_salt("catalog_grid")
                                        .max_rect(grid_rect)
                                        .layout(Layout::top_down(Align::Min)),
                                );
                                grid_ui.set_clip_rect(grid_clip);
                                if let Some(id) = draw_poster_grid(
                                    &mut grid_ui,
                                    &items,
                                    &mut self.images,
                                    &mut self.poster_labels,
                                    0.0,
                                    true,
                                ) {
                                    open_detail_id = Some(id);
                                }
                                ui.expand_to_include_rect(grid_ui.min_rect());
                            });
                    } else if let Some(text) = error_text.as_deref() {
                        page_message(ui, PageMessage::Error, text, 0.0);
                    } else if !has_rows {
                        page_message(
                            ui,
                            PageMessage::Loading,
                            "Caricamento cataloghi...",
                            0.0,
                        );
                    } else {
                        page_message(
                            ui,
                            PageMessage::Empty,
                            "Nessun risultato trovato.",
                            0.0,
                        );
                    }
                    ui.expand_to_include_rect(inner);
                });
                if frame.closed {
                    close = true;
                }
            });

        if close {
            self.catalog_modal = None;
        }
        if let Some(id) = open_detail_id {
            self.open_detail(id, ctx);
        }
    }
}
