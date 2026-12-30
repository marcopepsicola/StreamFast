use eframe::egui::{self, FontId};

use crate::theme::*;

/// Section title using the section font size and semi-bold weight.
pub fn section_header(ui: &mut egui::Ui, title: &str) {
    let font = FontId::new(FONT_SECTION, semi_family(ui.ctx()));
    ui.label(egui::RichText::new(title).font(font).color(TEXT_PRIMARY));
}
