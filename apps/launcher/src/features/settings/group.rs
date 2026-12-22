//! A settings section before it is drawn, and the search that picks rows out of it.

use gpui_kit::*;

use super::form::{SettingRow, SettingsSection};
use crate::ui::motion::{Enter, Motion};

/// A titled section of rows, each with the text the Settings search matches against.
pub(super) struct Group {
    title: SharedString,
    action: Option<AnyElement>,
    entries: Vec<Entry>,
    full: bool,
}

/// A section card ready to lay out: how many rows tall it is, and whether it spans both columns.
pub(super) struct Card {
    pub(super) section: SettingsSection,
    pub(super) weight: usize,
    pub(super) full: bool,
}

struct Entry {
    text: String,
    row: AnyElement,
    weight: usize,
}

impl Group {
    pub(super) fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            action: None,
            entries: Vec::new(),
            full: false,
        }
    }

    /// Spans both columns on wide windows.
    pub(super) fn full(mut self) -> Self {
        self.full = true;
        self
    }

    pub(super) fn action(mut self, action: impl IntoElement) -> Self {
        self.action = Some(action.into_any_element());
        self
    }

    pub(super) fn row(mut self, row: SettingRow) -> Self {
        let key = SharedString::from(format!("settings-row-{}-{}", self.title, row.key()));
        self.entries.push(Entry {
            text: row.search_text(),
            row: div().child(row).enter(key, Enter::Rise(6.)),
            weight: 1,
        });
        self
    }

    pub(super) fn maybe(self, row: Option<SettingRow>) -> Self {
        match row {
            Some(row) => self.row(row),
            None => self,
        }
    }

    /// A row that isn't a `SettingRow`, found by `text`.
    pub(super) fn item(mut self, text: impl Into<String>, row: impl IntoElement) -> Self {
        self.entries.push(Entry {
            text: text.into(),
            row: row.into_any_element(),
            weight: 1,
        });
        self
    }

    /// Counts the last row as three rows tall when cards are shared between two columns.
    pub(super) fn tall(mut self) -> Self {
        if let Some(last) = self.entries.last_mut() {
            last.weight = 3;
        }
        self
    }

    pub(super) fn card(self) -> Card {
        Card {
            weight: 1 + self.entries.iter().map(|e| e.weight).sum::<usize>(),
            full: self.full,
            section: self.section(),
        }
    }

    fn section(self) -> SettingsSection {
        let section = SettingsSection::new(self.title);
        let section = match self.action {
            Some(action) => section.action(action),
            None => section,
        };
        self.entries
            .into_iter()
            .fold(section, |section, entry| section.row(entry.row))
    }

    /// The rows that match `query`, where `context` (the category's name) counts as part of every row.
    pub(super) fn matching(self, query: &Query, context: &str) -> Vec<Found> {
        let title = self.title;
        self.entries
            .into_iter()
            .filter(|e| query.matches(&format!("{context} {title} {}", e.text)))
            .map(|e| Found {
                row: e.row,
                weight: e.weight,
            })
            .collect()
    }
}

/// A row the search found, with how tall it counts and whether its card spans both columns.
pub(super) struct Found {
    pub(super) row: AnyElement,
    pub(super) weight: usize,
}

/// What the player typed in the Settings search: lower-case words that must each start a word of a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Query {
    words: Vec<String>,
}

impl Query {
    /// `None` for a blank search, which shows the chosen category.
    pub(super) fn parse(text: &str) -> Option<Self> {
        let words = words(text);
        (!words.is_empty()).then_some(Self { words })
    }

    pub(super) fn matches(&self, text: &str) -> bool {
        let text = words(text);
        self.words
            .iter()
            .all(|w| text.iter().any(|t| t.starts_with(w.as_str())))
    }
}

fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::Query;

    #[test]
    fn a_blank_search_is_no_search() {
        assert_eq!(Query::parse(""), None);
        assert_eq!(Query::parse("   \t "), None);
        assert!(Query::parse(" Steam ").is_some());
    }

    #[test]
    fn every_word_must_appear_in_any_case_and_order() {
        let q = Query::parse("STEAM start").unwrap();
        assert!(q.matches("Game Start Steam automatically When you press Play"));
        assert!(!q.matches("Start the EA app automatically"));
        let q = Query::parse("log").unwrap();
        assert!(q.matches("Storage Logs Clear old logs automatically"));
        assert!(q.matches("Account Log out"));
        assert!(!q.matches("Appearance Language"));
        assert!(!q.matches("Check the Addon Browser catalog for addon updates"));
    }

    #[test]
    fn punctuation_splits_words_on_both_sides() {
        let q = Query::parse("in-game").unwrap();
        assert!(q.matches("In-game leaderboards"));
        assert!(Query::parse("i'm").unwrap().matches("Share what I'm doing"));
        assert!(
            Query::parse("privacy")
                .unwrap()
                .matches("Privacy & social Discord")
        );
        assert_eq!(Query::parse("- & -"), None);
    }
}
