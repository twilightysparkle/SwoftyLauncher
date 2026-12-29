use super::*;
use std::process::{Child, Command, Stdio};

const CHILD: &str = "SWOFTY_TEST_ONE_LAUNCHER";
const SHORT: Duration = Duration::from_millis(400);
const LONG: Duration = Duration::from_secs(20);

fn tmp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("swofty-one-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(dir.join("data")).unwrap();
    dir
}

fn first(data: &Path) -> OneLauncher {
    match OneLauncher::start(data, None, SHORT) {
        Start::First(one) => one,
        other => panic!("{other:?}"),
    }
}

fn answer(one: &OneLauncher) -> String {
    let until = Instant::now() + LONG;
    loop {
        if let Some(page) = one.asked() {
            return page;
        }
        assert!(Instant::now() < until, "no request came");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Not a test of its own: the launcher another test starts and kills.
#[test]
fn child_that_holds_the_lock() {
    let Some(data) = std::env::var_os(CHILD) else {
        return;
    };
    let _one = first(Path::new(&data));
    std::fs::write(Path::new(&data).join("up"), "").unwrap();
    std::thread::sleep(Duration::from_secs(60));
}

fn other_process(data: &Path) -> Child {
    std::fs::create_dir_all(data).unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "platform::one_launcher::tests::child_that_holds_the_lock",
        ])
        .env(CHILD, data)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let until = Instant::now() + LONG;
    while !data.join("up").is_file() {
        assert!(Instant::now() < until, "the other process never got the lock");
        std::thread::sleep(Duration::from_millis(10));
    }
    child
}

#[test]
fn a_second_start_brings_the_first_to_the_front_and_opens_its_page() {
    let root = tmp("second");
    let data = root.join("data");
    let one = first(&data);
    assert_eq!(one.asked(), None);
    for page in [None, Some("join:F1-ABC123")] {
        let at = data.clone();
        let second = std::thread::spawn(move || OneLauncher::start(&at, page, LONG));
        assert_eq!(answer(&one), page.unwrap_or_default());
        assert!(matches!(second.join().unwrap(), Start::Shown));
        assert_eq!(one.asked(), None, "each request counts once");
    }
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn an_open_launcher_that_does_not_answer_is_said_to_be_silent() {
    let root = tmp("silent");
    let data = root.join("data");
    let one = first(&data);
    assert!(matches!(OneLauncher::start(&data, None, SHORT), Start::Silent));
    assert_eq!(one.asked(), None, "a request given up on is taken back");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_launcher_that_crashed_leaves_nothing_in_the_way() {
    let root = tmp("crash");
    let data = root.join("data");
    let mut other = other_process(&data);
    assert!(matches!(OneLauncher::start(&data, None, SHORT), Start::Silent));
    other.kill().unwrap();
    other.wait().unwrap();
    let one = match OneLauncher::start(&data, None, LONG) {
        Start::First(one) => one,
        other => panic!("{other:?}"),
    };
    drop(one);
    drop(first(&data));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_request_from_before_is_not_answered_by_the_next_launcher() {
    let root = tmp("old-request");
    let data = root.join("data");
    let one = first(&data);
    one.ask_for(Some("settings")).unwrap();
    drop(one);
    assert_eq!(first(&data).asked(), None);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_request_that_could_not_be_written_at_first_is_written_later() {
    let root = tmp("late-request");
    let data = root.join("data");
    let one = first(&data);
    // Nothing can be renamed over a folder that has something in it.
    std::fs::create_dir_all(one.ask.join("in-the-way")).unwrap();
    let at = data.clone();
    let second = std::thread::spawn(move || OneLauncher::start(&at, Some("addons"), LONG));
    std::thread::sleep(SHORT);
    std::fs::remove_dir_all(&one.ask).unwrap();
    assert_eq!(answer(&one), "addons");
    assert!(matches!(second.join().unwrap(), Start::Shown));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn the_page_of_another_waiting_start_is_kept() {
    let root = tmp("two-wait");
    let data = root.join("data");
    let mut other = other_process(&root.join("other"));
    let one = OneLauncher::at(&data);
    std::fs::write(&one.ask, format!("{}\nsettings", other.id())).unwrap();
    one.ask_for(None).unwrap();
    let next = first(&data);
    assert_eq!(next.asked().as_deref(), Some("settings"));
    std::fs::write(&one.ask, format!("{}\nsettings", other.id())).unwrap();
    drop(next);
    other.kill().unwrap();
    other.wait().unwrap();
    assert_eq!(first(&data).asked(), None, "nobody waits for it any more");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn another_data_folder_has_its_own_launcher() {
    let root = tmp("other-data");
    let _one = first(&root.join("data"));
    let _two = first(&root.join("data-2"));
    let _three = first(&root.join("not/there/yet"));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn nothing_is_put_in_the_data_folder_and_it_can_be_moved() {
    let root = tmp("move");
    let data = root.join("data");
    let _one = first(&data);
    assert_eq!(std::fs::read_dir(&data).unwrap().count(), 0);
    std::fs::rename(&data, root.join("moved")).unwrap();
    assert!(matches!(OneLauncher::start(&data, None, SHORT), Start::Silent));
    std::fs::remove_dir_all(&root).ok();
}

#[cfg(unix)]
#[test]
fn a_link_on_the_way_or_from_a_move_is_the_same_folder() {
    let root = tmp("links");
    let data = root.join("data");
    let _one = first(&data);
    std::fs::rename(&data, root.join("moved")).unwrap();
    std::os::unix::fs::symlink(root.join("moved"), &data).unwrap();
    std::os::unix::fs::symlink(&root, root.join("way")).unwrap();
    for same in [data, root.join("way/data")] {
        assert!(matches!(OneLauncher::start(&same, None, SHORT), Start::Silent));
    }
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_copy_that_takes_over_waits_for_the_lock() {
    let root = tmp("takeover");
    let data = root.join("data");
    let mut one = first(&data);
    one.pause();
    let at = data.clone();
    let copy = std::thread::spawn(move || OneLauncher::start(&at, None, LONG));
    let until = Instant::now() + LONG;
    while !one.ask.exists() {
        assert!(Instant::now() < until, "the copy never asked");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(one.asked(), None, "it must not be told to go away");
    one.release();
    let Start::First(copy) = copy.join().unwrap() else {
        panic!("the copy has to take over");
    };
    assert!(!one.take_back(), "the copy has it");
    drop(copy);
    assert!(one.take_back());
    assert!(matches!(OneLauncher::start(&data, None, SHORT), Start::Silent));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_place_without_locks_still_opens_the_launcher() {
    let root = tmp("no-lock");
    let data = root.join("data");
    std::fs::create_dir_all(&OneLauncher::at(&data).lock).unwrap();
    assert!(matches!(
        OneLauncher::start(&data, None, SHORT),
        Start::Unguarded(..)
    ));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_launcher_that_goes_on_after_all_is_not_closing() {
    let root = tmp("goes-on");
    let data = root.join("data");
    let mut one = first(&data);
    one.close();
    assert!(one.is_closing());
    assert!(one.take_back());
    assert!(!one.is_closing());
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_start_waits_for_a_launcher_that_still_leaves_its_room() {
    let root = tmp("closing");
    let data = root.join("data");
    let mut one = first(&data);
    one.close();
    let at = data.clone();
    let second = std::thread::spawn(move || OneLauncher::start(&at, Some("addons"), SHORT));
    std::thread::sleep(SHORT * 4);
    assert!(
        !second.is_finished(),
        "it waits longer than for one that is silent"
    );
    assert_eq!(one.asked(), None, "and isn't told that this one stays");
    drop(one);
    let next = match second.join().unwrap() {
        Start::First(one) => one,
        other => panic!("{other:?}"),
    };
    assert!(!next.is_closing());
    std::fs::remove_dir_all(&root).ok();
}
