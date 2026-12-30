//! The parts of the `cars` category a catalog addon is listed in. The registry keeps them per addon; no manifest has
//! them.

/// Declared in the order they are listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Subcategory {
    Liveries,
    TeamPacks,
    DriverPacks,
    MyTeam,
    HandlingSounds,
    ModelsParts,
    Misc,
}

impl Subcategory {
    pub const ALL: [Subcategory; 7] = [
        Self::Liveries,
        Self::TeamPacks,
        Self::DriverPacks,
        Self::MyTeam,
        Self::HandlingSounds,
        Self::ModelsParts,
        Self::Misc,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Liveries => "liveries",
            Self::TeamPacks => "team-packs",
            Self::DriverPacks => "driver-packs",
            Self::MyTeam => "my-team",
            Self::HandlingSounds => "handling-sounds",
            Self::ModelsParts => "models-parts",
            Self::Misc => "misc",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Liveries => "Liveries",
            Self::TeamPacks => "Team packs",
            Self::DriverPacks => "Driver packs",
            Self::MyTeam => "My Team",
            Self::HandlingSounds => "Handling, physics and sounds",
            Self::ModelsParts => "Car models and parts",
            Self::Misc => "Misc",
        }
    }

    /// The subcategories among `ids`, each once and in listed order; unknown ids are left out.
    pub fn of(ids: &[String]) -> Vec<Self> {
        Self::ALL
            .into_iter()
            .filter(|s| ids.iter().any(|id| id == s.id()))
            .collect()
    }
}
