use crate::services::library::Library;
use gpui_kit::component::slider::SliderState;
use gpui_kit::*;
use std::collections::HashMap;
use std::time::{Instant, SystemTime};
use swofty_core::store::Store;

pub(crate) mod account;
pub(crate) mod account_checks;
mod career_risk;
mod console_window;
mod discord_presence;
pub(crate) mod download_dock;
pub(crate) mod games;
pub(crate) mod host;
mod launch_alerts;
mod nav;
pub(crate) mod notices;
mod overlays;
mod page;
pub(crate) mod page_parts;
mod play;
pub(crate) mod play_bar;
mod play_dialogs;
mod prefs;
mod probe;
mod profile_edit;
mod prompt;
mod reload;
mod render;
mod seen;
pub(crate) mod speed_try;
pub(crate) mod startup;
pub(crate) mod tabs;
pub(crate) mod topbar;
pub(crate) mod ui_mode;

pub(crate) use launch_alerts::{f1_25_terms, usage_note};
pub use page::{Page, PlayState};
pub(crate) use play::Launching;
pub(crate) use prompt::Prompt;
pub(crate) use seen::Seen;
pub(crate) use startup::Prepared;
pub(crate) use topbar::{BAR_HEIGHT, SUB_HEIGHT, SUB_HEIGHT_TALL};

pub struct Shell {
    pub(crate) store: Store,
    pub(crate) popup_timer: bool,
    pub(crate) root_focus: FocusHandle,
    pub(crate) online: crate::features::online::Online,
    pub(crate) library: Library,
    pub(crate) rooms: crate::features::multiplayer::Multiplayer,
    /// F1 Manager 2024's rooms, which play a career their players share.
    pub(crate) manager: crate::features::multiplayer::ManagerRooms,
    pub(crate) seen: Seen,
    pub(crate) sliders: HashMap<String, SliderSlot>,
    pub(crate) requests: Option<SystemTime>,
    pub(crate) console: Option<AnyWindowHandle>,
    pub(crate) console_opening: bool,
    /// The check at start for an unanswered ad consent form is running.
    pub(crate) consent_check: bool,
    reload_generation: u64,
    slow_logged: bool,
    pub(crate) updates: crate::features::update::Updates,
    pub(crate) blocks: crate::blocks::Blocks,
    painted: Instant,
    low_memory: Option<swofty_core::diagnostics::start_memory::Shortage>,
    pub(crate) dock: crate::shell::download_dock::Dock,
    pub(crate) addons: crate::features::addons::AddonsPage,
    pub(crate) saves: crate::features::career_saves::SavesPage,
    pub(crate) tt: crate::features::time_trial::TtPage,
    pub(crate) store_page: crate::features::store::StorePage,
    pub(crate) db: crate::features::db::Db,
    pub(crate) news: crate::features::news::News,
    pub(crate) news_scroll: crate::features::news::NewsScroll,
    pub(crate) browser: crate::features::browser::Browser,
    pub(crate) levels: crate::features::levels::Levels,
    pub(crate) save_editor: crate::features::save_editor::SaveEditor,
    pub(crate) modpacks: crate::features::modpacks::Modpacks,
    pub(crate) shaders: Entity<crate::features::shaders::ShadersView>,
    pub(crate) tools: crate::features::tools::ToolsPage,
    pub(crate) settings: crate::features::settings::Settings,
    pub(crate) ads: crate::features::ads::Ads,
    pub(crate) game: crate::shell::probe::GameWatch,
    pub(crate) launching: crate::shell::play::Launching,
    pub(crate) account: crate::shell::account::Account,
    pub(crate) prefs: crate::shell::prefs::Prefs,
    pub(crate) discord_presence: crate::services::discord_presence::Presence,
    pub(crate) addon_views: crate::features::sections::AddonViews,
    pub(crate) scaling: crate::shell::ui_mode::Scaling,
    pub(crate) crashes: crate::dialogs::crash::Crashes,
    pub(crate) layout: crate::shell::render::Layout,
    pub(crate) _background: crate::shell::startup::Background,
    pub(crate) overlays: overlays::Overlays,
    pub(crate) navigation: crate::shell::nav::Navigation,
    /// The game shown, picked in the bottom left, and every other game's own state.
    pub(crate) games: crate::shell::games::Games,
    /// The tours, which one is due and where their targets are.
    pub(crate) tours: crate::features::tour::Tours,
    pub(crate) design: crate::features::design_trial::DesignTrial,
    /// The stacked cards of the game picker in the bottom left.
    pub(crate) picker: crate::shell::play_bar::picker::Stack,
    /// Friends, messages, presence and social notifications.
    pub(crate) social: crate::features::social::Social,
}

pub struct SliderSlot {
    pub state: Entity<SliderState>,
    pub synced: usize,
    pub _changes: Subscription,
}
