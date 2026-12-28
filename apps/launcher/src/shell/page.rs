use crate::services::game::Owner;
use swofty_core::session::SessionRecord;
use swofty_i18n::tr;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    News,
    Addons,
    Browser,
    Modpacks,
    /// The car setups drivers share from Time Trial.
    Setups,
    Levels,
    /// F1 Manager 2024's DB Editor: its career saves, opened and edited.
    SaveEditor,
    Downloads,
    Shaders,
    Importer,
    Tools,
    /// The Library's Tools: every tool page of the game, the built-in ones and the ones addons bring.
    LibraryTools,
    Careers,
    Database,
    Multiplayer,
    Coop,
    Online,
    Moderation,
    Store,
    Settings,
    Friends,
    /// Someone's profile, over the tab it was opened from.
    Profile,
    Section(usize),
}

impl Page {
    pub fn label(self) -> &'static str {
        match self {
            Self::News => tr("News"),
            Self::Addons => tr("Addons"),
            Self::Browser => tr("Addon Browser"),
            Self::Modpacks => tr("Mod Packs"),
            Self::Setups => tr("Setups"),
            Self::Levels => tr("Levels"),
            Self::SaveEditor => tr("DB Editor"),
            Self::Downloads => tr("Downloads"),
            Self::Shaders => tr("Shaders"),
            Self::Importer => tr("Simplified Importer"),
            Self::Tools => tr("Tools"),
            Self::LibraryTools => tr("Tools"),
            Self::Careers => tr("Saves"),
            Self::Database => tr("DB Editor"),
            Self::Multiplayer => tr("Multiplayer"),
            Self::Coop => tr("Co-op"),
            Self::Online => tr("Online"),
            Self::Moderation => tr("Moderation"),
            Self::Store => tr("Donate"),
            Self::Settings => tr("Settings"),
            Self::Friends => tr("Friends"),
            Self::Profile => tr("Profile"),
            Self::Section(_) => "",
        }
    }

    /// The top bar's name for the page: the importer is just Importer there.
    pub fn nav_label(self) -> &'static str {
        match self {
            Self::Importer => tr("Importer"),
            _ => self.label(),
        }
    }
}

pub enum PlayState {
    Detecting,
    NotInstalled,
    Ready,
    Launching,
    Restoring,
    Running,
    Elsewhere(Owner),
    Checking,
    Preparing,
    Crashed(SessionRecord),
    Building,
}
