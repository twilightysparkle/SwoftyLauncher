//! Ad slots: native webviews over reserved rectangles of the window, from the
//! swofty-ads crate. The Windows host keeps them in this process; on Linux the
//! `swofty-ads` helper hosts them inside the window when it runs on X11.
//!
//! A slot is a [`canvas`] that reserves its unit's size and places the webview
//! over its bounds as it prepaints. [`Ads::sweep`], the last element the shell
//! paints, hides every slot that wasn't placed that frame, and every slot
//! while an overlay could be under one. Builds without `SWOFTY_ADS_URL` show
//! no slots.

use gpui_kit::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};
use swofty_ads::Consent;
use swofty_i18n::tr;

use crate::shell::notices::Notification;

/// How long the game runs before the slots close. A game that stops sooner,
/// such as one that crashes as it starts, leaves them as they were.
const RELEASE_AFTER: Duration = Duration::from_secs(30);

#[cfg(test)]
mod fake;
#[cfg(test)]
use fake::{Backend, Closing, Opener, View};
#[cfg(all(target_os = "linux", not(test)))]
mod linux;
#[cfg(all(target_os = "linux", not(test)))]
use linux::{Backend, Closing, Opener, View};
#[cfg(all(windows, not(test)))]
mod windows;
#[cfg(all(windows, not(test)))]
use windows::{Backend, Closing, Opener, View};
#[cfg(not(any(windows, target_os = "linux", test)))]
mod none;
#[cfg(not(any(windows, target_os = "linux", test)))]
use none::{Backend, Closing, Opener, View};
pub(crate) mod release;
mod stand_in;
mod ui;

pub(crate) use ui::AdVideo;

/// Where a slot sits. Each has its own webview, even two that show the same unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Unit {
    Home,
    Discover,
    Addon,
    Online,
    Video,
    /// RevIQ's consent form, which onboarding shows full size, or as much of it as is in view.
    Consent,
}

impl Unit {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Discover => "discover",
            Self::Addon => "addon",
            Self::Online => "online",
            Self::Video => "video",
            Self::Consent => "consent",
        }
    }

    /// The RevIQ unit the slot shows.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Home => "right-rail-1",
            Self::Discover | Self::Addon | Self::Online => "leaderboard-1",
            Self::Video => "video",
            Self::Consent => "consent",
        }
    }

    /// In CSS pixels, which match the window's logical pixels whatever the UI scale.
    pub(crate) fn size(self) -> Size<Pixels> {
        match self {
            Self::Home => size(px(300.), px(250.)),
            Self::Discover | Self::Addon | Self::Online => size(px(728.), px(90.)),
            Self::Video => size(px(400.), px(225.)),
            Self::Consent => size(px(680.), px(420.)),
        }
    }

    /// Whether the slot may show over just the part of its box that is in view. The consent page lays its form out
    /// in whatever size it gets, while an ad has a fixed size and hides when cut off.
    fn fits_view(self) -> bool {
        self == Self::Consent
    }
}

/// The least of the consent form worth showing: room for RevIQ's banner. Less than that hides it, as a cut-off ad does.
const SMALLEST_PART: Size<Pixels> = Size {
    width: px(280.),
    height: px(160.),
};

/// Why a backend shows no slots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Skip {
    /// Nothing the player can change: no WebView2, no X11 window, no helper.
    Quiet,
    /// The folder the slots keep their profile in can't be written.
    Unwritable,
}

/// What the player is told when the slots were skipped: only that Windows
/// won't let the launcher write their profile folder.
fn notice(skip: Skip, windows: bool) -> Option<Notification> {
    if !windows || skip != Skip::Unwritable {
        return None;
    }
    Some(
        Notification::warning(tr(
            "The launcher can't write its ad folder. Close it and open it again as administrator.",
        ))
        .title(tr("Ad folder can't be written"))
        .autohide(false)
        .action(tr("Restart as administrator"), |window, cx| {
            crate::dialogs::admin_needed::restart_elevated(None, window, cx)
        }),
    )
}

/// A slot's rectangle in physical pixels inside the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Area {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Area {
    pub(crate) fn of(bounds: Bounds<Pixels>, scale: f32) -> Self {
        let edge = |v: Pixels| (f32::from(v) * scale).round();
        let (left, top) = (edge(bounds.origin.x), edge(bounds.origin.y));
        let (right, bottom) = (
            edge(bounds.origin.x + bounds.size.width),
            edge(bounds.origin.y + bounds.size.height),
        );
        Self {
            x: left as i32,
            y: top as i32,
            width: (right - left).max(1.) as u32,
            height: (bottom - top).max(1.) as u32,
        }
    }
}

struct Placed {
    url: String,
    area: Area,
    scale: f32,
    shown: bool,
    painted: u64,
}

pub(crate) struct Host {
    base: String,
    backend: Backend,
    slots: HashMap<Unit, Placed>,
    frame: u64,
    covered: bool,
    paused: bool,
    game_since: Option<Instant>,
    consent: Option<Consent>,
}

impl Host {
    /// Shows `unit` over `bounds`. A slot that isn't open yet comes back as an
    /// [`Opener`] to run once this borrow is over: WebView2 pumps the window's
    /// messages while it starts, and the window may paint in between.
    /// A slot cut off by its container hides, since the webview can't be clipped, unless it
    /// [fits the view](Unit::fits_view).
    fn place(
        &mut self,
        unit: Unit,
        url: String,
        bounds: Bounds<Pixels>,
        clip: Bounds<Pixels>,
        scale: f32,
    ) -> Option<Opener> {
        let part = (!self.covered).then(|| shown_part(unit, bounds, clip)).flatten();
        let area = Area::of(part.unwrap_or(bounds), scale);
        let frame = self.frame;
        let covered = part.is_none();
        let slot = self.slots.entry(unit).or_insert_with(|| Placed {
            url: String::new(),
            area,
            scale,
            shown: false,
            painted: frame,
        });
        slot.painted = frame;
        if covered {
            if slot.shown {
                slot.shown = false;
                self.backend.hide(unit);
            }
            return None;
        }
        if slot.shown && slot.area == area && slot.url == url && slot.scale == scale {
            return None;
        }
        slot.area = area;
        slot.url = url;
        slot.scale = scale;
        slot.shown = true;
        self.backend.show(unit, &slot.url, area, scale)
    }

    fn sweep(&mut self) {
        for (unit, slot) in &mut self.slots {
            if slot.shown && slot.painted != self.frame {
                slot.shown = false;
                self.backend.hide(*unit);
            }
        }
        self.frame += 1;
    }

    fn opened(&mut self, unit: Unit, view: Option<View>) {
        if unit == Unit::Consent {
            crate::app::app_log::note(if view.is_some() {
                "the ad consent page opened"
            } else {
                "the ad consent page didn't open"
            });
        }
        self.backend.adopt(unit, view);
        match self.slots.get(&unit) {
            Some(slot) if slot.shown && !self.covered => {
                let (url, area, scale) = (slot.url.clone(), slot.area, slot.scale);
                let _ = self.backend.show(unit, &url, area, scale);
            }
            Some(_) => self.backend.hide(unit),
            None => {
                if let Some(closing) = self.backend.close(unit) {
                    closing.finish();
                }
            }
        }
    }

    fn close(&mut self, unit: Unit) {
        if self.slots.remove(&unit).is_some()
            && let Some(closing) = self.backend.close(unit)
        {
            closing.finish();
        }
    }

    fn release(&mut self) -> Vec<Closing> {
        let closing = self
            .slots
            .keys()
            .filter_map(|unit| self.backend.close(*unit))
            .collect();
        self.slots.clear();
        closing
    }
}

#[must_use]
struct Released {
    closing: Vec<Closing>,
    /// The open webviews before and after the slots were taken out.
    before: usize,
    left: usize,
}

impl Released {
    /// Returns the open webviews before and after, counting one that didn't close as still open.
    fn finish(self) -> (usize, usize) {
        let failed = self
            .closing
            .into_iter()
            .map(Closing::finish)
            .filter(|closed| !closed)
            .count();
        (self.before, self.left + failed)
    }
}

#[derive(Default)]
pub(crate) struct Ads {
    host: Option<Rc<RefCell<Host>>>,
    pub(crate) video: Option<crate::features::ads::AdVideo>,
    notice: Option<Notification>,
    /// See [`release`].
    background: bool,
}

impl Ads {
    /// `data` is where the slots keep their cookies.
    pub(crate) fn start(window: &Window, data: &Path) -> Self {
        let Some(base) = base_url() else {
            return Self::default();
        };
        let backend = match Backend::start(window, data) {
            Ok(backend) => backend,
            Err(skip) => {
                return Self {
                    host: None,
                    video: None,
                    notice: notice(skip, cfg!(windows)),
                    background: false,
                };
            }
        };
        crate::app::app_log::step("ad slots ready");
        let host = Rc::new(RefCell::new(Host {
            base,
            backend,
            slots: HashMap::new(),
            frame: 0,
            covered: false,
            paused: false,
            game_since: None,
            consent: None,
        }));
        Self {
            host: Some(host),
            video: None,
            notice: None,
            background: release::in_background(),
        }
    }

    /// What to tell the player about the slots, once.
    pub(crate) fn take_notice(&mut self) -> Option<Notification> {
        self.notice.take()
    }

    /// Off while paused, so pages lay out as if there were no ads.
    pub(crate) fn on(&self) -> bool {
        self.host.as_ref().is_some_and(|h| !h.borrow().paused)
    }

    /// Whether the game is running. Returns true as it starts, when
    /// [`Ads::release_for_game`] is due after [`RELEASE_AFTER`]. The
    /// slots open again once it has stopped.
    fn game(&self, running: bool, now: Instant) -> bool {
        let Some(host) = &self.host else { return false };
        let host = &mut *host.borrow_mut();
        match (running, host.game_since) {
            (true, None) => {
                host.game_since = Some(now);
                true
            }
            (false, Some(_)) => {
                host.game_since = None;
                host.paused = false;
                false
            }
            _ => false,
        }
    }

    /// Closes every slot's webview, freeing its memory, once the game has run
    /// for [`RELEASE_AFTER`]. Returns what it took out, or `None` when it
    /// didn't. Destroying a slot's window runs the launcher's own window
    /// procedure, which needs the app, so the caller finishes the [`Released`]
    /// once it is out of any app update.
    fn release_for_game(&self, now: Instant) -> Option<Released> {
        let host = self.host.as_ref()?;
        let host = &mut *host.borrow_mut();
        let long = host
            .game_since
            .is_some_and(|t| now.duration_since(t) >= RELEASE_AFTER);
        if !long || host.paused {
            return None;
        }
        let before = host.backend.open();
        let closing = host.release();
        host.paused = true;
        Some(Released {
            closing,
            before,
            left: host.backend.open(),
        })
    }

    /// At the start of the shell's render: whether an overlay could be over a slot.
    pub(crate) fn begin(&self, covered: bool) {
        if let Some(host) = &self.host {
            host.borrow_mut().covered = covered;
        }
    }

    /// The window moved: slots that live in their own windows follow it.
    pub(crate) fn moved(&self) {
        if let Some(host) = &self.host {
            let host = &mut *host.borrow_mut();
            let shown = host
                .slots
                .iter()
                .filter(|(_, s)| s.shown)
                .map(|(u, s)| (*u, s.area));
            host.backend.moved(shown);
        }
    }

    /// Whether the window's frames show, which they don't while it is minimised.
    pub(crate) fn window_visible(&self, visible: bool) {
        if let Some(host) = self.host.as_ref().filter(|_| self.background) {
            host.borrow_mut().backend.minimised(!visible);
        }
    }

    /// Reads what the consent page reported. Returns whether that changed.
    pub(crate) fn poll_consent(&self) -> bool {
        let Some(host) = &self.host else { return false };
        let host = &mut *host.borrow_mut();
        let mut changed = false;
        for event in host.backend.events() {
            if event.slot == Unit::Consent.key() && host.consent != Some(event.consent) {
                crate::app::app_log::note(&format!("the ad consent page reported {:?}", event.consent));
                host.consent = Some(event.consent);
                changed = true;
            }
        }
        changed
    }

    /// What the consent page last reported, `None` while it loads.
    pub(crate) fn consent(&self) -> Option<Consent> {
        self.host.as_ref().and_then(|h| h.borrow().consent)
    }

    /// Starts the consent form over, from a fresh page.
    pub(crate) fn restart_consent(&self) {
        if let Some(host) = &self.host {
            let host = &mut *host.borrow_mut();
            host.consent = None;
            host.close(Unit::Consent);
        }
    }

    /// Closes `unit`'s webview, freeing its memory.
    pub(crate) fn close(&self, unit: Unit) {
        if let Some(host) = &self.host {
            host.borrow_mut().close(unit);
        }
    }

    /// The reserved rectangle for `unit`, over which its webview shows, with
    /// `background` behind the ad while it loads.
    /// `uid` is the user's hashed email, which the page hands to RevIQ.
    pub(crate) fn slot(&self, unit: Unit, background: Hsla, uid: Option<&str>) -> Option<Canvas<()>> {
        let url = swofty_ads::slot_url(
            &self.host.as_ref()?.borrow().base,
            unit.name(),
            unit.key(),
            rgb_of(background),
            dev_placements(),
        );
        self.canvas(unit, swofty_ads::with_uid(url, uid), unit.size(), background)
    }

    /// RevIQ's consent form at `size`. `reopen` opens it over a stored answer.
    pub(crate) fn consent_form(
        &self,
        background: Hsla,
        reopen: bool,
        size: Size<Pixels>,
    ) -> Option<Canvas<()>> {
        let mut url = swofty_ads::consent_url(
            &self.host.as_ref()?.borrow().base,
            rgb_of(background),
            reopen,
            dev_placements(),
        );
        if let Some(country) = test_country() {
            url.push_str(&format!("&country={country}&rev-geo={country}"));
        }
        self.canvas(Unit::Consent, url, size, background)
    }

    fn canvas(&self, unit: Unit, url: String, size: Size<Pixels>, background: Hsla) -> Option<Canvas<()>> {
        if !self.on() {
            return None;
        }
        let host = Rc::downgrade(self.host.as_ref()?);
        Some(
            canvas(
                move |bounds, window, cx| {
                    let Some(strong) = host.upgrade() else { return };
                    let clip = window.content_mask().bounds;
                    let opener = strong
                        .borrow_mut()
                        .place(unit, url, bounds, clip, window.scale_factor());
                    if let Some(opener) = opener {
                        cx.spawn(async move |_| {
                            let view = opener.open();
                            if let Some(host) = host.upgrade() {
                                host.borrow_mut().opened(unit, view);
                            }
                        })
                        .detach();
                    }
                },
                |_, _, _, _| {},
            )
            .w(size.width)
            .h(size.height)
            .flex_shrink_0()
            .bg(background),
        )
    }

    /// The last element the shell paints; see the module docs.
    pub(crate) fn sweep(&self) -> Option<Canvas<()>> {
        let host = Rc::downgrade(self.host.as_ref()?);
        Some(
            canvas(
                |_, _, _| {},
                move |_, _, _, _| {
                    if let Some(host) = host.upgrade() {
                        host.borrow_mut().sweep();
                    }
                },
            )
            .absolute()
            .size_0(),
        )
    }
}

/// RevIQ's test placements, for debug builds unless `SWOFTY_ADS_DEV=0`, or any
/// build with `SWOFTY_ADS_DEV=1`.
fn dev_placements() -> bool {
    match std::env::var("SWOFTY_ADS_DEV").as_deref() {
        Ok("1") => true,
        Ok("0") => false,
        _ => cfg!(debug_assertions),
    }
}

/// `SWOFTY_ADS_COUNTRY=DE` makes the consent form act as if the player were in
/// that country, for testing.
fn test_country() -> Option<String> {
    std::env::var("SWOFTY_ADS_COUNTRY")
        .ok()
        .filter(|c| c.len() == 2 && c.bytes().all(|b| b.is_ascii_uppercase()))
}

fn base_url() -> Option<String> {
    if std::env::var_os("SWOFTY_ADS").is_some_and(|v| v == "0") {
        return None;
    }
    std::env::var("SWOFTY_ADS_URL")
        .ok()
        .or_else(|| option_env!("SWOFTY_ADS_URL").map(str::to_owned))
        .filter(|u| !u.trim().is_empty())
}

/// Creates `dir` and writes and removes a file in it, as a webview profile kept
/// there would.
fn writable(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let probe = dir.join(format!(".swofty-write-check-{}", std::process::id()));
    std::fs::File::create(&probe)?;
    std::fs::remove_file(&probe)
}

/// Where a slot shows inside `clip`: all of `bounds`, the part in view for a slot that [fits the view](Unit::fits_view),
/// or nowhere.
fn shown_part(unit: Unit, bounds: Bounds<Pixels>, clip: Bounds<Pixels>) -> Option<Bounds<Pixels>> {
    if inside(bounds, clip) {
        return Some(bounds);
    }
    let part = bounds.intersect(&clip);
    (unit.fits_view() && part.size.width >= SMALLEST_PART.width && part.size.height >= SMALLEST_PART.height)
        .then_some(part)
}

fn inside(bounds: Bounds<Pixels>, clip: Bounds<Pixels>) -> bool {
    let slack = px(0.5);
    bounds.left() + slack >= clip.left()
        && bounds.top() + slack >= clip.top()
        && bounds.right() <= clip.right() + slack
        && bounds.bottom() <= clip.bottom() + slack
}

fn rgb_of(colour: Hsla) -> [u8; 3] {
    let c = Rgba::from(colour);
    let byte = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
    [byte(c.r), byte(c.g), byte(c.b)]
}

#[cfg(test)]
mod tests {
    use super::{Ads, Area, Skip, Unit, inside, notice, rgb_of, shown_part, writable};
    use crate::shell::notices::Kind;
    use gpui_kit::{Bounds, Rgba, point, px, size};

    #[test]
    fn an_area_rounds_to_whole_physical_pixels() {
        let bounds = Bounds::new(point(px(10.3), px(20.5)), size(px(300.), px(250.)));
        assert_eq!(
            Area::of(bounds, 1.5),
            Area {
                x: 15,
                y: 31,
                width: 450,
                height: 375
            }
        );
    }

    #[test]
    fn a_slot_cut_off_by_its_container_is_not_inside_it() {
        let clip = Bounds::new(point(px(0.), px(0.)), size(px(800.), px(600.)));
        let slot = |y: f32| Bounds::new(point(px(100.), px(y)), size(px(300.), px(250.)));
        assert!(inside(slot(350.), clip));
        assert!(!inside(slot(351.), clip));
        assert!(!inside(slot(-10.), clip));
    }

    #[test]
    fn the_consent_form_shows_over_the_part_in_view_and_an_ad_hides() {
        let clip = Bounds::new(point(px(0.), px(34.)), size(px(960.), px(426.)));
        let form = Bounds::new(point(px(140.), px(210.)), size(px(680.), px(420.)));
        let part = shown_part(Unit::Consent, form, clip);
        assert_eq!(
            part,
            Some(Bounds::new(point(px(140.), px(210.)), size(px(680.), px(250.))))
        );
        assert_eq!(shown_part(Unit::Home, form, clip), None);
        let whole = Bounds::new(point(px(140.), px(40.)), size(px(680.), px(400.)));
        assert_eq!(shown_part(Unit::Consent, whole, clip), Some(whole));
        assert_eq!(shown_part(Unit::Home, whole, clip), Some(whole));
        let sliver = Bounds::new(point(px(140.), px(400.)), size(px(680.), px(420.)));
        assert_eq!(shown_part(Unit::Consent, sliver, clip), None);
    }

    #[test]
    fn a_folder_under_a_file_is_not_writable() {
        let root = std::env::temp_dir().join(format!("swofty-ads-writable-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("file");
        std::fs::write(&file, "x").unwrap();
        assert!(writable(&file.join("ads")).is_err());
        let ads = root.join("data/ads/EBWebView");
        writable(&ads).unwrap();
        assert_eq!(
            std::fs::read_dir(&ads).unwrap().count(),
            0,
            "the check leaves nothing behind"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[cfg(unix)]
    #[test]
    fn a_read_only_folder_is_not_writable() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("swofty-ads-read-only-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let locked = root.join("locked");
        std::fs::create_dir_all(&locked).unwrap();
        let lock =
            |mode: u32| std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(mode)).unwrap();
        lock(0o555);
        let root_writes = std::fs::write(locked.join("root"), "").is_ok();
        let child = writable(&locked.join("ads"));
        let itself = writable(&locked);
        lock(0o755);
        std::fs::remove_dir_all(&root).ok();
        if !root_writes {
            assert!(child.is_err());
            assert!(itself.is_err());
        }
    }

    #[test]
    fn only_an_unwritable_profile_on_windows_is_told_and_only_once() {
        assert!(notice(Skip::Quiet, true).is_none());
        assert!(notice(Skip::Unwritable, false).is_none());
        let told = notice(Skip::Unwritable, true).unwrap();
        assert_eq!(told.kind, Kind::Warning);
        assert!(told.sticky);
        assert!(told.message.contains("administrator"));
        let mut ads = Ads {
            host: None,
            video: None,
            notice: Some(told),
            background: false,
        };
        assert!(ads.take_notice().is_some());
        assert!(ads.take_notice().is_none());
        assert!(Ads::default().take_notice().is_none());
    }

    #[test]
    fn a_colour_turns_into_its_bytes() {
        assert_eq!(
            rgb_of(
                Rgba {
                    r: 1.,
                    g: 0.,
                    b: 0.5,
                    a: 1.
                }
                .into()
            ),
            [255, 0, 128]
        );
    }
}
