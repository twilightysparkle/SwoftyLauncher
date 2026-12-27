use std::collections::BTreeSet;
use std::path::PathBuf;

use crate::services::play_checks::{self, missing_entrants_text, missing_entrants_title};
use crate::shell::notices::Notification;
use crate::ui::Answers;
use crate::ui::scale::{font_px, px};
use crate::ui::theme::Palette;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::dialog::{AlertDialog, DialogFooter};
use gpui_kit::component::{Icon, WindowExt, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::diagnostics::launch;
use swofty_core::diagnostics::quarantine;
use swofty_core::online::server::integrity;
use swofty_core::saves::plain::inject::Refused;
use swofty_core::saves::vault::careers::mode_label;
use swofty_core::saves::{self, SavesWarning};

use super::Shell;
use super::play::Launching;
use swofty_i18n::{tr, trf};

pub(super) fn section_label(title: &'static str, p: Palette) -> impl IntoElement {
    div()
        .text_size(font_px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.text_placeholder)
        .child(title)
}

pub(super) fn terms_box(p: Palette) -> impl IntoElement {
    v_flex()
        .gap(px(6.))
        .p(px(12.))
        .rounded(px(6.))
        .bg(p.elevated)
        .border_1()
        .border_color(p.border)
        .child(
            h_flex()
                .gap(px(8.))
                .items_center()
                .text_color(p.accent)
                .child(Icon::new(IconName::CircleAlert).size(px(15.)))
                .child(
                    div()
                        .text_size(font_px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .child(tr("Outside EA's terms of service")),
                ),
        )
        .child(div().text_size(font_px(13.)).text_color(p.text).child(tr(
            "EA's terms don't cover playing without EA AntiCheat, even offline. We know of \
                 no action taken against players for offline modding, but EA can still act on \
                 accounts under its terms.",
        )))
}

/// The loader files an antivirus took: before the launch they stopped the
/// game from starting, in game it runs without mods. The dialog says which
/// files and how to get them back. When the session found nothing that
/// explains a miss, it offers Send Logs and the support Discord.
pub(super) fn show_mods_blocked(
    r: &quarantine::Report,
    shell: WeakEntity<Shell>,
    window: &mut Window,
    cx: &mut App,
) {
    let (title, text) = (r.title(), r.text());
    let unexplained = r.stage == quarantine::Stage::InGame
        && !r.removed
        && r.cause.as_deref().is_some_and(quarantine::Cause::unexplained);
    window.open_alert_dialog(cx, move |alert, _, _| {
        let alert = alert.width(px(560.)).title(title).description(text.clone());
        if !unexplained {
            return alert.ok_text(tr("OK"));
        }
        let shell = shell.clone();
        alert.footer(
            DialogFooter::new()
                .justify_end()
                .gap(px(8.))
                .child(
                    Button::new("blocked-discord")
                        .outline()
                        .label(tr("Join the support Discord"))
                        .on_click(|_, _, cx| cx.open_url(crate::ui::discord::INVITE)),
                )
                .child(
                    Button::new("blocked-send-logs")
                        .primary()
                        .label(crate::dialogs::send_logs::label())
                        .on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            shell.update(cx, |s, cx| s.send_logs(window, cx)).ok();
                        }),
                )
                .child(
                    Button::new("blocked-ok")
                        .ghost()
                        .label(tr("OK"))
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                ),
        )
    });
}

/// A launch that failed without a crash: F1 25 was already running, or the
/// game closed itself as it started. The dialog says why and what to do.
pub(super) fn show_launch_failed(
    f: &launch::Failure,
    shell: WeakEntity<Shell>,
    window: &mut Window,
    cx: &mut App,
) {
    if let launch::Cause::MissingEntrants { addons, entrants } = &f.cause {
        return ask_missing_entrants(addons, entrants, shell, window, cx);
    }
    let (title, text) = match &f.cause {
        launch::Cause::RunAsAdmin(r) => (
            crate::dialogs::admin_needed::run_as_admin_title(),
            crate::dialogs::admin_needed::run_as_admin_text(r),
        ),
        launch::Cause::EaFileOut { repair } => {
            (tr("F1 25 was not started"), ea_file_out_text(*repair).to_owned())
        }
        launch::Cause::RoomWithoutLoader { unsupported } => (
            tr("F1 25 was not started"),
            room_without_loader_text(*unsupported).to_owned(),
        ),
        _ => (f.title(), f.text()),
    };
    window.open_alert_dialog(cx, move |alert, _, _| {
        alert
            .width(px(560.))
            .title(title)
            .description(text.clone())
            .ok_text(tr("OK"))
    });
}

/// A start stopped because the build's line-ups name entrants no row has, which crashes F1 25 before its main menu.
/// The player can start it anyway.
fn ask_missing_entrants(
    addons: &BTreeSet<String>,
    entrants: &BTreeSet<String>,
    shell: WeakEntity<Shell>,
    window: &mut Window,
    cx: &mut App,
) {
    let text = missing_entrants_text(addons, entrants);
    window.open_alert_dialog(cx, move |alert, _, _| {
        let shell = shell.clone();
        alert
            .width(px(560.))
            .title(missing_entrants_title())
            .description(text.clone())
            .footer(Answers::new(tr("Play anyway")))
            .on_ok(move |_, window, cx| {
                window.close_dialog(cx);
                shell
                    .update(cx, |s, cx| Launching::play_with_missing_entrants(s, window, cx))
                    .ok();
                false
            })
    });
}

/// A Play whose session could not load the integrity module: the game still starts, but Time Trial is blocked in
/// game, as its laps would carry no seal and not rank.
pub(super) fn show_integrity_missing(n: &integrity::Notice, window: &mut Window, cx: &mut App) {
    let cause = match n.kind {
        integrity::Kind::Unreachable => tr("The launcher couldn't reach Swofty's server in time."),
        integrity::Kind::Refused => tr("Swofty's server didn't offer it to you."),
        integrity::Kind::Invalid => tr("The download failed its safety check."),
    };
    let text = [
        cause.to_owned(),
        tr("The integrity module could not be loaded, so Time Trial is blocked in game this session. Start the game again with a working connection, or turn off Time Trial boards in Settings to play it without the boards.").to_owned(),
        trf!("Details: {why}", why = n.why),
    ]
    .join("\n\n");
    window.open_alert_dialog(cx, move |alert, _, _| {
        alert
            .width(px(560.))
            .title(tr("The Time Trial integrity module didn't load"))
            .description(text.clone())
            .ok_text(tr("OK"))
    });
}

/// A Play that restored no career because the save could not be copied first. The note stays until the player closes
/// it, so one that was behind the game or a closed launcher still gets read.
pub(super) fn show_restore_refused(r: &Refused, data: PathBuf, window: &mut Window, cx: &mut App) {
    let modes: Vec<String> = r.modes.iter().map(|m| mode_label(Some(m))).collect();
    let text = [
        trf!(
            "The restore of {modes} did not run, because the launcher could not keep a copy of your save first. Your careers are unchanged.",
            modes = modes.join(", ")
        ),
        tr("Check that the disk has free space. Then close the game, choose Restore again under Career saves and press Play.").to_owned(),
    ]
    .join("\n\n");
    window.open_alert_dialog(cx, move |alert, _, _| {
        let (read, closed) = (data.clone(), data.clone());
        alert
            .width(px(480.))
            .title(tr("Your careers were not restored"))
            .description(text.clone())
            .ok_text(tr("OK"))
            .on_ok(move |_, _, _| {
                Refused::clear(&read);
                true
            })
            .on_cancel(move |_, _, _| {
                Refused::clear(&closed);
                true
            })
    });
}

/// Why a start without mods was stopped before the EA app started F1 25, and what to do.
fn ea_file_out_text(repair: bool) -> &'static str {
    match repair {
        false => tr(
            "EA AntiCheat's own file isn't back in the game folder yet. Close F1 25 and the EA app, then press Play again.",
        ),
        true => tr(
            "EA AntiCheat's own file is missing its backup. In the EA app, choose Repair for F1 25, then press Play again.",
        ),
    }
}

/// Why a room's start was stopped before F1 25 opened, and what to do.
fn room_without_loader_text(unsupported: bool) -> &'static str {
    match unsupported {
        false => {
            tr("F1 25 can't start for this room without Swofty's loader. Pick another profile and try again.")
        }
        true => tr("This version of F1 25 isn't supported in rooms yet."),
    }
}

/// The play bar's line for a launch that failed without a crash.
pub(super) fn launch_headline(f: &launch::Failure) -> String {
    match &f.cause {
        launch::Cause::RunAsAdmin(r) => crate::dialogs::admin_needed::run_as_admin_headline(r),
        launch::Cause::MissingEntrants { .. } => {
            tr("F1 25 was not started: its line-ups name drivers that are missing").to_owned()
        }
        launch::Cause::EaFileOut { .. } => {
            tr("F1 25 was not started: EA AntiCheat's own file isn't back in the game folder").to_owned()
        }
        launch::Cause::RoomWithoutLoader { unsupported } => room_without_loader_text(*unsupported).to_owned(),
        _ => f.headline(),
    }
}

pub(crate) fn offline_terms(p: Palette) -> impl IntoElement {
    f1_25_terms(p).child(usage_note(p))
}

/// What modded F1 25 play means: no EA AntiCheat, and offline only.
pub(crate) fn f1_25_terms(p: Palette) -> Div {
    v_flex()
        .gap(px(14.))
        .child(div().text_size(font_px(13.)).text_color(p.text_muted).child(tr(
            "Modded sessions run F1 25 without EA AntiCheat so the loader \
                 and addons can work. Everything is undone when the game exits.",
        )))
        .child(terms_box(p))
        .child(
            v_flex()
                .gap(px(7.))
                .child(section_label(tr("OFFLINE ONLY"), p))
                .child(div().text_size(font_px(13.)).text_color(p.text).child(tr(
                    "Multiplayer is unavailable and cannot be enabled. The component is \
                         downloaded automatically and verified against pinned SHA-256 digests.",
                ))),
        )
}

pub(crate) fn usage_note(p: Palette) -> Div {
    div().text_size(font_px(12.)).text_color(p.text_muted).child(tr(
        "We may collect anonymised usage data from your use of the launcher.",
    ))
}

pub(super) fn saves_alert(
    alert: AlertDialog,
    w: &SavesWarning,
    then: Option<&'static str>,
    p: Palette,
) -> AlertDialog {
    let note = w.message.clone().map(|m| {
        h_flex()
            .gap(px(10.))
            .items_start()
            .p(px(12.))
            .rounded(px(6.))
            .bg(p.elevated)
            .border_1()
            .border_color(p.border)
            .child(
                Icon::new(IconName::CircleAlert)
                    .size(px(15.))
                    .text_color(p.warning),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(font_px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text)
                            .child(w.name.clone()),
                    )
                    .child(div().text_size(font_px(13.)).text_color(p.text_muted).child(m)),
            )
    });
    alert.width(px(480.)).title(saves::TITLE).child(
        v_flex()
            .gap(px(12.))
            .child(
                div()
                    .text_size(font_px(13.))
                    .text_color(p.text)
                    .child(saves::BODY),
            )
            .children(note)
            .when_some(then, |d, t| {
                d.child(div().text_size(font_px(13.)).text_color(p.text_muted).child(t))
            }),
    )
}

pub(super) fn note_notification(note: &play_checks::Note) -> Notification {
    use play_checks::NoteLevel;
    let n = match note.level {
        NoteLevel::Info => Notification::info(note.body.clone()),
        NoteLevel::Warning => Notification::warning(note.body.clone()),
        NoteLevel::Error => Notification::error(note.body.clone()),
    };
    let n = if note.sticky { n.autohide(false) } else { n };
    n.title(note.title.clone())
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::{Root, WindowExt};
    use gpui_kit::{AppContext, Context, IntoElement, Render, TestAppContext, Window, div};
    use swofty_core::diagnostics::launch::{Cause, Failure};
    use swofty_core::saves::plain::inject::{self, Refused};

    use super::{ea_file_out_text, launch_headline, room_without_loader_text, show_restore_refused};

    #[test]
    fn a_rooms_stopped_start_says_what_the_cli_says() {
        for unsupported in [false, true] {
            let f = Failure::new(Cause::RoomWithoutLoader { unsupported });
            assert_eq!(room_without_loader_text(unsupported), f.text());
            assert_eq!(launch_headline(&f), f.headline());
        }
    }

    #[test]
    fn a_start_stopped_for_eas_file_says_what_the_cli_says() {
        for repair in [false, true] {
            let f = Failure::new(Cause::EaFileOut { repair });
            assert_eq!(ea_file_out_text(repair), f.text());
            assert_eq!(launch_headline(&f), f.headline());
        }
    }

    struct Page;

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    #[gpui_kit::test]
    fn a_refused_restore_is_shown_until_the_player_closes_it(cx: &mut TestAppContext) {
        let data = std::env::temp_dir().join(format!("swofty-restore-refused-{}", std::process::id()));
        std::fs::remove_dir_all(&data).ok();
        let plain = data.join("plain");
        inject::ask(&plain, 3, "gm_my_team", true, 50).unwrap();
        inject::refuse_restores(&data, &plain).unwrap();
        let refused = Refused::read(&data).unwrap();
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::ui::theme::init(cx);
            crate::app::dialog_keys::init(cx);
            cx.set_reduce_motion(true);
        });
        let (_, cx) = cx.add_window_view(|window, cx| {
            let page = cx.new(|_| Page);
            Root::new(page, window, cx)
        });
        let root = data.clone();
        cx.update(|window, cx| show_restore_refused(&refused, root, window, cx));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.update(|window, cx| window.has_active_dialog(cx)));
        assert_eq!(Refused::read(&data), Some(refused), "unread, it comes back");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(!cx.update(|window, cx| window.has_active_dialog(cx)));
        assert_eq!(Refused::read(&data), None);
        std::fs::remove_dir_all(&data).ok();
    }
}
