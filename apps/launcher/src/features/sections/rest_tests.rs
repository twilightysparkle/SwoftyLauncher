//! Each way to a page of a helper that was stopped for the game: the page is not there until it has been loaded
//! again, and loading it starts a new process.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Instant;

use gpui_kit::{AppContext, Entity, TestAppContext};
use swofty_core::manifest::MANIFEST_FILE;
use swofty_core::store::Store;

use super::{AddonViews, HostFrom, REST_AFTER, ViewsNeeds};
use crate::services::library::Library;
use crate::services::test_library::TestLibrary;
use crate::shell::host::{self as shell_host, reports_nothing};

struct Page {
    views: AddonViews,
    store: Store,
    library: Library,
    running: Option<bool>,
    open: Option<usize>,
}

impl shell_host::Host<AddonViews> for Page {
    fn split(&mut self) -> (&mut AddonViews, ViewsNeeds<'_>) {
        (
            &mut self.views,
            ViewsNeeds {
                from: HostFrom {
                    store: self.store.clone(),
                    install: None,
                    side: None,
                },
                library: &self.library,
                detected: true,
                running: self.running,
                open: self.open,
            },
        )
    }

    reports_nothing!();
}

/// Every view's subtitle is the process number of the helper that built it.
const SCRIPT: &str = r#"#!/bin/sh
read -r l; echo '{"id":0,"result":{"api":1}}'
n=0
while read -r l; do n=$((n+1)); echo "{\"id\":$n,\"result\":{\"subtitle\":\"$$\",\"body\":{\"blocks\":[]}}}"; done
"#;

const MANIFEST: &str = r#"{"schema_version":1,"id":"t.helper","name":"Helper","version":"1.0.0","author":"t",
    "compat":{"game":"f1_25"},
    "launcher":{"program":{"linux":"bin/helper","macos":"bin/helper"},
        "sections":[{"id":"one","title":"One","icon":"package"},{"id":"two","title":"Two","icon":"package"}]}}"#;

// Written by a process of its own, so no other test's fork holds it open for writing when it starts.
fn program(path: &Path) {
    let mut cat = Command::new("sh")
        .args(["-c", r#"cat > "$0""#])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(&mut cat.stdin.take().unwrap(), SCRIPT.as_bytes()).unwrap();
    assert!(cat.wait().unwrap().success());
}

fn page(cx: &mut TestAppContext, name: &str) -> (TestLibrary, Entity<Page>) {
    let data = TestLibrary::new(name)
        .addon("t.helper", "1.0.0")
        .profile("default", &["t.helper"]);
    let dir = data.store.addons_dir().join("t.helper");
    std::fs::write(dir.join(MANIFEST_FILE), MANIFEST).unwrap();
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    program(&dir.join("bin/helper"));
    let (store, library) = (data.store.clone(), data.read());
    let page = cx.new(|_| Page {
        views: AddonViews::default(),
        store,
        library,
        running: Some(false),
        open: None,
    });
    page.update(cx, AddonViews::refresh);
    cx.run_until_parked();
    (data, page)
}

/// The process numbers behind the two pages, None for one that is not loaded.
fn built_by(cx: &mut TestAppContext, page: &Entity<Page>) -> [Option<String>; 2] {
    page.read_with(cx, |p, _| {
        ["t.helper/one", "t.helper/two"].map(|key| match p.views.views.get(key) {
            Some(Ok(view)) => Some(view.subtitle.clone()),
            _ => None,
        })
    })
}

fn game_has_run_long_enough(cx: &mut TestAppContext, page: &Entity<Page>) {
    page.update(cx, |p, cx| {
        p.running = Some(true);
        p.views.game_since = Instant::now().checked_sub(REST_AFTER);
        AddonViews::live_poll(p, cx);
    });
    cx.run_until_parked();
}

/// What opening a page does: `go` always loads it, `open_page` (tabs, the addon's page, the tools list and links)
/// only one that is not loaded.
fn open(cx: &mut TestAppContext, page: &Entity<Page>, i: usize, always: bool) {
    page.update(cx, |p, cx| {
        p.open = Some(i);
        if always || !p.views.loaded(&p.library.sections[i]) {
            AddonViews::fetch(p, Some(i), cx);
        }
    });
    cx.run_until_parked();
}

#[gpui_kit::test]
fn open_page_and_go_load_a_stopped_helpers_pages_from_a_new_process(cx: &mut TestAppContext) {
    for always in [false, true] {
        let (_data, page) = page(cx, &format!("rest-open-{always}"));
        let [first, _] = built_by(cx, &page);
        assert!(first.is_some());
        game_has_run_long_enough(cx, &page);
        assert_eq!(built_by(cx, &page), [None, None], "nothing old is left to press");
        page.update(cx, AddonViews::refresh);
        cx.run_until_parked();
        assert_eq!(
            built_by(cx, &page),
            [None, None],
            "a refresh during the game starts nothing"
        );
        for i in [0, 1] {
            open(cx, &page, i, always);
            let now = built_by(cx, &page)[i].clone();
            assert!(now.is_some() && now != first);
        }
    }
}

#[gpui_kit::test]
fn the_pages_load_again_when_the_game_ends(cx: &mut TestAppContext) {
    let (_data, page) = page(cx, "rest-end");
    game_has_run_long_enough(cx, &page);
    page.update(cx, |p, cx| {
        p.running = None;
        AddonViews::live_poll(p, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        built_by(cx, &page),
        [None, None],
        "a covered window says nothing of the game"
    );
    page.update(cx, |p, cx| {
        p.running = Some(false);
        AddonViews::live_poll(p, cx);
    });
    cx.run_until_parked();
    assert!(built_by(cx, &page).iter().all(Option::is_some));
}

#[gpui_kit::test]
fn the_open_pages_helper_keeps_running(cx: &mut TestAppContext) {
    let (_data, page) = page(cx, "rest-kept");
    let before = built_by(cx, &page);
    page.update(cx, |p, _| p.open = Some(0));
    game_has_run_long_enough(cx, &page);
    assert_eq!(built_by(cx, &page), before);
}
