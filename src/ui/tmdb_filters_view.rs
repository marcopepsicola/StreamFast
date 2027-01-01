//! TMDB search filter controls of the settings page, Esplorazione section.

use eframe::egui::{self, Pos2, Rect, Vec2};

use crate::theme;
use crate::types::{TmdbFilters, INDIAN_LANGUAGES};
use crate::widgets::{check_box, compact_button, secondary_button, select};

use super::settings_view::{body_text, option_row};
use super::StreamFastApp;

const RATING_OPTIONS: &[(u8, &str)] = &[
    (0, "Qualsiasi"),
    (30, "3"),
    (40, "4"),
    (50, "5"),
    (55, "5,5"),
    (60, "6"),
    (65, "6,5"),
    (70, "7"),
    (75, "7,5"),
    (80, "8"),
    (85, "8,5"),
    (90, "9"),
];

const VOTES_OPTIONS: &[(u32, &str)] = &[
    (0, "Qualsiasi"),
    (5, "5"),
    (10, "10"),
    (20, "20"),
    (50, "50"),
    (100, "100"),
    (200, "200"),
    (500, "500"),
    (1000, "1000"),
    (2000, "2000"),
    (5000, "5000"),
    (10000, "10000"),
];

const POPULARITY_OPTIONS: &[(u32, &str)] = &[
    (0, "Qualsiasi"),
    (1, "1"),
    (2, "2"),
    (3, "3"),
    (5, "5"),
    (10, "10"),
    (20, "20"),
    (50, "50"),
    (100, "100"),
];

/// Language code and Italian name, sorted by name.
pub(super) const LANGUAGE_OPTIONS: &[(&str, &str)] = &[
    ("ar", "Arabo"),
    ("as", "Assamese"),
    ("bn", "Bengalese"),
    ("bg", "Bulgaro"),
    ("cn", "Cantonese"),
    ("cs", "Ceco"),
    ("zh", "Cinese"),
    ("ko", "Coreano"),
    ("hr", "Croato"),
    ("da", "Danese"),
    ("he", "Ebraico"),
    ("et", "Estone"),
    ("fi", "Finlandese"),
    ("fr", "Francese"),
    ("ja", "Giapponese"),
    ("el", "Greco"),
    ("gu", "Gujarati"),
    ("hi", "Hindi"),
    ("id", "Indonesiano"),
    ("en", "Inglese"),
    ("is", "Islandese"),
    ("it", "Italiano"),
    ("kn", "Kannada"),
    ("lv", "Lettone"),
    ("lt", "Lituano"),
    ("ml", "Malayalam"),
    ("ms", "Malese"),
    ("mr", "Marathi"),
    ("no", "Norvegese"),
    ("or", "Odia"),
    ("nl", "Olandese"),
    ("fa", "Persiano"),
    ("pl", "Polacco"),
    ("pt", "Portoghese"),
    ("pa", "Punjabi"),
    ("ro", "Rumeno"),
    ("ru", "Russo"),
    ("sr", "Serbo"),
    ("sk", "Slovacco"),
    ("sl", "Sloveno"),
    ("es", "Spagnolo"),
    ("sv", "Svedese"),
    ("tl", "Tagalog"),
    ("ta", "Tamil"),
    ("de", "Tedesco"),
    ("te", "Telugu"),
    ("th", "Thailandese"),
    ("tr", "Turco"),
    ("uk", "Ucraino"),
    ("hu", "Ungherese"),
    ("ur", "Urdu"),
    ("vi", "Vietnamita"),
];

/// Genre name and TMDB ids for films and series, sorted by name.
pub(super) const GENRE_OPTIONS: &[(&str, &[u32])] = &[
    ("Animazione", &[16]),
    ("Avventura", &[12]),
    ("Azione", &[28]),
    ("Azione e avventura (serie)", &[10759]),
    ("Commedia", &[35]),
    ("Crime", &[80]),
    ("Documentario", &[99]),
    ("Dramma", &[18]),
    ("Famiglia", &[10751]),
    ("Fantascienza", &[878]),
    ("Fantascienza e fantasy (serie)", &[10765]),
    ("Fantasy", &[14]),
    ("Film per la TV", &[10770]),
    ("Guerra", &[10752]),
    ("Guerra e politica (serie)", &[10768]),
    ("Horror", &[27]),
    ("Mistero", &[9648]),
    ("Musica", &[10402]),
    ("Notizie", &[10763]),
    ("Per bambini", &[10762]),
    ("Reality", &[10764]),
    ("Romantico", &[10749]),
    ("Soap", &[10766]),
    ("Storia", &[36]),
    ("Talk show", &[10767]),
    ("Thriller", &[53]),
    ("Western", &[37]),
];

fn rating_text(tenths: u8) -> String {
    if tenths % 10 == 0 {
        format!("{}", tenths / 10)
    } else {
        format!("{},{}", tenths / 10, tenths % 10)
    }
}

fn current_text<T: Copy + PartialEq>(options: &[(T, &str)], value: T, fallback: String) -> String {
    match options.iter().find(|(v, _)| *v == value) {
        Some((_, label)) => (*label).to_string(),
        None => fallback,
    }
}

fn numeric_select<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    label: &str,
    id_salt: &str,
    options: &[(T, &str)],
    value: T,
    fallback: String,
) -> Option<T> {
    let labels: Vec<&str> = options.iter().map(|(_, l)| *l).collect();
    let selected = options.iter().position(|(v, _)| *v == value);
    let current = current_text(options, value, fallback);
    let mut picked = None;
    option_row(
        ui,
        label,
        Vec2::new(theme::SETTINGS_CONTROL_W, theme::FIELD_HEIGHT),
        |row_ui| {
            picked = select(
                row_ui,
                id_salt,
                &current,
                &labels,
                selected,
                theme::SETTINGS_CONTROL_W,
            )
            .picked;
        },
    );
    picked.and_then(|i| options.get(i).map(|(v, _)| *v))
}

fn current_year() -> u16 {
    crate::tmdb_titles::today()
        .get(..4)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

fn year_labels(top: u16) -> Vec<String> {
    let mut labels = vec!["Qualsiasi".to_string()];
    if top >= 1900 {
        for year in (1900..=top).rev() {
            labels.push(year.to_string());
        }
    }
    labels
}

fn year_select(
    ui: &mut egui::Ui,
    label: &str,
    id_salt: &str,
    labels: &[String],
    top: u16,
    year: Option<u16>,
) -> Option<Option<u16>> {
    let current = match year {
        Some(y) => y.to_string(),
        None => "Qualsiasi".to_string(),
    };
    let selected = match year {
        None => Some(0),
        Some(y) if (1900..=top).contains(&y) => Some(1 + (top - y) as usize),
        _ => None,
    };
    let options: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
    let mut picked = None;
    option_row(
        ui,
        label,
        Vec2::new(theme::SETTINGS_CONTROL_W, theme::FIELD_HEIGHT),
        |row_ui| {
            picked = select(
                row_ui,
                id_salt,
                &current,
                &options,
                selected,
                theme::SETTINGS_CONTROL_W,
            )
            .picked;
        },
    );
    picked.map(|i| {
        if i == 0 {
            None
        } else {
            Some(top - (i - 1) as u16)
        }
    })
}

pub(super) fn compact_width(ui: &egui::Ui, label: &str) -> f32 {
    let font = egui::FontId::new(theme::FONT_META, theme::semi_family(ui.ctx()));
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, theme::TEXT_PRIMARY);
    galley.size().x + 2.0 * theme::COMPACT_BUTTON_PAD_X
}

/// Lays out `count` cells in 3 columns when the available width is at least 600, otherwise 2,
/// filled column by column; each cell is clipped to its column and `MIN_HIT` high.
pub(super) fn grid_cells(
    ui: &mut egui::Ui,
    salt: &'static str,
    count: usize,
    mut add: impl FnMut(&mut egui::Ui, usize),
) {
    let total_w = ui.available_width().max(0.0);
    let cols = if total_w >= 600.0 { 3 } else { 2 };
    let rows = count.div_ceil(cols);
    let cell_w = total_w / cols as f32;
    let (area, _) = ui.allocate_exact_size(
        Vec2::new(total_w, rows as f32 * theme::MIN_HIT),
        egui::Sense::hover(),
    );
    for i in 0..count {
        let col = i / rows;
        let row = i % rows;
        let cell = Rect::from_min_size(
            Pos2::new(
                area.left() + col as f32 * cell_w,
                area.top() + row as f32 * theme::MIN_HIT,
            ),
            Vec2::new(cell_w, theme::MIN_HIT),
        );
        let mut cell_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt((salt, i))
                .max_rect(cell)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        cell_ui.set_clip_rect(cell.intersect(ui.clip_rect()));
        cell_ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        add(&mut cell_ui, i);
    }
}

impl StreamFastApp {
    /// Draws the TMDB filters of the Esplorazione section; returns true when a value changed.
    pub(super) fn render_tmdb_filters(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;

        if let Some(value) = numeric_select(
            ui,
            "Voto medio minimo",
            "tmdb_min_rating",
            RATING_OPTIONS,
            self.tmdb_filters.min_rating_tenths,
            rating_text(self.tmdb_filters.min_rating_tenths),
        ) {
            if self.tmdb_filters.min_rating_tenths != value {
                self.tmdb_filters.min_rating_tenths = value;
                changed = true;
            }
        }

        if let Some(value) = numeric_select(
            ui,
            "Numero minimo di voti",
            "tmdb_min_votes",
            VOTES_OPTIONS,
            self.tmdb_filters.min_votes,
            self.tmdb_filters.min_votes.to_string(),
        ) {
            if self.tmdb_filters.min_votes != value {
                self.tmdb_filters.min_votes = value;
                changed = true;
            }
        }

        if let Some(value) = numeric_select(
            ui,
            "Popolarità minima su TMDB",
            "tmdb_min_popularity",
            POPULARITY_OPTIONS,
            self.tmdb_filters.min_popularity,
            self.tmdb_filters.min_popularity.to_string(),
        ) {
            if self.tmdb_filters.min_popularity != value {
                self.tmdb_filters.min_popularity = value;
                changed = true;
            }
        }

        body_text(
            ui,
            "Tra voti e popolarità basta raggiungere un minimo: per contare solo i voti, metti la popolarità su Qualsiasi.",
            theme::TEXT_MUTED,
        );

        let top = current_year().saturating_add(1);
        let years = year_labels(top);
        if let Some(value) = year_select(
            ui,
            "Uscito dal",
            "tmdb_year_from",
            &years,
            top,
            self.tmdb_filters.year_from,
        ) {
            if self.tmdb_filters.year_from != value {
                self.tmdb_filters.year_from = value;
                if let (Some(from), Some(to)) =
                    (self.tmdb_filters.year_from, self.tmdb_filters.year_to)
                {
                    if from > to {
                        self.tmdb_filters.year_to = Some(from);
                    }
                }
                changed = true;
            }
        }
        if let Some(value) = year_select(
            ui,
            "Uscito fino al",
            "tmdb_year_to",
            &years,
            top,
            self.tmdb_filters.year_to,
        ) {
            if self.tmdb_filters.year_to != value {
                self.tmdb_filters.year_to = value;
                if let (Some(from), Some(to)) =
                    (self.tmdb_filters.year_from, self.tmdb_filters.year_to)
                {
                    if from > to {
                        self.tmdb_filters.year_from = Some(to);
                    }
                }
                changed = true;
            }
        }

        let languages = self.tmdb_filters.excluded_languages.len();
        let language_button = if self.tmdb_languages_open {
            "Chiudi"
        } else {
            "Scegli"
        };
        let language_button_w = compact_width(ui, language_button);
        let mut toggle_languages = false;
        option_row(
            ui,
            &format!("Lingue originali escluse: {languages}"),
            Vec2::new(language_button_w, theme::MIN_HIT),
            |row_ui| {
                if compact_button(row_ui, language_button).clicked() {
                    toggle_languages = true;
                }
            },
        );
        if toggle_languages {
            self.tmdb_languages_open = !self.tmdb_languages_open;
        }
        if self.tmdb_languages_open {
            let old_gap = ui.spacing().item_spacing.y;
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut all_indian = INDIAN_LANGUAGES
                .iter()
                .all(|code| self.tmdb_filters.excluded_languages.contains(*code));
            if check_box(ui, &mut all_indian, "Tutte le lingue indiane").changed() {
                for code in INDIAN_LANGUAGES {
                    if all_indian {
                        self.tmdb_filters
                            .excluded_languages
                            .insert((*code).to_string());
                    } else {
                        self.tmdb_filters.excluded_languages.remove(*code);
                    }
                }
                changed = true;
            }
            let mut lang_changed = false;
            grid_cells(ui, "tmdb_language_cell", LANGUAGE_OPTIONS.len(), |cell_ui, i| {
                let (code, name) = LANGUAGE_OPTIONS[i];
                let mut checked = self.tmdb_filters.excluded_languages.contains(code);
                if check_box(cell_ui, &mut checked, name).changed() {
                    if checked {
                        self.tmdb_filters
                            .excluded_languages
                            .insert(code.to_string());
                    } else {
                        self.tmdb_filters.excluded_languages.remove(code);
                    }
                    lang_changed = true;
                }
            });
            changed |= lang_changed;
            ui.spacing_mut().item_spacing.y = old_gap;
        }

        let genres = GENRE_OPTIONS
            .iter()
            .filter(|(_, ids)| {
                ids.iter()
                    .all(|id| self.tmdb_filters.excluded_genres.contains(id))
            })
            .count();
        let genre_button = if self.tmdb_genres_open {
            "Chiudi"
        } else {
            "Scegli"
        };
        let genre_button_w = compact_width(ui, genre_button);
        let mut toggle_genres = false;
        option_row(
            ui,
            &format!("Generi esclusi: {genres}"),
            Vec2::new(genre_button_w, theme::MIN_HIT),
            |row_ui| {
                if compact_button(row_ui, genre_button).clicked() {
                    toggle_genres = true;
                }
            },
        );
        if toggle_genres {
            self.tmdb_genres_open = !self.tmdb_genres_open;
        }
        if self.tmdb_genres_open {
            let old_gap = ui.spacing().item_spacing.y;
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut genre_changed = false;
            grid_cells(ui, "tmdb_genre_cell", GENRE_OPTIONS.len(), |cell_ui, i| {
                let (name, ids) = GENRE_OPTIONS[i];
                let mut checked = ids
                    .iter()
                    .all(|id| self.tmdb_filters.excluded_genres.contains(id));
                if check_box(cell_ui, &mut checked, name).changed() {
                    if checked {
                        for id in ids {
                            self.tmdb_filters.excluded_genres.insert(*id);
                        }
                    } else {
                        for id in ids {
                            self.tmdb_filters.excluded_genres.remove(id);
                        }
                    }
                    genre_changed = true;
                }
            });
            changed |= genre_changed;
            ui.spacing_mut().item_spacing.y = old_gap;
        }

        changed |= check_box(
            ui,
            &mut self.tmdb_filters.unreleased,
            "Nascondi i titoli non ancora usciti",
        )
        .changed();
        changed |= check_box(
            ui,
            &mut self.tmdb_filters.never_in_italy,
            "Nascondi i film mai usciti in Italia",
        )
        .changed();

        if secondary_button(ui, "Ripristina i valori di partenza", None).clicked() {
            let defaults = TmdbFilters::default();
            if self.tmdb_filters != defaults {
                self.tmdb_filters = defaults;
                changed = true;
            }
        }

        changed
    }
}
