use std::collections::HashSet;

use crate::types::CatalogItem;
use crate::ui::is_series;

/// Titles already received for the Film and Serie pages, in order of arrival.
#[derive(Default)]
pub struct PageTitles {
    films: Vec<CatalogItem>,
    film_ids: HashSet<String>,
    series: Vec<CatalogItem>,
    series_ids: HashSet<String>,
}

impl PageTitles {
    /// Appends each title to its type's list, skipping ids already there.
    pub fn add(&mut self, items: &[CatalogItem]) {
        for item in items {
            let (list, ids) = if is_series(&item.media_type) {
                (&mut self.series, &mut self.series_ids)
            } else {
                (&mut self.films, &mut self.film_ids)
            };
            if ids.insert(item.id.clone()) {
                list.push(item.clone());
            }
        }
    }

    /// Replaces titles already there in place with the new copy; new ones go at the end.
    pub fn refresh(&mut self, items: &[CatalogItem]) {
        for item in items {
            let (list, ids) = if is_series(&item.media_type) {
                (&mut self.series, &mut self.series_ids)
            } else {
                (&mut self.films, &mut self.film_ids)
            };
            if let Some(pos) = list.iter().position(|t| t.id == item.id) {
                list[pos] = item.clone();
            } else if ids.insert(item.id.clone()) {
                list.push(item.clone());
            }
        }
    }

    pub fn titles(&self, series: bool) -> &[CatalogItem] {
        if series {
            &self.series
        } else {
            &self.films
        }
    }

    pub fn clear(&mut self) {
        self.films.clear();
        self.film_ids.clear();
        self.series.clear();
        self.series_ids.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::PageTitles;
    use crate::types::CatalogItem;

    fn item(id: &str, media_type: &str, name: &str) -> CatalogItem {
        CatalogItem {
            id: id.into(),
            media_type: media_type.into(),
            name: name.into(),
            poster: None,
            backdrop: None,
            poster_shape: None,
            description: None,
            release_info: None,
            imdb_rating: None,
            progress_percent: None,
            genres: Vec::new(),
            cast: Vec::new(),
            poster_rgba: None,
            resume_position_secs: None,
            ..Default::default()
        }
    }

    fn ids(titles: &[CatalogItem]) -> Vec<&str> {
        titles.iter().map(|t| t.id.as_str()).collect()
    }

    #[test]
    fn test_add_keeps_arrival_order_and_never_replaces() {
        let mut page = PageTitles::default();
        page.add(&[
            item("f1", "movie", "Film Uno"),
            item("s1", "series", "Serie Uno"),
            item("f2", "movie", "Film Due"),
        ]);
        page.add(&[
            item("f1", "movie", "Film Uno Cambiato"),
            item("s2", "tv", "Serie Due"),
            item("s1", "series", "Serie Uno Cambiata"),
            item("f3", "movie", "Film Tre"),
        ]);
        assert_eq!(ids(page.titles(false)), ["f1", "f2", "f3"]);
        assert_eq!(ids(page.titles(true)), ["s1", "s2"]);
        assert_eq!(page.titles(false)[0].name, "Film Uno");
        assert_eq!(page.titles(true)[0].name, "Serie Uno");
    }

    #[test]
    fn test_add_skips_duplicates_and_splits_in_two() {
        let mut page = PageTitles::default();
        page.add(&[
            item("f1", "movie", "Film Uno"),
            item("s1", "series", "Serie Uno"),
            item("f1", "movie", "Film Uno Doppio"),
            item("s2", "tv", "Serie Due"),
            item("s1", "series", "Serie Uno Doppio"),
        ]);
        assert_eq!(ids(page.titles(false)), ["f1"]);
        assert_eq!(ids(page.titles(true)), ["s1", "s2"]);
    }

    #[test]
    fn test_refresh_replaces_in_place_and_appends_new() {
        let mut page = PageTitles::default();
        page.add(&[
            item("f1", "movie", "Film Uno"),
            item("s1", "series", "Serie Uno"),
            item("f2", "movie", "Film Due"),
        ]);
        page.refresh(&[
            item("f1", "movie", "Film Uno Nuovo"),
            item("f3", "movie", "Film Tre"),
            item("s1", "series", "Serie Uno Nuova"),
        ]);
        assert_eq!(ids(page.titles(false)), ["f1", "f2", "f3"]);
        assert_eq!(ids(page.titles(true)), ["s1"]);
        assert_eq!(page.titles(false)[0].name, "Film Uno Nuovo");
        assert_eq!(page.titles(true)[0].name, "Serie Uno Nuova");
    }

    #[test]
    fn test_clear_empties_both_lists() {
        let mut page = PageTitles::default();
        page.add(&[
            item("f1", "movie", "Film Uno"),
            item("s1", "series", "Serie Uno"),
        ]);
        page.clear();
        assert!(page.titles(false).is_empty());
        assert!(page.titles(true).is_empty());
        page.add(&[item("f1", "movie", "Film Uno"), item("s1", "series", "Serie Uno")]);
        assert_eq!(ids(page.titles(false)), ["f1"]);
        assert_eq!(ids(page.titles(true)), ["s1"]);
    }
}
