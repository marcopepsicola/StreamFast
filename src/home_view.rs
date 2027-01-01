//! Draws the Home's parts and returns what was clicked; state and network requests stay in
//! `ui.rs`.

use std::collections::HashMap;
use std::time::Instant;

use eframe::egui::scroll_area::ScrollBarVisibility;
use eframe::egui::{self, Align, Layout, Pos2, Rect, Vec2};

use crate::poster_labels::PosterLabels;
use crate::posters::{ImageKind, ImageShelf, Priority};
use crate::theme;
use crate::title_logo::{self, TitleLogoWaits, TitleLook, BANNER_LOGO_MAX};
use crate::types::CatalogItem;
use crate::ui::{is_series, near_rect, near_rect_for, show_item_menu, NEAR_AHEAD_VIEW};
use crate::widgets::{
    continue_card_height, continue_card_missing, continue_card_texture, hero, hero_facts,
    hero_name, hero_overview, loading_card, loading_line, missing_image_card,
    missing_image_card_on_window, poster_card_texture, poster_label, primary_button, rank_number,
    rank_width, row_edges, row_header, secondary_button, HeroPicture, Icon, RowEdges, RowHeader,
    RowStep,
};

/// Least sideways reach of a row's near rectangle, at least one arrow step.
pub(crate) const NEAR_CARDS_W: f32 = 680.0;

/// Height of one catalog row: header, title gap and poster for a window of `screen` points.
pub(crate) fn catalog_row_h(screen: Vec2) -> f32 {
    theme::MIN_HIT + theme::ROW_TITLE_GAP + theme::poster_size(screen).y
}

/// One arrow step of a row: 0.8 of the view width.
fn row_step(view_width: f32) -> f32 {
    0.8 * view_width
}

/// Page title: `FONT_HERO_TITLE_LONG` in `bold_family`, `TEXT_PRIMARY`, left edge at `pad`,
/// wrapping inside `pad` at the right edge as well.
pub(crate) fn page_title(ui: &mut egui::Ui, title: &str, pad: f32) {
    egui::Frame::none()
        .inner_margin(egui::Margin::symmetric(pad, 0.0))
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(title)
                        .size(theme::FONT_HERO_TITLE_LONG)
                        .family(theme::bold_family(ui.ctx()))
                        .color(theme::TEXT_PRIMARY),
                )
                .wrap(),
            );
        });
}

/// Kind of a page message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PageMessage {
    Loading,
    Error,
    Empty,
}

fn message_font() -> egui::FontId {
    egui::FontId::new(theme::FONT_BODY, egui::FontFamily::Proportional)
}

fn message_line_height(ui: &egui::Ui, kind: PageMessage, text: &str, width: f32) -> f32 {
    match kind {
        PageMessage::Loading => {
            let text_w = (width - theme::SPINNER - theme::SPINNER_GAP).max(0.0);
            let galley = ui.fonts(|f| {
                f.layout_job(egui::text::LayoutJob::simple(
                    text.to_owned(),
                    message_font(),
                    theme::TEXT_MUTED,
                    text_w,
                ))
            });
            theme::SPINNER.max(galley.size().y)
        }
        PageMessage::Error | PageMessage::Empty => {
            let color = match kind {
                PageMessage::Error => theme::ERROR,
                PageMessage::Empty => theme::TEXT_MUTED,
                PageMessage::Loading => unreachable!(),
            };
            let galley = ui.fonts(|f| {
                f.layout_job(egui::text::LayoutJob::simple(
                    text.to_owned(),
                    message_font(),
                    color,
                    width,
                ))
            });
            galley.size().y
        }
    }
}

/// Page message (loading, error or empty): left edge at `pad`, wrapping before `pad` on the
/// right, never centred. Its slot is at least `PAGE_MESSAGE_H` high, the same for the three
/// kinds when the text fits one line, with the contents vertically centred in it.
pub(crate) fn page_message(ui: &mut egui::Ui, kind: PageMessage, text: &str, pad: f32) {
    egui::Frame::none()
        .inner_margin(egui::Margin::symmetric(pad, 0.0))
        .show(ui, |ui| {
            let width = ui.available_width().max(0.0);
            let line_h = message_line_height(ui, kind, text, width);
            let slot_h = theme::PAGE_MESSAGE_H.max(line_h);
            let (slot, _) =
                ui.allocate_exact_size(Vec2::new(width, slot_h), egui::Sense::hover());
            let content = Rect::from_min_size(
                Pos2::new(slot.left(), slot.center().y - line_h * 0.5),
                Vec2::new(width, line_h),
            );
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(content)
                    .layout(Layout::top_down(Align::Min)),
            );
            match kind {
                PageMessage::Loading => {
                    loading_line(&mut child, text);
                }
                PageMessage::Error => {
                    child.add(
                        egui::Label::new(
                            egui::RichText::new(text)
                                .size(theme::FONT_BODY)
                                .color(theme::ERROR),
                        )
                        .wrap(),
                    );
                }
                PageMessage::Empty => {
                    child.add(
                        egui::Label::new(
                            egui::RichText::new(text)
                                .size(theme::FONT_BODY)
                                .color(theme::TEXT_MUTED),
                        )
                        .wrap(),
                    );
                }
            }
        });
}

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

fn finite_view_width(ui: &egui::Ui) -> f32 {
    let width = ui.available_width();
    if width.is_finite() {
        width.max(0.0)
    } else {
        0.0
    }
}

/// Draws a row header with its arrows at the page padding; returns the header result.
fn draw_row_header(
    ui: &mut egui::Ui,
    row_id: &str,
    title: &str,
    opens: bool,
    edges: RowEdges,
    view_width: f32,
    pad: f32,
) -> RowHeader {
    let (_, slot) = ui.allocate_space(Vec2::new(view_width, theme::MIN_HIT));
    let header_rect = Rect::from_min_size(
        Pos2::new(slot.left() + pad, slot.top()),
        Vec2::new((view_width - 2.0 * pad).max(0.0), theme::MIN_HIT),
    );
    let mut header_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(("home_row_header", row_id))
            .max_rect(header_rect)
            .layout(Layout::top_down(Align::Min)),
    );
    header_ui.spacing_mut().item_spacing = Vec2::ZERO;
    row_header(&mut header_ui, title, opens, edges)
}

/// One horizontal Home row: title header with arrows, then the cards in a hidden horizontal scroll.
/// Returns whether the row title was clicked. `add_cards` receives the near rectangle.
pub(crate) fn home_row(
    ui: &mut egui::Ui,
    row_id: &str,
    title: &str,
    opens: bool,
    content_w: f32,
    offsets: &mut HashMap<String, f32>,
    add_cards: impl FnOnce(&mut egui::Ui, Rect),
) -> bool {
    let ctx = ui.ctx().clone();
    let view_width = finite_view_width(ui);
    let max_offset = {
        let m = (content_w - view_width).max(0.0);
        if m.is_finite() {
            m
        } else {
            0.0
        }
    };
    let clamp = |v: f32| if v.is_finite() { v.clamp(0.0, max_offset) } else { 0.0 };
    let current = clamp(offsets.get(row_id).copied().unwrap_or(0.0));
    let content_w_eff = view_width + max_offset;
    let edges = row_edges(current, content_w_eff, view_width);
    let pad = theme::page_padding(view_width);

    let header = draw_row_header(ui, row_id, title, opens, edges, view_width, pad);

    let anim_id = egui::Id::new(("home_row_anim", row_id));
    let mut anim_target: Option<f32> = ctx
        .data(|d| d.get_temp::<Option<f32>>(anim_id))
        .flatten()
        .map(clamp);
    if let Some(step) = header.step {
        let base = anim_target.unwrap_or(current);
        let target = match step {
            RowStep::Back => base - row_step(view_width),
            RowStep::Forward => base + row_step(view_width),
        };
        let target = clamp(target);
        let _ = ctx.animate_value_with_time(anim_id, current, 0.0);
        ctx.data_mut(|d| d.insert_temp(anim_id, Some(target)));
        anim_target = Some(target);
    }

    ui.add_space(theme::ROW_TITLE_GAP);

    let clip = ui.clip_rect();
    let near = near_rect_for(
        clip,
        NEAR_CARDS_W.max(row_step(view_width)),
        NEAR_AHEAD_VIEW,
    );

    let mut scroll = egui::ScrollArea::horizontal()
        .id_salt(format!("row_{row_id}"))
        .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
        .auto_shrink([false, true]);
    if let Some(target) = anim_target {
        let value = clamp(ctx.animate_value_with_time(anim_id, target, 0.2));
        if (value - target).abs() <= 0.01 {
            ctx.data_mut(|d| d.insert_temp(anim_id, None::<f32>));
            scroll = scroll.horizontal_scroll_offset(target);
        } else {
            scroll = scroll.horizontal_scroll_offset(value);
        }
    } else {
        scroll = scroll.horizontal_scroll_offset(current);
    }

    let out = scroll.show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.add_space(pad);
            add_cards(ui, near);
            ui.add_space(pad);
        });
    });
    offsets.insert(row_id.to_string(), clamp(out.state.offset.x));
    header.title_clicked
}

/// Draws one poster card at the cursor, or only takes its room when far from `near`.
/// Returns whether the card was clicked. `on_window` picks the missing-picture card for a
/// `SURFACE` window instead of the page's `SURFACE` card.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_poster_card(
    ui: &mut egui::Ui,
    item: &CatalogItem,
    images: &mut ImageShelf,
    labels: &mut PosterLabels,
    view_priority: Priority,
    near: Rect,
    size: Vec2,
    on_window: bool,
) -> bool {
    let rect = Rect::from_min_size(ui.cursor().min, size);
    if !rect.intersects(near) {
        ui.allocate_space(size);
        return false;
    }
    let clip = ui.clip_rect();
    let priority = if rect.intersects(clip) {
        view_priority
    } else if rect.max.x > clip.min.x && rect.min.x < clip.max.x {
        Priority::Near
    } else {
        Priority::Side
    };
    images.want(
        ImageKind::Poster,
        &item.id,
        item.poster.as_slice(),
        priority,
    );
    let resp = match images.get(ImageKind::Poster, &item.id) {
        Some(tex) => poster_card_texture(ui, size, tex, &item.name),
        None if on_window => missing_image_card_on_window(ui, size, &item.name),
        None => missing_image_card(ui, size, &item.name),
    };
    if rect.intersects(clip) {
        if let Some((icon, text)) = labels.label_for(item) {
            poster_label(ui, resp.rect, icon, text);
        }
    }
    show_item_menu(&resp, item, false);
    resp.clicked()
}

/// Placeholder row: the same header without arrows or clicks and loading cards at the arrived
/// row's card positions. Leaves `offsets` untouched.
fn draw_placeholder_row(
    ui: &mut egui::Ui,
    row_id: &str,
    title: &str,
    show_top10: bool,
    view_width: f32,
    pad: f32,
) -> Option<String> {
    let edges = RowEdges {
        at_start: true,
        at_end: true,
    };
    let _ = draw_row_header(ui, row_id, title, false, edges, view_width, pad);
    ui.add_space(theme::ROW_TITLE_GAP);
    let poster = theme::poster_size(ui.ctx().screen_rect().size());
    let parent_clip = ui.clip_rect();
    let near = near_rect_for(
        parent_clip,
        NEAR_CARDS_W.max(row_step(view_width)),
        NEAR_AHEAD_VIEW,
    );
    let strip_rect =
        Rect::from_min_size(ui.cursor().min, Vec2::new(view_width, poster.y));
    if !strip_rect.intersects(near) {
        let _ = ui.allocate_space(Vec2::new(view_width, poster.y));
        return None;
    }
    let (_, strip) = ui.allocate_space(Vec2::new(view_width, poster.y));
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(("catalog_row_placeholder", row_id))
            .max_rect(strip)
            .layout(Layout::left_to_right(Align::Min)),
    );
    child.set_clip_rect(strip.intersect(parent_clip));
    child.spacing_mut().item_spacing = Vec2::ZERO;
    child.add_space(pad);
    let card_size = poster;
    let mut index = 0usize;
    loop {
        if show_top10 {
            child.add_space(rank_width(index + 1, poster.y));
        }
        if child.cursor().min.x >= strip.right() {
            break;
        }
        loading_card(&mut child, card_size);
        index += 1;
        child.add_space(theme::POSTER_GAP_DESKTOP);
    }
    None
}

/// Draws one catalog row: arrived cards or a placeholder. Returns the clicked item id.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_catalog_row(
    ui: &mut egui::Ui,
    row_id: &str,
    title: &str,
    items: Option<&[CatalogItem]>,
    images: &mut ImageShelf,
    labels: &mut PosterLabels,
    offsets: &mut HashMap<String, f32>,
    show_top10: bool,
    open_catalog: &mut bool,
) -> Option<String> {
    let view_width = finite_view_width(ui);
    let pad = theme::page_padding(view_width);
    let Some(items) = items else {
        return draw_placeholder_row(ui, row_id, title, show_top10, view_width, pad);
    };
    let poster = theme::poster_size(ui.ctx().screen_rect().size());
    let shown = if show_top10 {
        &items[..items.len().min(10)]
    } else {
        items
    };
    let count = shown.len();
    let gaps = count.saturating_sub(1) as f32;
    let ranks_w: f32 = if show_top10 {
        (1..=count).map(|rank| rank_width(rank, poster.y)).sum()
    } else {
        0.0
    };
    let content_w =
        2.0 * pad + count as f32 * poster.x + gaps * theme::POSTER_GAP_DESKTOP + ranks_w;
    let mut clicked = None;
    let title_clicked = home_row(ui, row_id, title, true, content_w, offsets, |ui, near| {
        let cards_w = (content_w - 2.0 * pad).max(0.0);
        let strip =
            Rect::from_min_size(ui.cursor().min, Vec2::new(cards_w, poster.y));
        if !strip.intersects(near) {
            let _ = ui.allocate_space(Vec2::new(cards_w, poster.y));
            return;
        }
        let card_size = poster;
        let mut first = true;
        for (index, item) in shown.iter().enumerate() {
            if !first {
                ui.add_space(theme::POSTER_GAP_DESKTOP);
            }
            first = false;
            if show_top10 && rank_number(ui, index + 1, poster.y).clicked() {
                clicked = Some(item.id.clone());
            }
            if draw_poster_card(ui, item, images, labels, Priority::Visible, near, card_size, false) {
                clicked = Some(item.id.clone());
            }
        }
    });
    if title_clicked {
        *open_catalog = true;
    }
    clicked
}

/// Poster grid with `pad` at both sides; returns the clicked item id. `on_window` picks the
/// missing-picture card for a `SURFACE` window instead of the page's `SURFACE` card.
pub(crate) fn draw_poster_grid(
    ui: &mut egui::Ui,
    items: &[CatalogItem],
    images: &mut ImageShelf,
    labels: &mut PosterLabels,
    pad: f32,
    on_window: bool,
) -> Option<String> {
    let mut clicked = None;
    let gap = theme::POSTER_GAP_DESKTOP;
    let base = theme::poster_size(ui.ctx().screen_rect().size());
    let avail = (ui.available_width() - pad * 2.0).max(240.0);
    let cols = ((avail + gap) / (base.x + gap)).floor().max(2.0) as usize;
    let card_w = ((avail - gap * (cols.saturating_sub(1) as f32)) / cols as f32)
        .floor()
        .max(140.0);
    let poster_h = (card_w * base.y / base.x).round();
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let total = items.len().div_ceil(cols);
        if total == 0 {
            return;
        }
        let pitch = poster_h + gap;
        let near = near_rect_for(ui.clip_rect(), NEAR_CARDS_W, NEAR_AHEAD_VIEW);
        let start = ui.cursor().min;
        let line_rect = |index: usize| {
            let len = (items.len() - index * cols).min(cols);
            let line_w =
                pad + len as f32 * card_w + gap * (len.saturating_sub(1) as f32);
            Rect::from_min_size(
                Pos2::new(start.x, start.y + index as f32 * pitch),
                Vec2::new(line_w, poster_h),
            )
        };
        let Some(first) = (0..total).find(|&i| line_rect(i).intersects(near)) else {
            ui.add_space(total as f32 * pitch);
            return;
        };
        let last = (first..total)
            .rev()
            .find(|&i| line_rect(i).intersects(near))
            .unwrap_or(first);
        ui.add_space(first as f32 * pitch);
        // Each line's child Ui takes its auto id from the parent's running counter, so skip
        // the lines above the near rectangle: every line gets the same counter at its index
        // and its cards keep their ids when scrolling adds or drops lines above them.
        ui.skip_ahead_auto_ids(first);
        for index in first..=last {
            let chunk = &items[index * cols..((index + 1) * cols).min(items.len())];
            ui.push_id(("poster_grid_line", index), |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space(pad);
                    for (i, item) in chunk.iter().enumerate() {
                        if i > 0 {
                            ui.add_space(gap);
                        }
                        if draw_poster_card(
                            ui,
                            item,
                            images,
                            labels,
                            Priority::Visible,
                            near,
                            Vec2::new(card_w, poster_h),
                            on_window,
                        ) {
                            clicked = Some(item.id.clone());
                        }
                    }
                });
            });
            ui.add_space(gap);
        }
        let below = total - 1 - last;
        if below > 0 {
            ui.add_space(below as f32 * pitch);
        }
    });
    clicked
}

/// Name and second line of a Continue Watching card; `item.name` is never changed.
pub(crate) fn continue_texts(item: &CatalogItem) -> (String, String) {
    let name = item.name.as_str();
    let mut title = name.to_string();
    let part: String;
    match item.episode_of.as_ref() {
        Some(ep) => match (ep.season, ep.number) {
            (Some(season), Some(number)) => {
                part = format!("S{season} E{number}");
                let suffix = format!(" · S{season}E{number}");
                if let Some(head) = name.strip_suffix(&suffix) {
                    title = head.to_string();
                }
            }
            (None, Some(number)) => {
                part = format!("E{number}");
                let suffix = format!(" · E{number}");
                if let Some(head) = name.strip_suffix(&suffix) {
                    title = head.to_string();
                }
            }
            (_, None) => match name.rsplit_once(" · ") {
                Some((head, tail)) => {
                    title = head.to_string();
                    part = tail.to_string();
                }
                None => {
                    title = name.to_string();
                    part = "Serie".to_string();
                }
            },
        },
        None => {
            title = name.to_string();
            part = if is_series(&item.media_type) {
                "Serie".to_string()
            } else {
                "Film".to_string()
            };
        }
    }
    if title.is_empty() {
        title = name.to_string();
    }
    let second = match minutes_left(item) {
        Some(minutes) => format!("{part}   {}", remaining_text(minutes)),
        None => part,
    };
    (title, second)
}

fn minutes_left(item: &CatalogItem) -> Option<u32> {
    let position = item.resume_position_secs?;
    let percent = item.progress_percent?;
    if !position.is_finite() || !percent.is_finite() {
        return None;
    }
    if !(position > 0.0) || !(percent > 0.0 && percent < 100.0) {
        return None;
    }
    let percent = percent as f64;
    let secs = position * (100.0 - percent) / percent;
    if !secs.is_finite() || secs > 24.0 * 3600.0 {
        return None;
    }
    let minutes = (secs / 60.0).round().max(1.0);
    if !minutes.is_finite() || minutes > 24.0 * 60.0 {
        return None;
    }
    Some(minutes as u32)
}

fn remaining_text(minutes: u32) -> String {
    let hours = minutes / 60;
    let mins = minutes % 60;
    if hours == 0 {
        if minutes == 1 {
            "1 min rimasto".to_string()
        } else {
            format!("{minutes} min rimasti")
        }
    } else if mins == 0 {
        if hours == 1 {
            "1 h rimasta".to_string()
        } else {
            format!("{hours} h rimasti")
        }
    } else {
        format!("{hours} h {mins:02} min rimasti")
    }
}

/// Draws the approved "Continua a guardare" row and returns the clicked item id.
pub(crate) fn draw_continue_row(
    ui: &mut egui::Ui,
    items: &[CatalogItem],
    images: &mut ImageShelf,
    offsets: &mut HashMap<String, f32>,
) -> Option<String> {
    let view_width = finite_view_width(ui);
    let pad = theme::page_padding(view_width);
    let gaps = items.len().saturating_sub(1) as f32;
    let content_w =
        2.0 * pad + items.len() as f32 * theme::LANDSCAPE_W + gaps * theme::CW_GAP;
    let mut clicked = None;
    let _ = home_row(
        ui,
        "resume_row",
        "Continua a guardare",
        false,
        content_w,
        offsets,
        |ui, near| {
            let mut first = true;
            for item in items {
                if !first {
                    ui.add_space(theme::CW_GAP);
                }
                first = false;
                let size = Vec2::new(
                    theme::LANDSCAPE_W,
                    continue_card_height(ui, theme::LANDSCAPE_W),
                );
                let rect = Rect::from_min_size(ui.cursor().min, size);
                if !rect.intersects(near) {
                    ui.allocate_space(size);
                    continue;
                }
                let priority = if rect.intersects(ui.clip_rect()) {
                    Priority::Visible
                } else {
                    Priority::Near
                };
                images.want(
                    ImageKind::Landscape,
                    &item.id,
                    item.landscape.as_slice(),
                    priority,
                );
                if priority != Priority::Near {
                    images.note_missing(
                        ImageKind::Landscape,
                        &item.id,
                        item.landscape.as_slice(),
                    );
                }
                let progress = item
                    .progress_percent
                    .and_then(|p| p.is_finite().then_some(p / 100.0));
                let (title, subtitle) = continue_texts(item);
                let resp = match images.get(ImageKind::Landscape, &item.id) {
                    Some(tex) => continue_card_texture(
                        ui,
                        theme::LANDSCAPE_W,
                        tex,
                        0.3,
                        &title,
                        &subtitle,
                        progress,
                    ),
                    None => continue_card_missing(
                        ui,
                        theme::LANDSCAPE_W,
                        &title,
                        &subtitle,
                        progress,
                    ),
                };
                if resp.clicked() {
                    clicked = Some(item.id.clone());
                }
                show_item_menu(&resp, item, true);
            }
        },
    );
    clicked
}
