//! The DB Editor tab of F1 Manager 2024: the career saves in the game's saves folder, and one of them open with
//! its drivers, staff, teams, cars, calendar and every table of its database, edited in a working copy and written
//! back over the save after a backup.

mod autosave;
mod car;
mod desk;
mod faces;
mod gate;
mod grid;
mod jobs;
mod page;
mod people;
mod swap;

pub(crate) use autosave::{PATIENCE, POLL};

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use swofty_core::games::f1_manager_24::career::{
    CarStat, Career, Kind, Page as TablePage, RowView, Table, TeamInfo, View,
};
use swofty_core::games::f1_manager_24::career::{art, names, sections};
use swofty_core::games::f1_manager_24::saves::Listed;
use swofty_i18n::tr;

use crate::shell::Shell;

/// Rows of a table read at a time.
pub(crate) const TABLE_PAGE: i64 = 200;

/// The sections that list people, drawn as cards grouped by team.
pub(crate) const PEOPLE: [&str; 5] = ["drivers", "chiefs", "engineers", "aero", "directors"];

/// Where the open save is: one of its sections, the list of its tables, or one table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    Section(&'static str),
    Inbox,
    Tables,
    Table(String),
}

/// How a people section shows: cards grouped by team, or one row each in a table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Layout {
    Cards,
    Table,
}

/// The open career's pictures, read from the player's own copy of the game: faces by StaffID, logos by TeamID, flags
/// by CountryID and track photos by TrackID. Empty until they are read, and for anything the game's files don't have.
#[derive(Default)]
pub(crate) struct Pictures {
    pub(crate) faces: HashMap<i64, Arc<Image>>,
    pub(crate) logos: HashMap<i64, Arc<Image>>,
    pub(crate) flags: HashMap<i64, Arc<Image>>,
    pub(crate) tracks: HashMap<i64, Arc<Image>>,
    pub(crate) looks: faces::Looks,
}

impl Pictures {
    pub(crate) fn of(read: art::Pictures) -> Self {
        let images = |pngs: HashMap<i64, Vec<u8>>| {
            pngs.into_iter()
                .map(|(id, png)| (id, Arc::new(Image::from_bytes(ImageFormat::Png, png))))
                .collect()
        };
        Self {
            faces: images(read.faces),
            logos: images(read.logos),
            flags: images(read.flags),
            tracks: images(read.tracks),
            looks: faces::Looks::default(),
        }
    }
}

/// What the search looks through in every section and table of the career, read once for each of its revisions.
pub(crate) struct Found {
    revision: u64,
    sections: Vec<(&'static str, Vec<String>)>,
    tables: Vec<String>,
}

/// A save open in the editor and what the page shows of it.
pub(crate) struct Opened {
    pub(crate) name: String,
    /// The career; away while it is being written in the background.
    pub(crate) career: Option<Career>,
    pub(crate) place: Place,
    pub(crate) view: Option<View>,
    /// Why the place couldn't be read.
    pub(crate) trouble: Option<String>,
    pub(crate) teams: Vec<TeamInfo>,
    pub(crate) tables: Vec<Table>,
    pub(crate) page: Option<TablePage>,
    pub(crate) offset: i64,
    /// The person whose card is open in a people section.
    pub(crate) person: Option<i64>,
    /// The people picked to compare side by side, by section.
    pub(crate) compare: HashMap<&'static str, Vec<i64>>,
    pub(crate) layout: Layout,
    pub(crate) changes: usize,
    /// Every part stat of the F1 cars, read for the Car performance section.
    pub(crate) car: Vec<CarStat>,
    /// The part the car comparison shows.
    pub(crate) car_part: Option<String>,
    /// Clicks on score buttons that wait for the career to be back from a write.
    pub(crate) clicks: Vec<car::Click>,
    pub(crate) pictures: Pictures,
    pub(crate) found: Option<Found>,
    pub(crate) inbox: desk::Inbox,
    /// The save file as it was when the career was read or last saved.
    pub(crate) stamp: Option<gate::Stamp>,
    pub(crate) swap: swap::Swap,
    pub(crate) auto: autosave::Autosave,
}

impl Opened {
    fn new(path: PathBuf, career: Career) -> Self {
        let name = path
            .file_stem()
            .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
        let stamp = gate::Stamp::of(&path);
        let mut open = Self {
            name,
            career: Some(career),
            place: Place::Section("drivers"),
            view: None,
            trouble: None,
            teams: Vec::new(),
            tables: Vec::new(),
            page: None,
            offset: 0,
            person: None,
            compare: HashMap::new(),
            layout: Layout::Cards,
            changes: 0,
            car: Vec::new(),
            car_part: None,
            clicks: Vec::new(),
            pictures: Pictures::default(),
            found: None,
            inbox: desk::Inbox::default(),
            stamp,
            swap: swap::Swap::default(),
            auto: autosave::Autosave::default(),
        };
        open.reload("");
        open
    }

    /// Reads the place again from the career, with `search` for a table's rows.
    pub(crate) fn reload(&mut self, search: &str) {
        let Some(career) = self.career.as_ref() else {
            return;
        };
        self.changes = career.edits();
        self.trouble = None;
        self.teams = career.teams().unwrap_or_default();
        let search = Some(search).filter(|s| !s.is_empty());
        let read = match &self.place {
            Place::Section(id) => match career.view(id) {
                Ok(v) => {
                    self.view = Some(v);
                    self.car = match *id {
                        "car" => career.car_stats().unwrap_or_default(),
                        _ => Vec::new(),
                    };
                    if *id == "calendar" {
                        self.swap.reload(career);
                    }
                    Ok(())
                }
                Err(e) => Err(e),
            },
            Place::Inbox => {
                self.inbox.stale = true;
                Ok(())
            }
            Place::Tables => match career.db().tables() {
                Ok(t) => {
                    self.tables = t;
                    Ok(())
                }
                Err(e) => Err(e),
            },
            Place::Table(name) => match career.db().rows(name, search, self.offset, TABLE_PAGE) {
                Ok(p) => {
                    self.page = Some(p);
                    Ok(())
                }
                Err(e) => Err(e),
            },
        };
        if let Err(e) = read {
            self.trouble = Some(e.to_string());
        }
        self.find(search.unwrap_or_default());
    }

    /// Reads what the search looks through in every section and table, while there is a search and the career
    /// changed since it was last read.
    pub(crate) fn find(&mut self, search: &str) {
        let Some(career) = self.career.as_ref() else {
            return;
        };
        let read = self
            .found
            .as_ref()
            .is_some_and(|f| f.revision == career.revision());
        if search.is_empty() || read {
            return;
        }
        let sections = sections::list()
            .map(|s| {
                let rows = career
                    .view(s.id)
                    .map(|v| v.rows.iter().map(RowView::hay).collect())
                    .unwrap_or_default();
                (s.id, rows)
            })
            .collect();
        let tables = career
            .db()
            .tables()
            .map(|t| t.iter().map(|t| names::folded(&t.name)).collect())
            .unwrap_or_default();
        self.found = Some(Found {
            revision: career.revision(),
            sections,
            tables,
        });
    }

    /// How many rows of the section `id`, or tables of the database for None, have every word of the search; None
    /// without a search.
    pub(crate) fn hits(&self, id: Option<&str>, terms: &[String]) -> Option<usize> {
        let found = self.found.as_ref().filter(|_| !terms.is_empty())?;
        let hay = match id {
            Some(id) => &found.sections.iter().find(|(s, _)| *s == id)?.1,
            None => &found.tables,
        };
        Some(hay.iter().filter(|h| names::found(h, terms)).count())
    }

    pub(crate) fn dirty(&self) -> bool {
        self.career.as_ref().is_some_and(Career::dirty)
    }

    pub(crate) fn team(&self, id: i64) -> Option<&TeamInfo> {
        self.teams.iter().find(|t| t.id == id)
    }

    pub(crate) fn section(&self) -> Option<&'static str> {
        match self.place {
            Place::Section(id) => Some(id),
            _ => None,
        }
    }

    pub(crate) fn people(&self) -> bool {
        self.section().is_some_and(|id| PEOPLE.contains(&id))
    }
}

/// The cell an edit goes to: a field of a section's row, or a column of a table's row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum EditAt {
    Field {
        section: &'static str,
        row: i64,
        field: String,
    },
    Raw {
        table: String,
        rowid: i64,
        column: String,
    },
}

/// A cell being typed into.
pub(crate) struct CellEdit {
    pub(crate) at: EditAt,
    pub(crate) input: Entity<InputState>,
    /// The text the cell showed, which typing back unchanged leaves alone.
    pub(crate) shown: String,
    pub(crate) _sub: Subscription,
}

/// One field being set on every row the section shows: the field's key and the typed value.
pub(crate) struct BulkEdit {
    pub(crate) field: String,
    pub(crate) input: Entity<InputState>,
    pub(crate) _sub: Subscription,
}

/// Whether a box run has shown the game takes a field set on many rows at once; the section bar offers it only then.
pub(crate) const BULK_PROVEN: bool = true;

pub(crate) struct SaveEditor {
    pub(crate) folder: Option<PathBuf>,
    /// The player's own career saves, without those of multiplayer rooms.
    pub(crate) listed: Vec<Listed>,
    /// Whether the saves folder also has careers of multiplayer rooms.
    pub(crate) rooms: bool,
    /// The season pack's name for a listed save's team, by the save's path.
    pub(crate) season_teams: BTreeMap<PathBuf, String>,
    pub(crate) listing: bool,
    pub(crate) checked: bool,
    pub(crate) opening: Option<PathBuf>,
    pub(crate) open: Option<Opened>,
    pub(crate) saving: bool,
    pub(crate) search: Entity<InputState>,
    /// The search over the tracks a Calendar round can take.
    pub(crate) picker: Entity<InputState>,
    pub(crate) cell: Option<CellEdit>,
    pub(crate) bulk: Option<BulkEdit>,
    pub(crate) scroll: ScrollHandle,
    pub(crate) rows_scroll: UniformListScrollHandle,
    pub(crate) grid_scroll: ScrollHandle,
    pub(crate) smooth: crate::ui::scroll::SmoothScroll,
    pub(crate) rows_motion: crate::ui::scroll::SmoothScroll,
    pub(crate) desk: desk::Desk,
    pub(crate) gate: gate::Gate,
    pub(crate) lease: gate::Lease,
    _search: Subscription,
    _picker: Subscription,
}

impl SaveEditor {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Search")));
        let changed = cx.subscribe(&search, |this: &mut Shell, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                this.career_searched(cx);
            }
        });
        let picker = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Search tracks or countries")));
        let typed = cx.subscribe(&picker, |_, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                cx.notify();
            }
        });
        Self {
            folder: None,
            listed: Vec::new(),
            rooms: false,
            season_teams: BTreeMap::new(),
            listing: false,
            checked: false,
            opening: None,
            open: None,
            saving: false,
            search,
            picker,
            cell: None,
            bulk: None,
            scroll: ScrollHandle::new(),
            rows_scroll: UniformListScrollHandle::new(),
            grid_scroll: ScrollHandle::new(),
            smooth: Default::default(),
            rows_motion: Default::default(),
            desk: desk::Desk::new(window, cx),
            gate: gate::Gate::default(),
            lease: gate::Lease::default(),
            _search: changed,
            _picker: typed,
        }
    }

    /// Whether edits can be made now: a save is open, isn't being written or read again, and F1 Manager 2024 doesn't
    /// hold it.
    pub(crate) fn editable(&self) -> bool {
        gate::editable(
            self.saving || self.opening.is_some(),
            self.gate,
            self.open.as_ref().is_some_and(|o| o.career.is_some()),
        )
    }

    /// Whether the score buttons take clicks now ([`gate::steppable`]).
    pub(crate) fn steppable(&self) -> bool {
        gate::steppable(
            self.saving,
            self.opening.is_some(),
            self.gate,
            self.open.is_some(),
            self.open.as_ref().is_some_and(|o| o.career.is_some()),
        )
    }

    /// Whether the Calendar shows as a season of round cards rather than as its table.
    pub(crate) fn season(&self) -> bool {
        swap::shown()
            && self
                .open
                .as_ref()
                .is_some_and(|o| o.section() == Some("calendar") && !o.swap.table)
    }

    /// Whether the open career can be read, for an export: it is there and isn't being written.
    pub(crate) fn readable(&self) -> bool {
        !self.saving && self.open.as_ref().is_some_and(|o| o.career.is_some())
    }

    /// Why a button that changes the career is off, for its tooltip.
    pub(crate) fn why_not(&self) -> Option<&'static str> {
        self.gate.why()
    }
}

/// The width a column of a field of `kind` takes in the table.
pub(crate) fn column_width(kind: Kind) -> f32 {
    match kind {
        Kind::Text | Kind::Name => 150.,
        Kind::Choice => 170.,
        Kind::Money => 130.,
        Kind::Day => 110.,
        Kind::Real => 100.,
        Kind::Int | Kind::Age | Kind::Percent | Kind::Bool => 92.,
    }
}

/// The team colour as a colour to paint with, or `fallback` for a team the game gives none.
pub(crate) fn team_colour(team: Option<&TeamInfo>, fallback: Hsla) -> Hsla {
    team.and_then(|t| t.colour).map_or(fallback, |c| rgb(c).into())
}

/// The initials a person without a portrait shows: the first letter of each of the first two words.
pub(crate) fn initials(name: &str) -> String {
    name.split_whitespace()
        .take(2)
        .filter_map(|w| w.chars().next())
        .flat_map(char::to_uppercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn initials_take_the_first_two_names() {
        assert_eq!(initials("Lewis Hamilton"), "LH");
        assert_eq!(initials("andrea kimi antonelli"), "AK");
        assert_eq!(initials(""), "");
    }
}
