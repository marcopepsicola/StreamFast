//! Login page: connection form in the Home style.

use eframe::egui::scroll_area::ScrollBarVisibility;
use eframe::egui::{self, Align, Color32, FontId, Layout, Vec2};

use crate::theme;
use crate::updater;
use crate::widgets::{
    field_label, loading_line, primary_button, secondary_button, select, text_field, TextField,
};

use super::{StreamFastApp, PUBLIC_INSTANCES};

fn paint_text_line(ui: &mut egui::Ui, text: &str, font: FontId, color: Color32) {
    let galley = ui.fonts(|f| f.layout_no_wrap(text.to_owned(), font, color));
    let width = ui.available_width().max(0.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, galley.size().y), egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().galley(rect.min, galley, color);
    }
}

impl StreamFastApp {
    pub(super) fn render_login(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut do_connect = false;
        let mut do_mock = false;

        let title_font = FontId::new(theme::FONT_HERO_TITLE_LONG, theme::bold_family(ctx));
        let body_font = FontId::proportional(theme::FONT_BODY);
        let meta_font = FontId::proportional(theme::FONT_META);
        let button_font = FontId::new(theme::FONT_BUTTON, theme::semi_family(ctx));
        let page = ui.available_rect_before_wrap();
        let pad = theme::page_padding(ctx.screen_rect().width());
        let col_w = theme::LOGIN_W.min((page.width() - 2.0 * pad).max(0.0));
        let row_h = |font: &FontId| ui.fonts(|f| f.row_height(font));
        let label_block_h = row_h(&meta_font) + theme::FIELD_LABEL_GAP;
        let field_block_h = label_block_h + theme::FIELD_HEIGHT;
        let button_h = theme::BUTTON_HEIGHT.max(row_h(&button_font) + 2.0 * theme::BUTTON_PAD_Y);
        let footer_h = row_h(&meta_font);
        let content_without_error_h = row_h(&title_font)
            + theme::LOGIN_TITLE_GAP
            + row_h(&body_font)
            + theme::LOGIN_SUBTITLE_GAP
            + label_block_h
            + theme::FIELD_HEIGHT
            + theme::LOGIN_FIELD_GAP
            + field_block_h
            + theme::LOGIN_FIELD_GAP
            + field_block_h
            + theme::LOGIN_FIELD_GAP
            + field_block_h
            + theme::LOGIN_BUTTON_TOP_GAP
            + button_h
            + theme::LOGIN_FOOTER_GAP
            + footer_h;
        let top_space = ((page.height() - content_without_error_h) * theme::LOGIN_TOP_RATIO)
            .max(theme::LOGIN_TOP_MIN);

        egui::ScrollArea::vertical()
            .id_salt("login_scroll")
            .auto_shrink([false, false])
            .scroll_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    ui.add_space(top_space);
                    ui.allocate_ui_with_layout(
                        Vec2::new(col_w, 0.0),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            ui.set_width(col_w);

                            paint_text_line(
                                ui,
                                "StreamFast",
                                title_font.clone(),
                                theme::TEXT_PRIMARY,
                            );
                            ui.add_space(theme::LOGIN_TITLE_GAP);
                            paint_text_line(
                                ui,
                                "Accedi alla tua istanza AIOStreams",
                                body_font.clone(),
                                theme::TEXT_MUTED,
                            );
                            ui.add_space(theme::LOGIN_SUBTITLE_GAP);

                            field_label(ui, "Istanza rapida");
                            let options: Vec<&str> =
                                PUBLIC_INSTANCES.iter().map(|(label, _)| *label).collect();
                            let current_label = PUBLIC_INSTANCES
                                .get(self.selected_instance_idx)
                                .map(|(label, _)| *label)
                                .unwrap_or("Personalizzato...");
                            let picked = select(
                                ui,
                                "instance_preset",
                                current_label,
                                &options,
                                Some(self.selected_instance_idx),
                                col_w,
                            )
                            .picked;
                            if let Some(idx) = picked {
                                self.selected_instance_idx = idx;
                                let url = PUBLIC_INSTANCES
                                    .get(idx)
                                    .map(|(_, url)| *url)
                                    .unwrap_or("");
                                if !url.is_empty() {
                                    self.base_url = url.to_string();
                                }
                            }
                            ui.add_space(theme::LOGIN_FIELD_GAP);

                            let url_resp = text_field(
                                ui,
                                TextField {
                                    id_salt: "login_url",
                                    label: "URL Istanza",
                                    hint: "https://esempio.me/jellyfin",
                                    password: false,
                                    width: col_w,
                                },
                                &mut self.base_url,
                            );
                            if url_resp.changed() {
                                self.selected_instance_idx = PUBLIC_INSTANCES
                                    .iter()
                                    .position(|(_, u)| {
                                        !u.is_empty() && *u == self.base_url.trim()
                                    })
                                    .unwrap_or(0);
                            }
                            ui.add_space(theme::LOGIN_FIELD_GAP);

                            text_field(
                                ui,
                                TextField {
                                    id_salt: "login_uuid",
                                    label: "UUID / Username",
                                    hint: "Inserisci UUID",
                                    password: false,
                                    width: col_w,
                                },
                                &mut self.uuid,
                            );
                            ui.add_space(theme::LOGIN_FIELD_GAP);

                            let pw_resp = text_field(
                                ui,
                                TextField {
                                    id_salt: "login_password",
                                    label: "Password",
                                    hint: "Inserisci password",
                                    password: true,
                                    width: col_w,
                                },
                                &mut self.password,
                            );
                            if pw_resp.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                            {
                                do_connect = true;
                            }
                            ui.add_space(theme::LOGIN_BUTTON_TOP_GAP);

                            ui.scope(|ui| {
                                ui.spacing_mut().interact_size.y = button_h;
                                ui.horizontal(|ui| {
                                    if primary_button(ui, "Connetti", None).clicked() {
                                        do_connect = true;
                                    }
                                    ui.add_space(theme::LOGIN_BUTTON_GAP);
                                    if secondary_button(ui, "Demo Mock", None).clicked() {
                                        do_mock = true;
                                    }
                                    if self.is_loading() {
                                        ui.add_space(theme::LOGIN_BUTTON_GAP);
                                        loading_line(ui, "");
                                    }
                                });
                            });

                            if let Some(err) = self.error_text.clone() {
                                ui.add_space(theme::LOGIN_ERROR_GAP);
                                let galley = ui.fonts(|f| {
                                    f.layout_job(egui::text::LayoutJob::simple(
                                        err,
                                        body_font.clone(),
                                        theme::ERROR,
                                        col_w,
                                    ))
                                });
                                let (rect, _) = ui.allocate_exact_size(
                                    Vec2::new(col_w, galley.size().y),
                                    egui::Sense::hover(),
                                );
                                if ui.is_rect_visible(rect) {
                                    ui.painter().galley(rect.min, galley, theme::ERROR);
                                }
                            }

                            ui.add_space(theme::LOGIN_FOOTER_GAP);
                            let footer = format!(
                                "StreamFast v{} — Credenziali salvate automaticamente in locale",
                                updater::CURRENT_VERSION
                            );
                            paint_text_line(ui, &footer, meta_font, theme::TEXT_MUTED);
                        },
                    );
                });
            });

        if do_connect {
            self.profile_picked = false;
            self.connect(ctx);
        }
        if do_mock {
            self.start_mock_and_connect(ctx);
        }
    }
}
