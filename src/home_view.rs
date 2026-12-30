//! Draws the Home's parts and returns what was clicked; state and network requests stay in
//! `ui.rs`.

use std::time::Instant;

use eframe::egui::{self, Align, Layout, Rect, Vec2};

use crate::posters::{ImageKind, ImageShelf, Priority};
use crate::theme;
use crate::title_logo::{self, TitleLogoWaits, TitleLook, BANNER_LOGO_MAX};
use crate::types::CatalogItem;
use crate::ui::{is_series, near_rect};
use crate::widgets::{
    hero, hero_facts, hero_name, hero_overview, primary_button, secondary_button, HeroPicture,
    Icon,
};

/// What the banner's buttons ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BannerClick {
    Play,
    Info,
}

/// Replaces every run of whitespace in `text` with one space.
fn single_spaced(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Draws the Home banner for `item` and returns the clicked button, if any.
pub(crate) fn draw_banner(
    ui: &mut egui::Ui,
    item: &CatalogItem,
    images: &mut ImageShelf,
    logos: &mut TitleLogoWaits,
) -> Option<BannerClick> {
    let pad = theme::page_padding(ui.available_width());
    let hero_h = theme::hero_height(ui.ctx().screen_rect().height());
    let rect = Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), hero_h));

    let priority = if rect.intersects(ui.clip_rect()) {
        Some(Priority::Featured)
    } else if rect.intersects(near_rect(ui)) {
        Some(Priority::Near)
    } else {
        None
    };
    if let Some(priority) = priority {
        images.want(
            ImageKind::Backdrop,
            &item.id,
            item.backdrop.as_slice(),
            priority,
        );
        images.want(
            ImageKind::Logo,
            &item.id,
            item.logo.as_slice(),
            priority,
        );
        if images.get(ImageKind::Backdrop, &item.id).is_none() {
            images.want(
                ImageKind::Poster,
                &item.id,
                item.poster.as_slice(),
                priority,
            );
        }
        if priority != Priority::Near {
            images.note_missing(
                ImageKind::Backdrop,
                &item.id,
                item.backdrop.as_slice(),
            );
            images.note_missing(
                ImageKind::Logo,
                &item.id,
                item.logo.as_slice(),
            );
        }
    }

    let loaded_backdrop = if priority.is_some() {
        images.get(ImageKind::Backdrop, &item.id).cloned()
    } else {
        None
    };
    let loaded_poster = if loaded_backdrop.is_none() && priority.is_some() {
        images.get(ImageKind::Poster, &item.id).cloned()
    } else {
        None
    };
    let picture = if let Some(tex) = loaded_backdrop.as_ref() {
        HeroPicture::Cover(tex)
    } else if let Some(tex) = loaded_poster.as_ref() {
        HeroPicture::Poster(tex)
    } else {
        HeroPicture::None
    };

    let (title_look, title_logo) = if priority.is_some() {
        let logo_tex = images.get(ImageKind::Logo, &item.id).cloned();
        let logo_cannot = images.cannot_come(
            ImageKind::Logo,
            &item.id,
            item.logo.as_slice(),
        );
        let look = logos.look(
            &item.id,
            !logo_cannot,
            logo_tex.is_some(),
            logo_cannot,
            Instant::now(),
        );
        (look, logo_tex)
    } else {
        (TitleLook::Name, None)
    };

    let mut facts: Vec<String> = vec![if is_series(&item.media_type) {
        "Serie"
    } else {
        "Film"
    }
    .to_string()];
    if let Some(ref release) = item.release_info {
        if !release.trim().is_empty() {
            facts.push(release.clone());
        }
    }
    if let Some(ref rating) = item.imdb_rating {
        if !rating.trim().is_empty() {
            facts.push(format!("IMDb {rating}"));
        }
    }
    let facts: Vec<&str> = facts.iter().map(String::as_str).collect();

    let overview = item
        .description
        .as_deref()
        .map(single_spaced)
        .unwrap_or_default();
    let max_logo = Vec2::new(
        BANNER_LOGO_MAX.x,
        (0.28 * hero_h).min(BANNER_LOGO_MAX.y),
    );

    let mut clicked = None;
    hero(ui, hero_h, pad, picture, |ui| {
        let _ = ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), theme::BUTTON_HEIGHT),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                if primary_button(ui, "Riproduci", Some(Icon::Play)).clicked() {
                    clicked = Some(BannerClick::Play);
                }
                ui.add_space(10.0);
                if secondary_button(ui, "Altre info", Some(Icon::Info)).clicked() {
                    clicked = Some(BannerClick::Info);
                }
            },
        );
        ui.add_space(20.0);
        if !overview.is_empty() {
            let overview_rows = if hero_h >= 380.0 { 3 } else { 2 };
            hero_overview(ui, &overview, overview_rows);
            ui.add_space(10.0);
        }
        hero_facts(ui, &facts);
        ui.add_space(16.0);
        let name = hero_name(ui, &item.name, ui.available_width());
        title_logo::show_title(
            ui,
            name,
            &title_look,
            title_logo.as_ref(),
            &item.name,
            max_logo,
        );
    });
    clicked
}
