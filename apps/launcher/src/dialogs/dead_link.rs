//! The only window of a start whose data folder is a link to a folder that isn't there. The rest of the launcher
//! doesn't start, so that nothing writes where the folder was; when the player has chosen, a new launcher does.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::data::relocate::find::{self, Found};
use swofty_core::data::relocate::{self as data_move, Location, dead};
use swofty_core::store::Store;
use swofty_i18n::{tr, trf, trn};

use crate::app::{self, app_log, one_launcher};
use crate::dialogs::data_move::install_folder;
use crate::dialogs::found_data::bundled_ids;
use crate::ui::format::{ago_since, size};
use crate::ui::kit::{Btn, Look};
use crate::ui::scale::{font_px, line_px, px};
use crate::ui::theme::{self, Palette, ScrollArea, palette};

/// What the next launcher writes to its log, which this one can't while the folder is missing.
pub(crate) const LOG_LINE: &str = "SWOFTY_DATA_LINK_LOG";

#[derive(Debug)]
enum Stage {
    Asking,
    Confirming,
    ConfirmingStop,
    Looking,
    Found(Vec<Found>),
    Starting,
}

struct DeadLink {
    root: PathBuf,
    target: PathBuf,
    stage: Stage,
    said: Option<SharedString>,
}

/// The launcher language for a system locale such as `pt_BR.UTF-8` or `de-DE`.
fn language_of(locale: &str) -> Option<&'static str> {
    let primary = locale.split(['-', '_', '.']).next()?.to_ascii_lowercase();
    match primary.as_str() {
        "de" => Some("de"),
        "es" => Some("es"),
        "ko" => Some("ko"),
        "pt" => Some("pt-BR"),
        "ru" => Some("ru"),
        "zh" => Some("zh-CN"),
        _ => None,
    }
}

/// The player's chosen language is in the folder that is missing, so the system's stands in for it.
#[cfg(windows)]
fn system_locale() -> Option<String> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultLocaleName(name: *mut u16, len: i32) -> i32;
    }
    let mut name = [0u16; 85];
    // SAFETY: the buffer is writable for the length passed, and the call writes no more than that.
    let len = unsafe { GetUserDefaultLocaleName(name.as_mut_ptr(), name.len() as i32) };
    let len = usize::try_from(len).ok()?.checked_sub(1)?;
    String::from_utf16(name.get(..len)?).ok()
}

#[cfg(not(windows))]
fn system_locale() -> Option<String> {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
}

pub(crate) fn run(root: PathBuf, target: PathBuf) {
    app_log::hold_off();
    let what = "links to a folder that isn't there";
    dead::note(&root, &dead::line(what, target.display()));
    swofty_i18n::set_language(system_locale().as_deref().and_then(language_of));
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            app::fonts::install(cx);
            gpui_kit::init(cx);
            theme::init(cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    window_size(720., 520.),
                    cx,
                ))),
                app_id: Some("net.swofty.ModLauncher".into()),
                titlebar: Some(TitlebarOptions {
                    title: Some(tr("Swofty Launcher").into()),
                    ..gpui_kit::component::TitleBar::title_bar_options()
                }),
                ..gpui_kit::component::TitleBar::window_options()
            };
            app::open_primary_window(options, cx, move |window, cx| {
                cx.new(|cx| {
                    one_launcher::answer(window, cx, |_, _, _, _| false);
                    DeadLink {
                        root,
                        target,
                        stage: Stage::Asking,
                        said: None,
                    }
                })
            });
        });
}

fn window_size(width: f32, height: f32) -> Size<Pixels> {
    gpui_kit::size(gpui_kit::px(width), gpui_kit::px(height))
}

impl DeadLink {
    fn try_again(&mut self, cx: &mut Context<Self>) {
        if dead::find(&self.root).is_some() {
            dead::note(&self.root, "data folder: try again, still not there");
            self.said = Some(tr("That folder is still not there.").into());
            cx.notify();
            return;
        }
        self.start_launcher("data folder: try again, the folder is back".to_owned(), cx);
    }

    fn start_fresh(&mut self, cx: &mut Context<Self>) {
        match dead::start_fresh(&self.root) {
            Ok(()) => self.start_launcher(
                dead::line("start fresh, removed the link to", self.target.display()),
                cx,
            ),
            // The folder came back, or something else took the link's place: the launcher can go on with it.
            Err(dead::Refused::NotDead(_)) => self.start_launcher(
                "data folder: start fresh, the link is no longer dead".to_owned(),
                cx,
            ),
            Err(e) => {
                dead::note(&self.root, &format!("data folder: start fresh failed: {e}"));
                self.said = Some(trf!("Could not start fresh: {error}", error = e).into());
                self.stage = Stage::Asking;
                cx.notify();
            }
        }
    }

    /// Drops the record of a move that can't finish, which keeps finding and starting fresh from going ahead. Both
    /// of its folders stay as they are.
    fn stop_trying(&mut self, cx: &mut Context<Self>) {
        self.said = data_move::give_up(&self.root).err().map(|e| e.to_string().into());
        self.stage = Stage::Asking;
        cx.notify();
    }

    /// What stopping means, in the words the launcher asks with once it has started.
    fn stop_warning(&self) -> String {
        let (from, to) = match data_move::startup().get() {
            Some(Some(Err(data_move::Error::Unfinished { from, to, .. }))) => (from.clone(), to.clone()),
            _ => (self.target.clone(), self.root.clone()),
        };
        trf!(
            "Swofty Launcher keeps what is in {to} and stops copying from {from}. Nothing is deleted in either folder. Addons and saves that are only in {from} will not be in the launcher.",
            from = from.display(),
            to = to.display()
        )
    }

    fn location() -> (Location, Vec<PathBuf>, Vec<String>) {
        let store = Store::new(swofty_core::data::paths::data_dir()).with_builtins(swofty_builtins::all());
        (
            Location::find(install_folder(), Vec::new()),
            install_folder().into_iter().collect(),
            bundled_ids(&store),
        )
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        self.stage = Stage::Looking;
        self.said = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async {
                    let (location, installs, bundled) = Self::location();
                    find::candidates(&location, &installs, &bundled)
                })
                .await;
            this.update(cx, |this, cx| {
                dead::note(&this.root, &dead::line("find, candidates", found.len()));
                if found.is_empty() {
                    this.stage = Stage::Asking;
                    this.said = Some(tr("Nothing found").into());
                } else {
                    this.stage = Stage::Found(found);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn use_folder(&mut self, chosen: &Path, cx: &mut Context<Self>) {
        let (location, installs, bundled) = Self::location();
        match data_move::adopt(&location, chosen, &installs, &bundled) {
            Ok(done) => self.start_launcher(dead::line("find, using", done.found.display()), cx),
            Err(e) => {
                dead::note(&self.root, &format!("data folder: find: {e}"));
                self.stage = Stage::Asking;
                self.said = Some(e.to_string().into());
                cx.notify();
            }
        }
    }

    /// Starts the launcher again, which finds the folder there, and ends this one.
    fn start_launcher(&mut self, line: String, cx: &mut Context<Self>) {
        dead::note(&self.root, &line);
        self.stage = Stage::Starting;
        one_launcher::closing();
        let started = std::env::current_exe().and_then(|exe| {
            std::process::Command::new(exe)
                .args(std::env::args_os().skip(1))
                .env(LOG_LINE, &line)
                .spawn()
        });
        match started {
            Ok(_) => cx.quit(),
            Err(e) => {
                one_launcher::take_back(cx);
                self.stage = Stage::Asking;
                self.said =
                    Some(trf!("Close Swofty Launcher and open it again. ({error})", error = e).into());
            }
        }
        cx.notify();
    }

    fn actions(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let row = h_flex().flex_wrap().gap(px(10.));
        let retry = Btn::new("dead-link-retry", tr("Try again"), p)
            .go()
            .height(38.)
            .on_click(cx.listener(|this, _, _, cx| this.try_again(cx)));
        match &self.stage {
            Stage::Asking if data_move::journal_pending(&self.root) => row.child(retry).child(
                Btn::new("dead-link-give-up", tr("Stop trying"), p)
                    .ghost()
                    .height(38.)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.stage = Stage::ConfirmingStop;
                        this.said = None;
                        cx.notify();
                    })),
            ),
            Stage::Asking => row
                .child(retry)
                .child(
                    Btn::new("dead-link-find", tr("Find…"), p)
                        .height(38.)
                        .on_click(cx.listener(|this, _, _, cx| this.look(cx))),
                )
                .child(
                    Btn::new("dead-link-fresh", tr("Start fresh"), p)
                        .ghost()
                        .height(38.)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.stage = Stage::Confirming;
                            this.said = None;
                            cx.notify();
                        })),
                ),
            Stage::Confirming => row
                .child(
                    Btn::new("dead-link-confirm", tr("Start fresh"), p)
                        .height(38.)
                        .on_click(cx.listener(|this, _, _, cx| this.start_fresh(cx))),
                )
                .child(self.back(p, cx)),
            Stage::ConfirmingStop => row
                .child(
                    Btn::new("dead-link-stop", tr("Stop trying"), p)
                        .look(Look::Danger)
                        .height(38.)
                        .on_click(cx.listener(|this, _, _, cx| this.stop_trying(cx))),
                )
                .child(self.back(p, cx)),
            Stage::Found(_) => row.child(self.back(p, cx)),
            Stage::Looking | Stage::Starting => row,
        }
    }

    fn back(&self, p: Palette, cx: &mut Context<Self>) -> Btn {
        Btn::new("dead-link-cancel", tr("Cancel"), p)
            .ghost()
            .height(38.)
            .on_click(cx.listener(|this, _, _, cx| {
                this.stage = Stage::Asking;
                cx.notify();
            }))
    }

    fn found_rows(&self, found: &[Found], p: Palette, cx: &mut Context<Self>) -> Div {
        v_flex()
            .gap(px(16.))
            .children(found.iter().enumerate().map(|(i, f)| {
                let total = if f.bytes_partial {
                    trf!("at least {size}", size = size(f.bytes))
                } else {
                    size(f.bytes)
                };
                let ago = f
                    .newest
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .map_or(0., |d| d.as_secs_f64());
                let what = trf!(
                    "{count}, {total}, {used}",
                    count = trn(f.addons, "{count} addon", "{count} addons"),
                    total = total,
                    used = trf!("last used {ago}", ago = ago_since(ago))
                );
                let path = f.path.clone();
                h_flex()
                    .gap(px(16.))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(f.path.display().to_string()),
                            )
                            .child(div().text_size(font_px(12.)).text_color(p.text_muted).child(what)),
                    )
                    .child(
                        Btn::new(("dead-link-use", i), tr("Use them"), p)
                            .height(34.)
                            .on_click(cx.listener(move |this, _, _, cx| this.use_folder(&path, cx))),
                    )
            }))
    }
}

impl Render for DeadLink {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let folder = self.target.display().to_string();
        let line = |text: SharedString| {
            div()
                .line_height(line_px(21.))
                .text_color(p.text_muted)
                .child(text)
        };
        let body = match &self.stage {
            Stage::Confirming => line(
                trf!(
                    "Start with an empty folder? The launcher stops pointing at {folder}. Nothing in it is deleted.",
                    folder = folder.clone()
                )
                .into(),
            ),
            Stage::ConfirmingStop => v_flex()
                .gap(px(6.))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(tr("Stop trying to copy them?")),
                )
                .child(line(self.stop_warning().into())),
            _ if cfg!(windows) => line(
                tr("If it is on a drive that isn't connected or is locked, connect or unlock it. If it was deleted, look in the Recycle Bin.")
                    .into(),
            ),
            _ => line(
                tr("If it is on a drive that isn't connected or is locked, connect or unlock it. If it was deleted, look in the trash.")
                    .into(),
            ),
        };
        let found = match &self.stage {
            Stage::Found(found) => Some(self.found_rows(found, p, cx)),
            _ => None,
        };
        let actions = self.actions(p, cx);
        crate::ui::takeover("dead-link", p)
            .child(crate::ui::title_bar(p))
            .child(
                v_flex().flex_1().min_h_0().scroll_y("dead-link-scroll").child(
                    v_flex()
                        .flex_shrink_0()
                        .w_full()
                        .max_w(px(640.))
                        .mx_auto()
                        .p(px(32.))
                        .gap(px(16.))
                        .child(
                            div()
                                .text_size(font_px(24.))
                                .line_height(line_px(30.))
                                .font_weight(FontWeight::BOLD)
                                .child(trf!(
                                    "Your addons and saves were in {folder}, but that folder isn't there any more.",
                                    folder = folder
                                )),
                        )
                        .child(body)
                        .when(
                            matches!(self.stage, Stage::Asking) && data_move::journal_pending(&self.root),
                            |d| {
                            d.child(line(
                                tr("A move of your addons and saves is not finished. Stop trying keeps both of its folders as they are.")
                                    .into(),
                            ))
                        },
                        )
                        .when(matches!(self.stage, Stage::Looking), |d| {
                            d.child(line(tr("Looking…").into()))
                        })
                        .children(found)
                        .children(self.said.clone().map(|said| div().child(said)))
                        .child(actions),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::language_of;

    /// Nothing may write in the data folder before a start has looked at its link.
    #[test]
    fn a_start_looks_at_the_data_folder_link_before_anything_writes() {
        let main = include_str!("../main.rs");
        let main = &main[main.find("fn main()").unwrap()..];
        let at = |what: &str| main.find(what).unwrap_or_else(|| panic!("{what} is not in main"));
        let check = at("relocate::dead::find(");
        assert!(at("dead_link::run(") > check);
        for writer in [
            "app_log::start()",
            "register_current",
            "Prepared::load",
            "Presence::start",
            "open_primary_window",
        ] {
            assert!(at(writer) > check, "{writer} comes before the check");
        }
    }

    #[test]
    fn the_system_locale_picks_the_language() {
        assert_eq!(language_of("de-DE"), Some("de"));
        assert_eq!(language_of("pt_BR.UTF-8"), Some("pt-BR"));
        assert_eq!(language_of("zh-Hans-CN"), Some("zh-CN"));
        assert_eq!(language_of("en-AU"), None);
        assert_eq!(language_of("C"), None);
    }
}
