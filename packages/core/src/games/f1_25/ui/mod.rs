pub mod car_category;
pub mod career_row;
pub mod career_select;
pub mod catalog;
pub mod check;
pub mod era;
pub mod home_menu;
pub mod home_rows;
pub mod hub;
pub mod icons;
pub mod idf;
pub mod marks;
pub mod merge;
pub mod mfd;
pub mod node;
pub mod pages;
pub mod patch;
pub mod pit_info;
pub mod rows;
pub mod share_setup;
pub mod stock_rows;
pub mod tile_image;
pub mod track_select;
pub mod track_select_gp;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use swofty_formats::erp::ErpFile;

use crate::addons::settings::{SessionScreen, SessionSettings};
use crate::parallel::{readers, try_in_parallel};
use crate::{Error, Result};
use node::err;
use pages::{Sources, TILES};
use patch::Popup;

mod addon_screens;
mod addons_page;
mod archive_writes;
mod archives;
mod menu_rows;
mod picker_rows;
mod toggles;

pub use addon_screens::named_root;
use addon_screens::{
    Routing, Targets, career_setups, options_pages, resume_screen, screen_problems, ui_state,
};
pub use addons_page::{MfdRow, PageRow, mfd_page_rows, mfd_rows, page_rows, pit_info_on};
use archive_writes::{
    check_resume_routes, check_setup_routes, register, route_problems, write_databases, write_flags,
    write_flow_persistent, write_frontend, write_leaderboard, write_mfd_templates, write_persistent,
    write_playercard,
};
pub use archives::ArchiveWriter;
use archives::read_frag;
use menu_rows::hub_tabs;
use picker_rows::picker_rows;
use toggles::{panel_shown, season_picker_split};

pub const UI: &str = "2025_asset_groups/ui_package";
pub const FLOW: &str = "flow_options";
pub const ANCHOR: &str = "settings_container";
const OPTIONS_FLOW: &str = "options_flow";
const FE_HOME: &str = "eaid://ui_package/screens/fe_home.ui";
pub const PAUSE_ERPS: &[&str] = &["flow_pause.erp", "screens/pause.erp", "flow_options.erp"];
const FE_CAREER: &str = "eaid://ui_package/screens/fe_career.ui";
const CONTAINER: &str = "eaid://ui_package/screens/settings_container.ui";
const ROUTES: &str = "eaid://ui_package/routes/routes_frontend_general.uir";
const GAME_ROUTES: &str = "eaid://ui_package/routes/routes.uir";
const F1_WORLD_ROUTES: &str = "eaid://ui_package/routes/routes_f1_world.uir";
const CUSTOMISATION_ROUTES: &str = "eaid://ui_package/routes/routes_customisation_and_store.uir";
const WIZARD_ROUTES: &str = "eaid://ui_package/routes/routes_career_wizard.uir";
const CAREER_CUSTOMISATION_ROUTES: &str = "eaid://ui_package/routes/routes_career_customisation.uir";
const SETUP_FLOW_ERP: &str = "flow_career_season_setup";
const SETUP_BACK_ERP: &str = "flow_frontend";
const FLOWS: &str = "eaid://ui_package/flows.ui";
const REGIONS: &str = "eaid://ui_package/region_loading.uiconfig";
const TOOLTIPS: &str = "eaid://ui_package/databases/tool_tips.uidb";
const UI_DATA: &str = "eaid://ui_package/databases/ui_data.uidb";
const OVERRIDES: &str = "eaid://ui_package/databases/overrides.uidb";
const MESSAGES: &str = "eaid://ui_package/message_data/onlineservices_messages.uimsg";
const HUD_MESSAGES: &str = "eaid://ui_package/message_data/hud_messages.uimsg";
pub const PERSISTENT_UI: &str = "eaid://ui_package/screens/persistent.ui";
const FRONTEND_TRANSITION: &str = "eaid://ui_package/screens/frontend_transition.ui";
const LEADERBOARD_ARCHIVE: &str = "screens/leaderboard_container.erp";
const LEADERBOARD_UI: &str = "eaid://ui_package/screens/leaderboard_container.ui";

pub const ERPS: &[&str] = &[
    "persistent.erp",
    "databases.erp",
    "flow_persistent.erp",
    "flow_frontend.erp",
    LEADERBOARD_ARCHIVE,
    home_rows::PLAYERCARD_ARCHIVE,
    era::ARCHIVES[0],
    era::ARCHIVES[1],
    car_category::ARCHIVES[1],
];
pub const READS: &[&str] = &["flow_options.erp"];

pub fn ui_file(rel: &str) -> String {
    format!("{UI}/{rel}")
}

#[derive(Debug, Clone, Default)]
pub struct MenuBuild {
    pub erps: BTreeMap<String, PathBuf>,
    pub screens: BTreeMap<String, PathBuf>,
    pub session: Vec<SessionScreen>,
    pub strings: Vec<(String, String)>,
    pub lines: Vec<String>,
    pub warnings: Vec<String>,
}

/// The addon whose copy of a resource (second) in a game archive (first)
/// the build reads; `None` for the game's own copy.
pub type Writer<'a> = dyn Fn(&str, &str) -> Option<String> + Sync + 'a;

/// Where the build reads a game file from: what an addon or an earlier step made of it, or the game's own.
pub type Input<'a> = &'a (dyn Fn(&str) -> PathBuf + Sync);

/// A part of the menu build, which writes archives of its own.
type Part<'a> = Box<dyn Fn() -> Result<()> + Sync + 'a>;

const PART_RAN: &str = "every part is done";

/// What a part that edits the game's own screens wrote and has to say.
#[derive(Default)]
struct Wrote {
    archives: Vec<&'static str>,
    lines: Vec<String>,
    warnings: Vec<String>,
}

impl Wrote {
    fn by(
        edit: impl FnOnce(&mut Vec<String>, &mut Vec<String>) -> Result<Vec<&'static str>>,
    ) -> Result<Self> {
        let mut wrote = Self::default();
        wrote.archives = edit(&mut wrote.lines, &mut wrote.warnings)?;
        Ok(wrote)
    }

    /// Adds the lines and warnings to `build` and gives the archives.
    fn said(self, build: &mut MenuBuild) -> Vec<&'static str> {
        build.lines.extend(self.lines);
        build.warnings.extend(self.warnings);
        self.archives
    }
}

type Patch<'a> = Box<dyn FnOnce(&[u8]) -> Result<Vec<u8>> + 'a>;

/// The launcher's edits of the race HUD templates: the ADDONS MFD page, then the addon rows on the
/// game's own pages, then the pit graphics' info line.
pub fn mfd_templates(data: &[u8], page: &[mfd::Row], rows: &[PageRow], pit: bool) -> Result<Vec<u8>> {
    let data = match page.is_empty() {
        true => data.to_vec(),
        false => mfd::templates(data, page)?,
    };
    let data = match rows.is_empty() {
        true => data,
        false => stock_rows::templates(&data, rows)?,
    };
    match pit {
        true => pit_info::templates(&data),
        false => Ok(data),
    }
}

fn screen_flow(input: Input, flows_ui: &[u8], erp: &str, screen: &str) -> Result<String> {
    let path = input(&ui_file(&format!("{erp}.erp")));
    let file = ErpFile::open(&path)?;
    if file
        .erp
        .find(&format!("eaid://ui_package/screens/{screen}.ui"))
        .is_err()
    {
        return Err(err(format!("{erp}.erp has no screen {screen}")));
    }
    check::flow_loading(flows_ui, erp)?.ok_or_else(|| err(format!("no flow in flows.ui loads {erp}")))
}

/// The archives a menu build reads.
fn inputs() -> impl Iterator<Item = &'static str> {
    [ERPS, READS, PAUSE_ERPS, mfd::TEMPLATE_ERPS]
        .into_iter()
        .flatten()
        .chain(&hub::ARCHIVES)
        .chain(&track_select::ARCHIVES)
        .chain(&track_select_gp::ARCHIVES)
        .chain(&tile_image::SHARED)
        .chain(&era::ARCHIVES)
        .chain(&car_category::ARCHIVES)
        .copied()
        .chain(["flow_career_season_setup.erp"])
}

pub fn build(
    settings: &SessionSettings,
    input: Input,
    writer: &Writer,
    out: &Path,
    lang: bool,
    archives: &ArchiveWriter,
) -> Result<MenuBuild> {
    let flow_options = input(&ui_file("flow_options.erp"));
    let flow_frontend = input(&ui_file("flow_frontend.erp"));
    let src = Sources::parse(
        &read_frag(&flow_options, CONTAINER, 1)?,
        &read_frag(&flow_frontend, FE_CAREER, 0)?,
        &read_frag(&flow_frontend, FE_HOME, 0)?,
        &read_frag(&flow_options, CONTAINER, 0)?,
    )?;
    let flow = pages::entries(&settings.addons, &settings.maps, &settings.mods);
    let mut built = pages::build_all(&src, &TILES, &flow)?;
    let session = pages::session_entries(&flow);
    if !session.is_empty() {
        let session_built =
            pages::build_with_homes(&src, &TILES, &session, &pages::session_home_plan(session.len()))?;
        built.order.extend(session_built.order);
        built.view_models.extend(session_built.view_models);
    }
    let generated = options_pages(settings, &src, &flow, &mut built)?;
    let (setups, setup_lines) = career_setups(input, &src, &flow, &mut built)?;
    let resume = resume_screen(settings, input, &src, &mut built)?;
    let routing = Routing::of(settings, &built, &generated, &setups)?;
    let problems = screen_problems(&built)?;
    let mut targets = Targets::of(&flow, &setups, resume.as_ref());
    targets.add_session(&session);
    let mfd_rows = mfd_rows(settings);
    let page_rows = page_rows(settings);
    let pit = pit_info_on(settings);
    let state = ui_state(&flow, &mfd_rows, &page_rows, pit)?;
    let popup = Popup::for_version(env!("CARGO_PKG_VERSION"));
    let show_panel = panel_shown(settings);

    let erp = |rel: &str| (input(&ui_file(rel)), out.join(ui_file(rel)));
    let routes = OnceLock::new();
    let front = OnceLock::new();
    let tracks = OnceLock::new();
    let rounds = OnceLock::new();
    let race = OnceLock::new();
    let eras = OnceLock::new();
    let hubs = OnceLock::new();
    // A game file an addon changed is read from where it is written again, so a part reads what the parts before
    // it left of a file they share. The parts of one step share no file that any of them writes: the front end and
    // the hub tabs read the resource names of persistent.erp and flow_persistent.erp, the front end also those of the
    // player card's common_front_end.erp, the hub tabs copy from flow_options.erp with the pause menu's edit, and the
    // front end's tile images copy from flow_f1_world.erp as it is before the season picker's rows. The parts are in
    // the order whose first error is the one to show.
    let steps: Vec<Vec<Part>> = vec![
        vec![
            Box::new(|| {
                let persistent = write_persistent(
                    &erp("persistent.erp"),
                    &flow_options,
                    &routing,
                    &targets,
                    &setups,
                    resume.as_ref(),
                    &stock_rows::metadata_panels(!mfd_rows.is_empty(), &page_rows),
                    pit,
                    archives,
                )?;
                check_setup_routes(&setups, &persistent.placed)?;
                check_resume_routes(resume.as_ref(), &persistent.placed)?;
                let mut problems = problems.clone();
                problems.extend(route_problems(
                    &persistent,
                    &routing,
                    &targets,
                    &setups,
                    resume.as_ref(),
                )?);
                if !problems.is_empty() {
                    return Err(Error::Other(format!(
                        "ADDON SETTINGS failed its checks:\n  {}",
                        problems.join("\n  ")
                    )));
                }
                routes.set(persistent).ok();
                Ok(())
            }),
            Box::new(|| write_databases(&erp("databases.erp"), state.clone(), archives)),
            Box::new(|| write_flow_persistent(&erp("flow_persistent.erp"), lang, archives)),
            Box::new(|| write_playercard(&erp(home_rows::PLAYERCARD_ARCHIVE), archives)),
        ],
        vec![
            Box::new(|| {
                let wrote = write_frontend(
                    &erp("flow_frontend.erp"),
                    input,
                    writer,
                    show_panel,
                    &settings.tile_images,
                    archives,
                )?;
                front.set(wrote).ok();
                Ok(())
            }),
            Box::new(|| write_leaderboard(&erp(LEADERBOARD_ARCHIVE), archives)),
            // The pause menu and the race HUD templates both edit flow_options.erp, in this order.
            Box::new(|| {
                let mut build = MenuBuild::default();
                if !session.is_empty() {
                    for rel in PAUSE_ERPS {
                        let (src, dst) = erp(rel);
                        archives::write_erp(
                            &src,
                            &dst,
                            vec![(patch::PAUSE_UI, Box::new(patch::pause_menu))],
                            archives,
                        )?;
                        build.erps.insert(ui_file(rel), dst);
                    }
                }
                if !mfd_rows.is_empty() || !page_rows.is_empty() || pit {
                    write_mfd_templates(input, out, &mfd_rows, &page_rows, pit, &mut build, archives)?;
                }
                race.set(build).ok();
                Ok(())
            }),
        ],
        vec![
            Box::new(|| {
                let split = season_picker_split(settings);
                let wrote = Wrote::by(|lines, warnings| {
                    picker_rows(split, input, writer, out, lines, warnings, archives)
                })?;
                eras.set(wrote).ok();
                Ok(())
            }),
            Box::new(|| {
                let wrote = Wrote::by(|lines, warnings| {
                    hub_tabs(settings, input, writer, out, lines, warnings, archives)
                })?;
                hubs.set(wrote).ok();
                Ok(())
            }),
            Box::new(|| {
                let time_trial = front.get().expect(PART_RAN).track_select;
                let wrote = Wrote::by(|lines, warnings| {
                    track_select::write_screen(input, writer, out, time_trial, lines, warnings, archives)
                })?;
                tracks.set(wrote).ok();
                Ok(())
            }),
            Box::new(|| {
                let grand_prix = front.get().expect(PART_RAN).grand_prix;
                let wrote = Wrote::by(|lines, warnings| {
                    track_select_gp::write_container(
                        input, writer, out, grand_prix, lines, warnings, archives,
                    )
                })?;
                rounds.set(wrote).ok();
                Ok(())
            }),
        ],
    ];
    // An addon's archive is read from that addon's folder, which can be on another drive than the game's.
    let folders: BTreeSet<PathBuf> = inputs()
        .filter_map(|rel| Some(input(&ui_file(rel)).parent()?.to_path_buf()))
        .collect();
    let threads = readers(
        folders
            .iter()
            .map(PathBuf::as_path)
            .chain([out])
            .chain(archives.dir()),
    );
    #[cfg(test)]
    let threads = AT_ONCE.get().unwrap_or(threads);
    for step in &steps {
        try_in_parallel(step, threads, |part| part())?;
    }
    drop(steps);
    let persistent = routes.into_inner().expect(PART_RAN);
    let frontend = front.into_inner().expect(PART_RAN);
    let race = race.into_inner().expect(PART_RAN);

    let mut build = MenuBuild {
        erps: race.erps,
        ..Default::default()
    };
    if !session.is_empty() {
        build
            .lines
            .push("ui: pause menu exposes opted-in live addon settings".to_owned());
    }
    build
        .lines
        .push("ui: the player card strip hides while the main menu is up".to_owned());
    build.lines.extend(setup_lines);
    if let Some(r) = &resume {
        build.lines.push(r.line.clone());
    }
    build.lines.extend(frontend.lines);
    build.warnings.extend(frontend.warnings);
    write_flags(
        out,
        &mut build,
        persistent,
        frontend.rows_built,
        frontend.tile_images_built,
    )?;
    build.lines.extend(race.lines);
    let eras = eras.into_inner().expect(PART_RAN).said(&mut build);
    let mut listed = hubs.into_inner().expect(PART_RAN).said(&mut build);
    listed.extend(tracks.into_inner().expect(PART_RAN).said(&mut build));
    listed.extend(rounds.into_inner().expect(PART_RAN).said(&mut build));
    if lang {
        build.strings = popup.strings();
        build
            .strings
            .push((patch::FRIENDS_TAB_LABEL.into(), patch::FRIENDS_TAB_TEXT.into()));
    }
    if !session.is_empty() {
        build
            .strings
            .push((patch::PAUSE_LABEL.into(), "Addon Settings".into()));
    }
    register(out, &mut build, &eras, listed, &built)?;
    Ok(build)
}

#[cfg(test)]
thread_local! {
    /// How many parts of a menu build this test thread runs at once, whatever the drives say.
    static AT_ONCE: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
mod tests;
