//! Badge language choice controls of the settings page, Badge section.

use eframe::egui::{self, Vec2};

use crate::theme;
use crate::version_badges::{language_choices, BadgeLanguages, LanguageList};
use crate::widgets::{check_box, compact_button, secondary_button};

use super::settings_view::option_row;
use super::tmdb_filters_view::{compact_width, grid_cells};

/// Label word after the list name: "tutte", "nessuna" or "<shown> di <total>".
fn choice_state(shown: usize, total: usize) -> String {
    if shown == total {
        "tutte".to_string()
    } else if shown == 0 {
        "nessuna".to_string()
    } else {
        format!("{shown} di {total}")
    }
}

/// One badge language list: the row with its state and open/close button, then the
/// Tutte/Nessuna buttons and the check box grid while open.
/// Returns true when the choice changed.
pub(super) fn badge_language_list(
    ui: &mut egui::Ui,
    list: LanguageList,
    languages: &mut BadgeLanguages,
    open: &mut bool,
) -> bool {
    let (list_salt, cell_salt) = match list {
        LanguageList::Audio => ("badge_audio_list", "badge_audio_cell"),
        LanguageList::Subtitles => ("badge_subtitles_list", "badge_subtitles_cell"),
    };
    ui.push_id(list_salt, |ui| {
        let mut changed = false;
        let choices = language_choices(list);
        let total = choices.len();
        let name = match list {
            LanguageList::Audio => "Lingue audio",
            LanguageList::Subtitles => "Lingue dei sottotitoli",
        };
        let label = format!(
            "{name}: {}",
            choice_state(languages.shown_count(list), total)
        );
        let button_label = if *open { "Chiudi" } else { "Scegli" };
        let button_w = compact_width(ui, button_label);
        let mut toggle = false;
        option_row(ui, &label, Vec2::new(button_w, theme::MIN_HIT), |row_ui| {
            if compact_button(row_ui, button_label).clicked() {
                toggle = true;
            }
        });
        if toggle {
            *open = !*open;
        }
        if *open {
            ui.horizontal(|ui| {
                if secondary_button(ui, "Tutte", None).clicked() {
                    let before = languages.hidden(list).clone();
                    languages.show_all(list);
                    if languages.hidden(list) != &before {
                        changed = true;
                    }
                }
                if secondary_button(ui, "Nessuna", None).clicked() {
                    let before = languages.hidden(list).clone();
                    languages.show_none(list);
                    if languages.hidden(list) != &before {
                        changed = true;
                    }
                }
            });
            let old_gap = ui.spacing().item_spacing.y;
            ui.spacing_mut().item_spacing.y = 0.0;
            grid_cells(ui, cell_salt, total, |cell_ui, i| {
                let (code, name) = choices[i];
                let mut shown = !languages.hidden(list).contains(code);
                if check_box(cell_ui, &mut shown, name).changed() {
                    if shown {
                        languages.hidden_mut(list).remove(code);
                    } else {
                        languages.hidden_mut(list).insert(code.to_string());
                    }
                    changed = true;
                }
            });
            ui.spacing_mut().item_spacing.y = old_gap;
        }
        changed
    })
    .inner
}
