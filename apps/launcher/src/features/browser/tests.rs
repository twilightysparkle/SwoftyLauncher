use std::collections::{BTreeMap, HashMap, HashSet};

use swofty_core::catalog::requires::{Event, Plan, Step};
use swofty_core::catalog::{Addon, Stage, Update, Version};

use super::ACTIVITY_KEPT;
use super::detail::shown_versions;
use super::featured::{Strip, strip};
use super::host;
use super::jobs::{
    RetryAction, installed_version, requested_version_available, retry_action, riders, version_to_install,
};
use super::model::{Activity, Batch, Job, Op, Progress, Verb};
use super::state::Feed;
use super::updates::{
    due_updates, game_due, held_failure, less_kept, playing_in_place, registry_installed, takes_updates,
    updated_addons, updates_game, updates_line,
};
use crate::services::library::{AddonItem, Source};
use crate::services::test_library::TestLibrary;
use crate::ui::format;
use swofty_core::catalog::Trouble;

fn versions(list: &[&str]) -> Vec<Version> {
    list.iter()
        .map(|v| {
            serde_json::from_value(serde_json::json!({
                "version": v, "size": 0, "sha256": "", "url": ""
            }))
            .unwrap()
        })
        .collect()
}

fn shown(list: &[&str], installed: &str) -> usize {
    let all = versions(list);
    let refs: Vec<&Version> = all.iter().collect();
    shown_versions(&refs, &semver::Version::parse(installed).unwrap())
}

#[test]
fn shows_the_newer_versions_and_the_installed_one() {
    assert_eq!(shown(&["1.3.0", "1.2.0", "1.1.0", "1.0.0"], "1.1.0"), 3);
}

#[test]
fn shows_two_when_up_to_date() {
    assert_eq!(shown(&["1.2.0", "1.1.0", "1.0.0"], "1.2.0"), 2);
    assert_eq!(shown(&["1.2.0"], "1.2.0"), 1);
}

#[test]
fn an_unlisted_install_stops_at_the_versions_above_it() {
    assert_eq!(shown(&["1.3.0", "1.2.0", "1.0.0"], "1.1.0"), 2);
    assert_eq!(shown(&["1.3.0", "1.2.5", "1.2.0", "1.0.0"], "1.1.0"), 3);
    assert_eq!(shown(&["1.3.0", "1.2.0"], "2.0.0"), 2);
}

fn step(id: &str, size: u64) -> Step {
    let addon: Addon =
        serde_json::from_value(serde_json::json!({ "id": id, "name": format!("{id} name") })).unwrap();
    let version: Version = serde_json::from_value(serde_json::json!({
        "version": "1.0.0", "size": size, "sha256": "", "url": ""
    }))
    .unwrap();
    Step {
        addon,
        version,
        replaces: None,
    }
}

#[test]
fn queued_install_reports_partial_failure_and_retries_without_duplication() {
    use crate::services::download_queue::{Queue, State};
    use std::collections::BTreeSet;
    let mut queue = Queue::default();
    assert!(queue.enqueue("root".into(), "1.0.0", BTreeSet::new()));
    assert!(!queue.enqueue("root".into(), "2.0.0", BTreeSet::new()));
    assert_eq!(queue.start_next().as_deref(), Some("root"));
    let job = Job::new(100);
    let dependency: swofty_core::manifest::AddonManifest = serde_json::from_value(serde_json::json!({
        "schema_version": 1, "id": "dep", "name": "Dependency", "version": "1.0.0",
        "author": "test", "compat": {"game": "f1_25"}
    }))
    .unwrap();
    job.track("root", Event::Installed(&dependency));
    assert!(queue.finish("root", Err(job.failure("root failed"))));
    assert!(matches!(&queue.jobs()[0].state, State::Failed(message)
        if message.contains("root failed") && message.contains("Dependency 1.0.0")));
    assert!(queue.retry_at(0, "root"));
    assert_eq!(queue.jobs()[0].request, "1.0.0");
    assert!(matches!(queue.jobs()[0].state, State::Queued));
    assert_eq!(queue.start_next().as_deref(), Some("root"));
    assert!(queue.finish("root", Ok(())));
    assert_eq!(queue.pending(), 0);
    assert!(matches!(queue.jobs()[0].state, State::Completed));
}

#[test]
fn retry_action_distinguishes_original_and_current_versions() {
    let old = step("test.addon", 100);
    let mut addon = old.addon.clone();
    addon.versions = vec![old.version.clone()];
    assert_eq!(retry_action(Some(&addon), &old.version), RetryAction::Retry);
    addon.versions[0].yanked = true;
    assert_eq!(retry_action(Some(&addon), &old.version), RetryAction::Unavailable);
    let mut newer = old.version.clone();
    newer.version = "2.0.0".parse().unwrap();
    addon.versions.push(newer);
    assert_eq!(
        retry_action(Some(&addon), &old.version),
        RetryAction::RequestCurrent
    );
    assert_eq!(retry_action(None, &old.version), RetryAction::Unavailable);
}

#[test]
fn queued_version_must_remain_available_and_unchanged() {
    let requested = step("test.addon", 100);
    let mut addon = requested.addon.clone();
    addon.versions = vec![requested.version.clone()];
    assert!(requested_version_available(Some(&addon), &requested.version));
    assert!(!requested_version_available(None, &requested.version));
    addon.versions[0].yanked = true;
    assert!(!requested_version_available(Some(&addon), &requested.version));
    addon.versions[0].yanked = false;
    addon.versions[0].sha256 = "changed".into();
    assert!(!requested_version_available(Some(&addon), &requested.version));
    addon.versions[0] = requested.version.clone();
    addon.versions[0].launcher = Some(">=999.0.0".parse().unwrap());
    assert!(!requested_version_available(Some(&addon), &requested.version));
    let mut signed = requested.version.clone();
    signed.url = "https://x/d?expires=1&sig=a".into();
    addon.versions[0] = signed.clone();
    addon.versions[0].url = "https://x/d?expires=2&sig=b".into();
    assert!(requested_version_available(Some(&addon), &signed));
    addon.versions[0].url = "https://x/e?expires=2&sig=b".into();
    assert!(!requested_version_available(Some(&addon), &signed));
}

#[test]
fn tallies_every_download_of_an_install() {
    let (dep, root) = (step("dep", 300), step("root", 100));
    let job = Job::new(100);
    job.track("root", Event::Addon(&root.addon, &root.version));
    job.track("root", Event::Stage(Stage::Downloading(100)));
    let plan = Plan {
        steps: vec![dep.clone(), root.clone()],
    };
    job.track("root", Event::Planned(&plan));
    assert_eq!(job.also(), ["dep name 1.0.0"]);
    job.track("root", Event::Addon(&dep.addon, &dep.version));
    job.track("root", Event::Stage(Stage::Downloading(200)));
    assert_eq!(job.item().as_deref(), Some("dep name"));
    let Progress::Downloading { done, size, .. } = job.progress() else {
        panic!("still downloading");
    };
    assert_eq!((done, size), (300, 400));
    assert!(
        job.progress()
            .long(job.item().as_deref())
            .starts_with("Downloading dep name · ")
    );
    job.track("root", Event::Addon(&root.addon, &root.version));
    job.track("root", Event::Stage(Stage::Installing));
    assert_eq!(job.item(), None);
    assert_eq!(job.progress().long(None), "Installing…");
    job.track("root", Event::Stage(Stage::Waiting));
    assert_eq!(
        job.progress().long(None),
        "Waiting for F1 Manager's files to finish…"
    );
    job.track("root", Event::Stage(Stage::Installing));
    assert_eq!(job.progress().long(None), "Installing…");
}

#[test]
fn tracks_delta_update_checking_and_reduced_size() {
    let root = step("root", 5_000_000_000);
    let job = Job::new(5_000_000_000);
    job.track("root", Event::Addon(&root.addon, &root.version));
    job.track("root", Event::Stage(Stage::Checking));
    assert_eq!(job.progress(), Progress::Checking);
    assert_eq!(job.progress().short(), "Checking changes…");

    job.track(
        "root",
        Event::Stage(Stage::Delta {
            download: 700_000,
            full: 5_000_000_000,
        }),
    );
    job.track("root", Event::Stage(Stage::Downloading(350_000)));
    let Progress::Downloading { done, size, .. } = job.progress() else {
        panic!("expected Downloading after Delta");
    };
    assert_eq!((done, size), (350_000, 700_000));
    assert!((job.progress().fraction() - 0.5).abs() < 0.01);
}

#[test]
fn names_sizes_counts_and_hosts() {
    assert_eq!(host("https://api.f1.swofty.net"), "api.f1.swofty.net");
    assert_eq!(host("http://localhost:8471"), "localhost:8471");
    assert_eq!(format::size(512), "512 B");
    assert_eq!(format::size(1_892_759), "1.8 MB");
    assert_eq!(format::compact(999), "999");
    assert_eq!(format::compact(3412), "3.4k");
    assert_eq!(format::compact(41_000), "41k");
}

fn update(id: &str, to: &str) -> Update {
    Update {
        id: id.into(),
        name: id.into(),
        installed: semver::Version::new(1, 0, 0),
        to: serde_json::from_value(serde_json::json!({
            "version": to, "size": 1, "sha256": "", "url": ""
        }))
        .unwrap(),
    }
}

#[test]
fn only_addons_that_are_on_hold_up_play() {
    let updates = [update("on", "1.1.0"), update("off", "1.1.0")];
    let on = HashSet::from(["on"]);
    let due = due_updates(&updates, &on, &BTreeMap::new(), &BTreeMap::new());
    assert_eq!(due.iter().map(|u| u.id.as_str()).collect::<Vec<_>>(), ["on"]);
    assert!(due_updates(&updates, &HashSet::new(), &BTreeMap::new(), &BTreeMap::new()).is_empty());
}

fn installed(manifest: &str, enabled: bool) -> AddonItem {
    AddonItem {
        manifest: swofty_core::manifest::AddonManifest::parse(manifest).unwrap(),
        enabled,
        locked: false,
        icon: None,
        track: false,
        package: false,
        source: Source::Installed,
        left_out: Vec::new(),
    }
}

#[test]
fn a_shader_only_addon_takes_updates_without_a_switch() {
    let shader = r#"{"schema_version":1,"id":"t.look","name":"Look","version":"1.0.0","author":"t",
        "category":"shaders","compat":{"game":"f1_25"},"shaders":[{"config":"look.swfx"}]}"#;
    let plain = r#"{"schema_version":1,"id":"t.plain","name":"Plain","version":"1.0.0","author":"t",
        "compat":{"game":"f1_25"}}"#;
    let addons = [
        installed(shader, false),
        installed(plain, false),
        installed(plain, true),
    ];
    assert_eq!(addons.each_ref().map(takes_updates), [true, false, true]);
    let on: HashSet<&str> = addons[..2]
        .iter()
        .filter(|a| takes_updates(a))
        .map(|a| a.manifest.id.as_str())
        .collect();
    let updates = [update("t.look", "1.1.0"), update("t.plain", "1.1.0")];
    let due = due_updates(&updates, &on, &BTreeMap::new(), &BTreeMap::new());
    assert_eq!(due.iter().map(|u| u.id.as_str()).collect::<Vec<_>>(), ["t.look"]);
}

fn due_ids(addons: &[AddonItem], vanilla: bool, off_too: bool) -> Vec<String> {
    let updates = [update("t.on", "1.1.0"), update("t.off", "1.1.0")];
    let on = updated_addons(addons, vanilla, off_too);
    due_updates(&updates, &on, &BTreeMap::new(), &BTreeMap::new())
        .iter()
        .map(|u| u.id.clone())
        .collect()
}

fn on_and_off() -> [AddonItem; 2] {
    [
        installed(
            r#"{"schema_version":1,"id":"t.on","name":"On","version":"1.0.0","author":"t","compat":{"game":"f1_25"}}"#,
            true,
        ),
        installed(
            r#"{"schema_version":1,"id":"t.off","name":"Off","version":"1.0.0","author":"t","compat":{"game":"f1_25"}}"#,
            false,
        ),
    ]
}

#[test]
fn by_default_only_addons_that_are_on_are_updated() {
    let addons = on_and_off();
    let off_too = swofty_core::session::Config::default().update_off_addons;
    assert_eq!(due_ids(&addons, false, off_too), ["t.on"]);
    assert!(due_ids(&addons, true, off_too).is_empty());
}

#[test]
fn updating_turned_off_addons_offers_every_installed_addon() {
    let addons = on_and_off();
    assert_eq!(due_ids(&addons, false, true), ["t.on", "t.off"]);
    assert_eq!(due_ids(&addons, true, true), ["t.on", "t.off"]);
}

#[test]
fn a_successfully_updated_addon_is_not_reported_as_failed_during_refresh() {
    assert!(!held_failure(""));
    assert!(held_failure("network error"));
}

#[test]
fn failed_install_toast_title_names_the_addon() {
    assert_eq!(Verb::Install.failure_title("Foo", false), "Could not install Foo");
    assert_eq!(
        Verb::Update.failure_title("Foo", true),
        "Can't update Foo: missing requirements"
    );
}

#[test]
fn an_update_that_failed_at_that_version_is_skipped() {
    let updates = [update("on", "1.1.0")];
    let on = HashSet::from(["on"]);
    let mut held = BTreeMap::new();
    held.insert("on".to_owned(), (semver::Version::new(1, 1, 0), "x".to_owned()));
    assert!(due_updates(&updates, &on, &held, &BTreeMap::new()).is_empty());
    held.insert("on".to_owned(), (semver::Version::new(1, 0, 5), "x".to_owned()));
    assert_eq!(due_updates(&updates, &on, &held, &BTreeMap::new()).len(), 1);
}

#[test]
fn a_skipped_version_gives_play_back_until_the_next_one() {
    let updates = [update("on", "1.1.0"), update("other", "2.0.0")];
    let on = HashSet::from(["on", "other"]);
    let mut skipped = BTreeMap::new();
    skipped.insert("on".to_owned(), semver::Version::new(1, 1, 0));
    let due = due_updates(&updates, &on, &BTreeMap::new(), &skipped);
    assert_eq!(due.iter().map(|u| u.id.as_str()).collect::<Vec<_>>(), ["other"]);
    let newer = [update("on", "1.2.0")];
    assert_eq!(due_updates(&newer, &on, &BTreeMap::new(), &skipped).len(), 1);
}

#[test]
fn an_import_is_kept_separate_and_a_skipped_version_is_updated_from_the_addon_browser_page() {
    use super::model::Offer;
    use super::offer::{browser_offer, standing};
    let listed = listed_addon(serde_json::json!([
        {"version": "1.1.0", "size": 9, "sha256": "", "url": ""}
    ]));
    let v = |s: &str| semver::Version::parse(s).unwrap();
    let standing = || {
        standing(
            listed.offered(&swofty_core::updates::release::current_version()),
            Some(v("1.0.0")),
            || false,
        )
    };
    use crate::services::library::Source;
    assert_eq!(
        browser_offer(standing(), Some((Source::Installed, v("1.0.0"))), false),
        Offer::Update(v("1.0.0"), v("1.1.0"))
    );
    assert_eq!(
        browser_offer(standing(), Some((Source::Installed, v("1.0.0"))), true),
        Offer::UpdateHere(v("1.0.0"), v("1.1.0"))
    );
    assert_eq!(
        browser_offer(standing(), Some((Source::DbEditor, v("1.0.0"))), false),
        Offer::Update(v("1.0.0"), v("1.1.0"))
    );
    assert_eq!(
        browser_offer(standing(), Some((Source::Importer, v("1.0.0"))), false),
        Offer::Separate(v("1.0.0"))
    );
    assert_eq!(browser_offer(Offer::Install, None, false), Offer::Install);
}

fn tested_on(platforms: serde_json::Value) -> Addon {
    serde_json::from_value(serde_json::json!({
        "id": "a.b", "name": "B",
        "latest": { "version": "1.0.0", "size": 0, "sha256": "", "url": "", "platforms": platforms }
    }))
    .unwrap()
}

#[test]
fn platform_tags_name_each_listed_platform_or_not_tested() {
    use super::filters::Where;
    let tags = |platforms| Where::tags(tested_on(platforms).platforms());
    assert_eq!(tags(serde_json::json!([])), [Where::NotTested]);
    assert_eq!(tags(serde_json::json!(["steam"])), [Where::Steam]);
    assert_eq!(
        tags(serde_json::json!(["ea", "steam"])),
        [Where::Steam, Where::Ea]
    );
    assert_eq!(tags(serde_json::json!(["gog"])), [Where::NotTested]);
    assert_eq!(Where::ALL.map(Where::label), ["Steam", "EA", "Not tested"]);
}

fn listed_addon(versions: serde_json::Value) -> Addon {
    serde_json::from_value(serde_json::json!({
        "id": "twilight.bahrain-reverse", "name": "Bahrain Reverse", "author": "Twilight Sparkle",
        "publisher": {"id": "1", "name": "Twilighty Sparkle"}, "versions": versions
    }))
    .unwrap()
}

fn track_offer(addon: &Addon, installed: Option<&str>) -> super::model::Offer {
    let launcher = semver::Version::new(1, 9, 14);
    super::offer::standing(
        addon.offered(&launcher),
        installed.map(|v| semver::Version::parse(v).unwrap()),
        || false,
    )
}

#[test]
fn a_listed_track_that_is_not_installed_offers_its_download() {
    use super::model::Offer;
    use super::tracks::offers_track;
    let listed = listed_addon(serde_json::json!([
        {"version": "1.0.0", "size": 9, "sha256": "", "url": "", "launcher": ">=1.4.0"}
    ]));
    assert_eq!(track_offer(&listed, None), Offer::Install);
    assert!(offers_track(&track_offer(&listed, None)));
    assert!(!offers_track(&track_offer(&listed, Some("1.0.0"))));
    assert!(!offers_track(&track_offer(&listed, Some("0.9.0"))));
    let yanked = listed_addon(serde_json::json!([
        {"version": "1.0.0", "size": 9, "sha256": "", "url": "", "yanked": true}
    ]));
    assert_eq!(track_offer(&yanked, None), Offer::TooOld);
    assert!(!offers_track(&track_offer(&yanked, None)));
    let too_new = listed_addon(serde_json::json!([
        {"version": "1.0.0", "size": 9, "sha256": "", "url": "", "launcher": ">=9.0.0"}
    ]));
    assert!(!offers_track(&track_offer(&too_new, None)));
    for busy in [
        Offer::Queued,
        Offer::Failed,
        Offer::Blocked,
        Offer::Working(Progress::Verifying),
    ] {
        assert!(offers_track(&busy), "{busy:?}");
    }
}

#[test]
fn a_byline_names_the_author_and_the_addon_when_that_tells_tracks_apart() {
    use super::tracks::byline_text;
    use swofty_core::online::timetrial::boards::Byline;
    let byline = |author: Option<&str>, addon: Option<&str>| Byline {
        author: author.map(str::to_owned),
        addon: addon.map(str::to_owned),
    };
    assert_eq!(
        byline_text(&byline(Some("Twilighty Sparkle"), None)),
        "by Twilighty Sparkle"
    );
    assert_eq!(
        byline_text(&byline(Some("ashton"), Some("mod.lgsgp"))),
        "by ashton \u{b7} mod.lgsgp"
    );
    assert_eq!(byline_text(&byline(None, Some("mod.suzuka24"))), "mod.suzuka24");
    assert_eq!(
        listed_addon(serde_json::json!([])).author_name(),
        "Twilighty Sparkle"
    );
}

fn activity(n: usize) -> Activity {
    Activity {
        at: std::time::SystemTime::UNIX_EPOCH,
        op: Op::Catalog,
        ok: true,
        title: format!("fetch {n}"),
        detail: String::new(),
        took: std::time::Duration::ZERO,
    }
}

#[test]
fn a_catalog_fetch_runs_once_at_a_time() {
    let mut feed = Feed::default();
    assert!(feed.begin_fetch());
    assert!(!feed.begin_fetch());
    feed.fetched(None, true);
    assert!(!feed.fetching);
    assert!(feed.begin_fetch());
}

#[test]
fn a_fetch_wanted_during_another_follows_it_once() {
    let mut feed = Feed::default();
    assert!(feed.want_fetch(), "nothing under way");
    assert!(feed.begin_fetch());
    assert!(!feed.want_fetch());
    assert!(!feed.want_fetch());
    feed.fetched(None, true);
    assert!(feed.take_again());
    assert!(!feed.take_again());
    feed.begin_fetch();
    feed.want_fetch();
    feed.leave_game();
    assert!(!feed.take_again());
}

#[test]
fn the_author_filter_keeps_an_addon_for_its_second_publisher() {
    let a = listed_addon(serde_json::json!([]));
    let mut shared = a.clone();
    let publisher = |id: &str| swofty_core::catalog::Publisher {
        id: id.into(),
        name: id.into(),
        avatar: None,
    };
    shared.publisher = Some(publisher("1"));
    shared.publishers = vec![publisher("1"), publisher("2")];
    assert!(super::filters::by_author(&shared, "1"));
    assert!(super::filters::by_author(&shared, "2"));
    assert!(!super::filters::by_author(&shared, "3"));
}

#[test]
fn a_fetched_catalog_is_live_and_saved() {
    let mut feed = Feed::default();
    feed.begin_fetch();
    feed.fetched(None, true);
    assert!(feed.live && feed.saved);
    assert!(feed.checked.is_some() && feed.fetched_at.is_some());
    assert!(feed.trouble.is_none());
}

#[test]
fn a_failed_fetch_keeps_the_catalog_saved_before() {
    let mut feed = Feed {
        saved: true,
        ..Feed::default()
    };
    feed.begin_fetch();
    feed.fetched(Some(Trouble::Offline("no route".into())), false);
    assert!(feed.saved && !feed.live);
    assert!(feed.fetched_at.is_none());
    assert!(matches!(feed.trouble, Some(Trouble::Offline(_))));
    assert!(feed.checked.is_some());
}

#[test]
fn a_star_sync_asked_for_while_one_runs_runs_once_more_after_it() {
    let mut feed = Feed::default();
    assert!(feed.begin_sync());
    assert!(!feed.begin_sync());
    assert!(!feed.begin_sync());
    assert!(feed.synced());
    assert!(!feed.syncing);
    assert!(feed.begin_sync());
    assert!(!feed.synced());
}

#[test]
fn only_the_last_star_click_starts_a_sync() {
    let mut feed = Feed::default();
    let first = feed.next_star();
    let second = feed.next_star();
    assert!(!feed.settled(first));
    assert!(feed.settled(second));
}

#[test]
fn the_activity_list_keeps_the_newest_first_and_drops_the_oldest() {
    let mut feed = Feed::default();
    for n in 0..ACTIVITY_KEPT + 3 {
        feed.note(activity(n));
    }
    assert_eq!(feed.activity.len(), ACTIVITY_KEPT);
    assert_eq!(feed.activity[0].title, format!("fetch {}", ACTIVITY_KEPT + 2));
    assert_eq!(feed.activity.back().unwrap().title, "fetch 3");
}

#[test]
fn an_install_brings_only_the_requirements_no_other_install_is_bringing() {
    let working: HashMap<String, Job> = [("t.lib".to_owned(), Job::new(0))].into();
    let batch = Batch {
        left: ["t.queued".to_owned()].into(),
        ..Batch::default()
    };
    let preview = vec!["t.lib".to_owned(), "t.queued".to_owned(), "t.new".to_owned()];
    assert_eq!(riders(preview.clone(), &working, Some(&batch)), ["t.new"]);
    assert_eq!(
        riders(preview, &HashMap::new(), None),
        ["t.lib", "t.queued", "t.new"]
    );
}

#[test]
fn the_installed_version_comes_from_the_library() {
    let library = TestLibrary::new("browser-installed")
        .addon("t.mine", "1.4.2")
        .profile("Main", &["t.mine"])
        .read();
    assert_eq!(
        installed_version(&library, "t.mine"),
        Some(semver::Version::new(1, 4, 2))
    );
    assert_eq!(installed_version(&library, "t.other"), None);
}

#[test]
fn a_reinstall_for_a_room_keeps_the_installed_version() {
    let addon: Addon = serde_json::from_value(serde_json::json!({
        "id": "t.season",
        "name": "Season",
        "versions": versions(&["1.1.0", "1.0.0"]),
    }))
    .unwrap();
    let launcher = swofty_core::updates::release::current_version();
    let pick = |keep: Option<&str>| {
        let keep = keep.map(|v| semver::Version::parse(v).unwrap());
        version_to_install(&addon, keep.as_ref(), &launcher).map(|v| v.version.to_string())
    };
    assert_eq!(pick(None).as_deref(), Some("1.1.0"));
    assert_eq!(pick(Some("1.0.0")).as_deref(), Some("1.0.0"));
    assert_eq!(pick(Some("0.9.0")), None);
}

#[test]
fn the_room_addons_take_the_place_of_the_last_ones_and_leave_the_catalogs() {
    use super::state::with_room_addons;
    let listed = |id: &str, only: bool| -> Addon {
        serde_json::from_value(serde_json::json!({ "id": id, "name": id, "coop_only": only })).unwrap()
    };
    let mut addons = vec![listed("a.public", false), listed("a.old-room", true)];
    with_room_addons(
        &mut addons,
        vec![listed("a.editor", false), listed("a.public", true)],
    );
    let ids: Vec<(&str, bool)> = addons.iter().map(|a| (a.id.as_str(), a.coop_only)).collect();
    assert_eq!(ids, [("a.public", false), ("a.editor", true)]);
    with_room_addons(&mut addons, Vec::new());
    assert_eq!(addons.len(), 1);
}

#[test]
fn the_browser_leaves_out_the_addon_a_kind_of_career_brings() {
    use swofty_core::online::multiplayer::client::RoomListing;
    use swofty_core::online::multiplayer::types::F1_2026_ADDON;
    let listed = |id: &str| -> Addon {
        serde_json::from_value(serde_json::json!({ "id": id, "name": id, "coop_only": true })).unwrap()
    };
    let shown = super::sync::browsable(RoomListing {
        addons: vec![listed(F1_2026_ADDON), listed("swofty.coop-career-editor")],
        marked: ["swofty.swofty-seasons-2008".to_owned()].into(),
    });
    assert_eq!(shown.addons.len(), 1);
    assert_eq!(shown.addons[0].id, "swofty.coop-career-editor");
    assert!(shown.marked.contains("swofty.swofty-seasons-2008"));
}

fn listed(id: &str, month: u64, updated: &str, created: &str) -> Addon {
    serde_json::from_value(serde_json::json!({
        "id": id, "name": id, "downloads_30d": month, "updated_at": updated, "created_at": created
    }))
    .unwrap()
}

fn names(addons: &[Addon], picked: &[usize]) -> Vec<String> {
    picked.iter().map(|&i| addons[i].id.clone()).collect()
}

#[test]
fn trending_puts_the_months_most_downloaded_first() {
    let addons: Vec<Addon> = (0..20)
        .map(|i| listed(&format!("a{i:02}"), if i == 19 { 0 } else { 100 + i }, "", ""))
        .collect();
    let shown: Vec<usize> = (0..addons.len()).filter(|&i| i != 18).collect();
    let trending = names(&addons, &strip(&addons, &shown, Strip::Trending));
    assert_eq!(trending.first().map(String::as_str), Some("a17"));
    assert_eq!(trending.len(), 18);
    assert!(
        !trending.contains(&"a19".to_owned()),
        "nothing downloaded this month"
    );
    assert!(!trending.contains(&"a18".to_owned()), "only what Discover lists");
}

#[test]
fn the_landing_rows_put_the_latest_first() {
    let addons = vec![
        listed("old", 1, "2026-01-02T00:00:00Z", "2025-01-01T00:00:00Z"),
        listed("fresh", 1, "2026-12-10T00:00:00Z", "2026-03-01T00:00:00Z"),
        listed("newest", 1, "2026-06-01T00:00:00Z", "2026-12-01T00:00:00Z"),
    ];
    let shown = [0, 1, 2];
    assert_eq!(
        names(&addons, &strip(&addons, &shown, Strip::Updated)),
        ["fresh", "newest", "old"]
    );
    assert_eq!(
        names(&addons, &strip(&addons, &shown, Strip::New)),
        ["newest", "fresh", "old"]
    );
}

#[test]
fn the_new_row_shows_two_of_each_publisher_and_a_category_row_its_own() {
    let by = |id: &str, publisher: &str, category: &str, created: &str| -> Addon {
        serde_json::from_value(serde_json::json!({
            "id": id, "name": id, "category": category, "created_at": created,
            "publisher": { "id": publisher, "name": publisher }
        }))
        .unwrap()
    };
    let addons = vec![
        by("a1", "a", "tracks", "2026-05-01T00:00:00Z"),
        by("a2", "a", "cars", "2026-04-01T00:00:00Z"),
        by("a3", "a", "tracks", "2026-03-01T00:00:00Z"),
        by("b1", "b", "tracks", "2026-02-01T00:00:00Z"),
    ];
    let shown = [0, 1, 2, 3];
    assert_eq!(
        names(&addons, &strip(&addons, &shown, Strip::New)),
        ["a1", "a2", "b1"]
    );
    let tracks = Strip::Category(Some(Some(swofty_core::manifest::Category::Tracks)));
    assert_eq!(
        names(&addons, &strip(&addons, &shown, tracks)),
        ["a1", "a3", "b1"]
    );
}

#[test]
fn the_bell_counts_each_games_addon_updates() {
    use swofty_core::game::GameId::{F1_25, F1Manager24};
    assert_eq!(updates_line(&[], F1_25), None);
    assert_eq!(
        updates_line(&[(F1_25, 1)], F1_25).as_deref(),
        Some("1 addon update available")
    );
    assert_eq!(
        updates_line(&[(F1Manager24, 2)], F1Manager24).as_deref(),
        Some("2 addon updates available"),
        "only the game on screen: the usual sentence"
    );
    assert_eq!(
        updates_line(&[(F1Manager24, 1)], F1_25).as_deref(),
        Some("1 addon update: F1 Manager 2024 1")
    );
    assert_eq!(
        updates_line(&[(F1_25, 2), (F1Manager24, 1)], F1_25).as_deref(),
        Some("3 addon updates: F1 25 2, F1 Manager 2024 1")
    );
}

#[test]
fn the_bell_opens_the_game_on_screen_first_else_the_first_with_updates() {
    use swofty_core::game::GameId::{F1_25, F1Manager24, Overcooked2};
    let both = [(F1_25, 2), (F1Manager24, 1)];
    assert_eq!(updates_game(&both, F1Manager24), Some(F1Manager24));
    assert_eq!(updates_game(&both, F1_25), Some(F1_25));
    assert_eq!(updates_game(&both, Overcooked2), Some(F1_25));
    assert_eq!(updates_game(&[(F1Manager24, 1)], F1_25), Some(F1Manager24));
    assert_eq!(updates_game(&[], F1_25), None);
}

#[test]
fn only_registry_addons_are_checked_for_updates_elsewhere() {
    let plain = r#"{"schema_version":1,"id":"t.plain","name":"Plain","version":"1.0.0","author":"t",
        "compat":{"game":"f1_25"}}"#;
    let shipped = AddonItem {
        source: Source::Builtin,
        ..installed(plain, true)
    };
    let imported = AddonItem {
        source: Source::Importer,
        ..installed(plain, true)
    };
    assert!(
        registry_installed(&[shipped, imported]).is_empty(),
        "nothing to check"
    );
    let ids: Vec<String> = registry_installed(&[installed(plain, false)])
        .into_iter()
        .map(|m| m.id)
        .collect();
    assert_eq!(ids, ["t.plain"], "turned off still counts as installed");
}

fn update_all(game: swofty_core::game::GameId, vanilla: bool, off_too: bool) -> Vec<String> {
    let mut library = crate::services::library::Library::of_game(game.id(), on_and_off().into());
    if vanilla {
        library.profile = swofty_core::profile::Profile::vanilla();
    }
    let updates = [
        update("t.on", "1.1.0"),
        update("t.off", "1.1.0"),
        update("t.gone", "1.1.0"),
    ];
    game_due(
        game,
        &library,
        &updates,
        &BTreeMap::new(),
        &BTreeMap::new(),
        off_too,
    )
    .iter()
    .map(|u| u.id.clone())
    .collect()
}

#[test]
fn f1_25s_update_all_takes_what_its_play_bar_offers() {
    use swofty_core::game::GameId::F1_25;
    assert_eq!(update_all(F1_25, false, false), ["t.on"]);
    assert_eq!(update_all(F1_25, false, true), ["t.on", "t.off"]);
    assert!(update_all(F1_25, true, false).is_empty());
}

#[test]
fn overcooked_2s_update_all_takes_every_row_that_offers_update() {
    use swofty_core::game::GameId::Overcooked2;
    assert_eq!(
        update_all(Overcooked2, false, false),
        ["t.on", "t.off"],
        "a turned-off addon's row offers Update too; an addon it doesn't list has no row"
    );
    assert!(
        update_all(Overcooked2, true, true).is_empty(),
        "no rows offer Update in vanilla"
    );
}

#[test]
fn f1_manager_24s_update_all_takes_every_row_that_offers_update() {
    use swofty_core::game::GameId::F1Manager24;
    assert_eq!(update_all(F1Manager24, false, false), ["t.on", "t.off"]);
    assert_eq!(update_all(F1Manager24, false, true), ["t.on", "t.off"]);
    assert!(update_all(F1Manager24, true, false).is_empty());
}

#[test]
fn an_addon_the_room_keeps_offers_no_update_until_the_player_leaves() {
    let updates = [update("t.room", "1.1.0"), update("t.own", "1.1.0")];
    let ids = |due: Vec<&Update>| due.iter().map(|u| u.id.clone()).collect::<Vec<_>>();
    let due = || updates.iter().collect::<Vec<_>>();
    assert_eq!(ids(less_kept(due(), |id| id == "t.room")), ["t.own"]);
    assert_eq!(ids(less_kept(due(), |_| false)), ["t.room", "t.own"]);
}

#[test]
fn f1_manager_launch_requires_enabled_addon_updates() {
    use super::updates::manager_due;
    let mut addons = on_and_off();
    addons[0].track = true;
    let mut library = crate::services::library::Library::of_game("f1_manager_24", addons.into());
    let updates = [
        update("t.on", "1.1.0"),
        update("t.off", "1.1.0"),
        update("t.gone", "1.1.0"),
    ];
    let due = manager_due(&library, &updates);
    assert_eq!(due.iter().map(|u| u.id.as_str()).collect::<Vec<_>>(), ["t.on"]);

    library.profile = swofty_core::profile::Profile::vanilla();
    assert!(manager_due(&library, &updates).is_empty());
}

#[test]
fn only_a_game_that_plays_its_addons_from_the_store_holds_their_updates_while_it_runs() {
    use swofty_core::game::GameId::{F1Manager24, Overcooked2};
    let in_place = |game| {
        swofty_core::games::def(game)
            .addons
            .is_some_and(|a| a.loads_in_place())
    };
    assert!(
        in_place(Overcooked2),
        "Overcooked 2 loads the addon assemblies from the store"
    );
    assert!(
        !in_place(F1Manager24),
        "F1 Manager 2024 plays the copies Play put in its folder"
    );
    assert_eq!(
        playing_in_place("Overcooked 2", in_place(Overcooked2), true),
        Some("Overcooked 2")
    );
    assert_eq!(
        playing_in_place("Overcooked 2", in_place(Overcooked2), false),
        None
    );
    assert_eq!(
        playing_in_place("F1 Manager 2024", in_place(F1Manager24), true),
        None
    );
    assert_eq!(
        super::jobs::close_to_update("Overcooked 2"),
        "Close Overcooked 2 before updating addons."
    );
}

fn in_category(id: &str, category: serde_json::Value) -> Addon {
    serde_json::from_value(serde_json::json!({ "id": id, "name": id, "category": category })).unwrap()
}

fn tab_names(tabs: &[super::filters::Tab]) -> Vec<&'static str> {
    tabs.iter().copied().map(super::filters::tab_label).collect()
}

#[test]
fn f1_manager_discover_is_typed_with_its_own_categories_and_platforms() {
    use super::filters::{Where, shelves};
    use swofty_core::game::GameId::{F1_25, F1Manager24, Overcooked2};
    let discover = |g| swofty_core::games::def(g).discover;
    assert!(!discover(F1Manager24).categories.is_empty());
    assert!(!discover(F1_25).categories.is_empty());
    assert!(discover(Overcooked2).categories.is_empty());
    assert_eq!(
        tab_names(&shelves(F1Manager24, &[])),
        [
            "Seasons", "Tracks", "Cars", "Helmets", "Career", "Utility", "Other"
        ]
    );
    assert!(Where::offered(F1Manager24).is_empty());
    assert!(discover(F1Manager24).platforms.is_empty());
    assert!(!discover(F1Manager24).code);
}

#[test]
fn a_loaded_catalog_shows_only_the_categories_it_has_addons_in() {
    use super::filters::shelves;
    use swofty_core::game::GameId::F1Manager24;
    let catalog = [
        in_category("a", serde_json::json!("tracks")),
        in_category("b", serde_json::json!("tracks")),
        in_category("c", serde_json::json!("utility")),
        in_category("d", serde_json::json!("gameplay")),
    ];
    assert_eq!(
        tab_names(&shelves(F1Manager24, &catalog)),
        ["Tracks", "Utility", "Other"]
    );
    let tracks = [in_category("a", serde_json::json!("tracks"))];
    assert_eq!(tab_names(&shelves(F1Manager24, &tracks)), ["Tracks"]);
}

#[test]
fn f1_25_discover_keeps_every_category_and_platform() {
    use super::filters::{Where, shelves};
    use swofty_core::game::GameId::F1_25;
    let all = [
        "Seasons",
        "Tracks",
        "Cars",
        "Helmets",
        "Shaders",
        "Career",
        "AI",
        "Performance",
        "Utility",
        "Other",
    ];
    assert_eq!(tab_names(&shelves(F1_25, &[])), all);
    let catalog: Vec<Addon> = swofty_core::manifest::Category::ALL
        .iter()
        .map(|c| in_category(c.label(), serde_json::json!(c.label().to_lowercase())))
        .chain([in_category("none", serde_json::Value::Null)])
        .collect();
    assert_eq!(tab_names(&shelves(F1_25, &catalog)), all);
    assert_eq!(Where::offered(F1_25), Where::ALL);
    assert!(swofty_core::games::def(F1_25).discover.code);
}

#[test]
fn switching_games_discards_old_replies_even_after_switching_back() {
    let mut feed = Feed::default();
    let first = feed.visit();
    assert!(feed.begin_fetch());
    assert!(feed.begin_pictures());
    assert!(!feed.begin_pictures());
    assert!(feed.begin_sync());
    assert!(feed.current(&first));
    assert!(!Feed::default().current(&first));
    feed.leave_game();
    assert!(!feed.current(&first));
    assert!(feed.begin_fetch());
    assert!(feed.begin_pictures());
    assert!(feed.begin_sync());
    assert!(feed.current(&feed.visit()));
}

#[test]
fn the_catalogs_pictures_are_asked_for_once_in_batches_with_the_icons_first() {
    use std::collections::BTreeSet;

    use super::sync::{Picture, next_pictures};

    let addon = |id: &str, icon: &str, coop: bool| {
        let mut a = in_category(id, serde_json::Value::Null);
        a.icon = Some(icon.to_owned());
        a.coop_only = coop;
        a
    };
    let creators = vec![
        serde_json::from_value(serde_json::json!({ "id": "c", "avatar": "https://x/face" })).unwrap(),
        serde_json::from_value(serde_json::json!({ "id": "d", "avatar": "file:///etc/passwd" })).unwrap(),
    ];
    let addons = [
        addon("a", "https://x/a", false),
        addon("b", "https://x/a", false),
        addon("room", "https://x/room", true),
    ];
    let none = BTreeSet::new();
    let icon = Picture::Icon("https://x/a".into());
    let room = Picture::RoomIcon("https://x/room".into());
    let face = Picture::Avatar("https://x/face".into());
    assert_eq!(
        next_pictures(&addons, &creators, true, &none),
        [icon.clone(), room, face.clone()]
    );
    assert_eq!(
        next_pictures(&addons, &creators, false, &none),
        [icon, face.clone()]
    );
    let asked = BTreeSet::from(["https://x/a".to_owned()]);
    assert_eq!(next_pictures(&addons, &creators, false, &asked), [face]);

    let many: Vec<Addon> = (0..40)
        .map(|n| addon("m", &format!("https://x/{n}"), false))
        .collect();
    let mut asked = BTreeSet::new();
    let mut turns = 0;
    loop {
        let next = next_pictures(&many, &[], false, &asked);
        if next.is_empty() {
            break;
        }
        assert!(next.len() <= 12);
        asked.extend(next.iter().map(|p| p.url().to_owned()));
        turns += 1;
    }
    assert_eq!((asked.len(), turns), (40, 4));
}
