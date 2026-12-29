use super::*;

const BUNDLED: &[String] = &[];

fn data_with(at: &Path, id: &str) {
    write(
        &at.join("addons").join(id).join("swofty.json"),
        &format!("{{\"id\":\"{id}\"}}"),
    );
    write(&at.join("profiles/default.json"), "{}");
    write(&at.join("config.json"), "{}");
}

fn setup(name: &str) -> (PathBuf, PathBuf, PathBuf) {
    let dir = temp(name);
    let (default, found) = (dir.join("Local/Swofty"), dir.join("D/Old"));
    data_with(&found, "mine.progressive");
    write(&default.join("config.json"), "{\"fresh\":true}");
    (dir, default, found)
}

fn fresh_of(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir.join("Local"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.to_string_lossy().contains(".fresh-"))
        .collect()
}

fn adopt_it(l: &Location, found: &Path) -> Result<Adoption, Error> {
    adopt(l, found, &[], BUNDLED)
}

#[test]
fn adopt_sets_the_fresh_folder_aside_and_points_the_default_at_the_found_one() {
    let (dir, default, found) = setup("adopt-basic");
    write(
        &default.join("addons/new.one/swofty.json"),
        "{\"id\":\"new.one\",\"name\":\"New One\"}",
    );
    let done = adopt_it(&loc(&default), &found).unwrap();
    assert!(!done.moves_out);
    assert_eq!(done.kept, ["New One"]);
    assert!(journal_left(&default));
    assert!(
        link::target(&default).is_none(),
        "nothing changes before the restart"
    );
    let recovered = recover(&default, &SAME_VOLUME).unwrap().unwrap();
    assert_eq!(recovered.to, found);
    assert!(!journal_left(&default));
    assert!(same_path(&link::target(&default).unwrap(), &found));
    assert!(default.join("addons/mine.progressive/swofty.json").is_file());
    let fresh = fresh_of(&dir);
    assert_eq!(fresh.len(), 1, "{fresh:?}");
    assert_eq!(Some(&fresh[0]), done.fresh.as_ref());
    assert_eq!(read(&fresh[0].join("config.json")), "{\"fresh\":true}");
    assert!(
        history::entries(&default)
            .iter()
            .any(|e| same_path(&e.path, &found))
    );
}

#[test]
fn adopt_replaces_a_link_to_an_empty_folder_and_leaves_that_folder() {
    let (dir, default, found) = setup("adopt-link");
    std::fs::remove_dir_all(&default).unwrap();
    let empty = dir.join("E/Empty");
    write(&empty.join("config.json"), "{}");
    link::create(&empty, &default).unwrap();
    let done = adopt_it(&loc(&default), &found).unwrap();
    assert_eq!(done.fresh, None);
    recover(&default, &SAME_VOLUME).unwrap().unwrap();
    assert!(same_path(&link::target(&default).unwrap(), &found));
    assert!(empty.join("config.json").is_file());
}

#[test]
fn adopt_rolls_back_when_the_link_cannot_be_made() {
    let (dir, default, found) = setup("adopt-rollback");
    adopt_it(&loc(&default), &found).unwrap();
    let failing = Ops {
        link: |_, _| Err(std::io::Error::from(ErrorKind::PermissionDenied)),
        ..SAME_VOLUME
    };
    let err = recover_trying(&default, &failing, 2).unwrap().unwrap_err();
    assert!(err.to_string().contains("Could not point"), "{err}");
    assert!(!journal_left(&default));
    assert_eq!(read(&default.join("config.json")), "{\"fresh\":true}");
    assert!(fresh_of(&dir).is_empty());
    data_found_intact(&found);
}

fn data_found_intact(found: &Path) {
    assert!(found.join("addons/mine.progressive/swofty.json").is_file());
    assert!(found.join("profiles/default.json").is_file());
}

#[test]
fn adopt_finishes_after_a_crash_at_every_journal_step() {
    let (dir, default, found) = setup("adopt-crash");
    let done = adopt_it(&loc(&default), &found).unwrap();
    let fresh = done.fresh.unwrap();
    recover(&default, &SAME_VOLUME).unwrap().unwrap();
    for step in 0..3 {
        let journal = Journal {
            from: default.clone(),
            to: found.clone(),
            default: default.clone(),
            linked: false,
            aside: fresh.clone(),
            to_existed: false,
            kind: Kind::Adopt,
            rename: false,
            synced: false,
            unfinished: false,
        };
        link::remove(&default).ok();
        if step == 0 {
            std::fs::rename(&fresh, &default).unwrap();
        }
        journal.save().unwrap();
        let recovered = recover(&default, &SAME_VOLUME).unwrap();
        assert!(recovered.is_ok(), "step {step}: {recovered:?}");
        assert!(same_path(&link::target(&default).unwrap(), &found), "step {step}");
        assert_eq!(
            read(&fresh.join("config.json")),
            "{\"fresh\":true}",
            "step {step}"
        );
        data_found_intact(&found);
        std::fs::remove_file(history::path(&default)).ok();
    }
    assert!(dir.exists());
}

#[test]
fn adopt_inside_the_install_folder_moves_out_instead_of_linking() {
    let (dir, default, _) = setup("adopt-relocate");
    let install = dir.join("D/Launcher");
    write(&install.join("bin/swofty-launcher"), "x");
    let found = install.join("Swofty");
    data_with(&found, "mine.progressive");
    let mut l = loc(&default);
    l.install = Some(install.clone());
    let done = adopt(&l, &found, &[], BUNDLED).unwrap();
    assert!(done.moves_out);
    let recovered = recover(&default, &SAME_VOLUME).unwrap().unwrap();
    assert_eq!(recovered.to, default);
    assert!(link::target(&default).is_none());
    assert!(default.join("addons/mine.progressive/swofty.json").is_file());
    assert!(!found.exists());
    assert_eq!(fresh_of(&dir).len(), 1);
    assert!(install.join("bin/swofty-launcher").is_file());
}

#[test]
fn adopt_across_drives_copies_out_of_the_install_and_checks_it() {
    let (dir, default, _) = setup("adopt-relocate-copy");
    let install = dir.join("D/Launcher");
    let found = install.join("Swofty");
    data_with(&found, "mine.progressive");
    write(&found.join("saves/career/one.bin"), &"y".repeat(2 << 20));
    let mut l = loc(&default);
    l.install = Some(install);
    adopt(&l, &found, &[], BUNDLED).unwrap();
    recover(&default, &OTHER_DRIVE).unwrap().unwrap();
    assert_eq!(read(&default.join("saves/career/one.bin")).len(), 2 << 20);
    assert!(!found.exists());
    assert_eq!(fresh_of(&dir).len(), 1);
}

#[test]
fn adopt_refuses_with_the_env_variable_set() {
    let (dir, default, found) = setup("adopt-env");
    let mut l = loc(&default);
    l.env = Some(dir.join("E"));
    assert_eq!(adopt_it(&l, &found), Err(Error::EnvSet(dir.join("E"))));
    assert!(!journal_left(&default));
}

#[test]
fn adopt_refuses_a_folder_without_addons_the_current_folder_and_a_pending_move() {
    let (dir, default, found) = setup("adopt-refuse");
    let empty = dir.join("D/Empty");
    std::fs::create_dir_all(&empty).unwrap();
    assert!(matches!(
        adopt_it(&loc(&default), &empty),
        Err(Error::NoAddons(_))
    ));
    data_with(&default, "mine.here");
    assert!(matches!(
        adopt_it(&loc(&default), &default),
        Err(Error::AlreadyThere(_))
    ));
    assert!(matches!(
        adopt_it(&loc(&default), Path::new("relative")),
        Err(Error::NotAbsolute)
    ));
    adopt_it(&loc(&default), &found).unwrap();
    assert!(matches!(adopt_it(&loc(&default), &found), Err(Error::Io(_))));
}

#[test]
fn never_deletes_the_fresh_folder() {
    let (dir, default, found) = setup("adopt-never-deletes");
    write(&default.join("profiles/mine.json"), "{\"p\":1}");
    adopt_it(&loc(&default), &found).unwrap();
    recover(&default, &SAME_VOLUME).unwrap().unwrap();
    let fresh = fresh_of(&dir);
    assert_eq!(read(&fresh[0].join("profiles/mine.json")), "{\"p\":1}");
    temp_second(&dir, &default).unwrap();
    let after = fresh_of(&dir);
    assert_eq!(after, fresh);
    assert_eq!(read(&after[0].join("profiles/mine.json")), "{\"p\":1}");
    assert!(same_path(&link::target(&default).unwrap(), &dir.join("E/Other")));
}

fn temp_second(dir: &Path, default: &Path) -> Result<(), Error> {
    let second = dir.join("E/Other");
    data_with(&second, "mine.other");
    let l = loc(default);
    adopt_it(&l, &second)?;
    recover(default, &SAME_VOLUME).unwrap().map(|_| ())
}

#[test]
fn a_failed_link_never_removes_the_found_folder() {
    let (_dir, default, found) = setup("adopt-keeps-found");
    adopt_it(&loc(&default), &found).unwrap();
    let failing = Ops {
        link: |_, _| Err(std::io::Error::from(ErrorKind::PermissionDenied)),
        ..OTHER_DRIVE
    };
    recover_trying(&default, &failing, 2).unwrap().unwrap_err();
    data_found_intact(&found);
}

const MOVED: [(&str, &str); 4] = [
    (
        "addons/mine.progressive/swofty.json",
        "{\"id\":\"mine.progressive\"}",
    ),
    ("profiles/default.json", "{}"),
    ("config.json", "{}"),
    ("saves/career/one.bin", "a career"),
];

fn all_moved(at: &Path) {
    for (rel, text) in MOVED {
        assert_eq!(read(&at.join(rel)), text, "{rel}");
    }
}

/// The time of the files in a found folder, which a copy keeps.
fn long_ago() -> std::time::SystemTime {
    std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000)
}

fn stamp(at: &Path) {
    std::fs::File::options()
        .write(true)
        .open(at)
        .unwrap()
        .set_modified(long_ago())
        .unwrap();
}

fn fill_with_moved(at: &Path) {
    for (rel, text) in MOVED {
        write(&at.join(rel), text);
        stamp(&at.join(rel));
    }
}

fn half_delete(at: &Path) -> std::io::Result<()> {
    std::fs::remove_dir_all(at.join("addons"))?;
    std::fs::remove_file(at.join("config.json"))
}

fn dies_while_deleting(at: &Path) -> std::io::Result<()> {
    half_delete(at)?;
    panic!("power cut");
}

/// A found folder inside the install folder, and where it moves out to.
fn moving_out(name: &str, fresh: bool) -> (PathBuf, PathBuf, PathBuf, Location) {
    let dir = temp(name);
    let default = dir.join("Local/Swofty");
    let install = dir.join("D/Launcher");
    let found = install.join("Swofty");
    fill_with_moved(&found);
    std::fs::create_dir_all(dir.join("Local")).unwrap();
    if fresh {
        write(&default.join("config.json"), "{\"fresh\":true}");
    }
    let mut l = loc(&default);
    l.install = Some(install);
    (dir, default, found, l)
}

#[test]
fn a_cut_while_the_found_folder_is_deleted_loses_nothing() {
    for fresh in [false, true] {
        let (_dir, default, found, l) = moving_out("relocate-cut-delete", fresh);
        adopt(&l, &found, &[], BUNDLED).unwrap();
        let ops = Ops {
            remove: dies_while_deleting,
            ..OTHER_DRIVE
        };
        std::panic::catch_unwind(|| recover(&default, &ops)).unwrap_err();
        assert!(!journal_left(&default), "{fresh}");
        assert!(recover(&default, &OTHER_DRIVE).is_none(), "{fresh}");
        finish_delete(&default);
        all_moved(&default);
    }
}

/// What a launcher before this one left when it was cut short while deleting the found folder.
fn journal_of_an_older_launcher(default: &Path, found: &Path, aside: &Path, linked: bool) {
    Journal {
        from: default.to_path_buf(),
        to: found.to_path_buf(),
        default: default.to_path_buf(),
        linked,
        aside: aside.to_path_buf(),
        to_existed: false,
        kind: Kind::Relocate,
        rename: false,
        synced: false,
        unfinished: false,
    }
    .save()
    .unwrap();
}

#[test]
fn a_half_deleted_found_folder_left_by_an_older_launcher_takes_nothing_with_it() {
    for (fresh, linked) in [(false, false), (true, false), (false, true)] {
        let (dir, default, found, _) = moving_out("relocate-old-half", false);
        let aside = dir.join("Local/Swofty.fresh-old");
        if fresh {
            write(&aside.join("config.json"), "{\"fresh\":true}");
        }
        fill_with_moved(&default);
        half_delete(&found).unwrap();
        journal_of_an_older_launcher(&default, &found, &aside, linked);
        recover(&default, &OTHER_DRIVE).unwrap().unwrap();
        all_moved(&default);
        assert!(!journal_left(&default) && !found.exists(), "{fresh} {linked}");
        assert_eq!(aside.exists(), fresh, "{fresh} {linked}");
    }
}

#[test]
fn a_half_made_copy_is_still_finished() {
    for fresh in [false, true] {
        let (dir, default, found, _) = moving_out("relocate-half-copy", false);
        let aside = dir.join("Local/Swofty.fresh-old");
        if fresh {
            write(&aside.join("config.json"), "{\"fresh\":true}");
        }
        write(&default.join("profiles/default.json"), "{}");
        write(&default.join("saves/career/one.bin"), "a ca");
        journal_of_an_older_launcher(&default, &found, &aside, false);
        recover(&default, &OTHER_DRIVE).unwrap().unwrap();
        all_moved(&default);
        assert!(!found.exists(), "{fresh}");
    }
}

#[test]
fn a_move_out_that_fails_part_way_keeps_both_folders() {
    let (dir, default, found, _) = moving_out("relocate-fails", false);
    let aside = dir.join("Local/Swofty.fresh-old");
    write(&aside.join("config.json"), "{}");
    write(&default.join("only-here.json"), "{}");
    write(
        &default.join("saves"),
        "a file where the found folder has a folder",
    );
    journal_of_an_older_launcher(&default, &found, &aside, false);
    let err = recover_trying(&default, &OTHER_DRIVE, 2).unwrap().unwrap_err();
    assert!(matches!(err, Error::Unfinished { .. }), "{err}");
    assert!(journal_left(&default));
    assert!(default.join("only-here.json").is_file());
    all_moved(&found);
    let plan = plan(&loc(&default), &dir.join("E/Elsewhere"), &OTHER_DRIVE);
    assert!(matches!(plan, Err(Error::Io(_))), "{plan:?}");
    let unplugged = found.with_file_name("unplugged");
    std::fs::rename(&found, &unplugged).unwrap();
    let err = recover(&default, &OTHER_DRIVE).unwrap().unwrap_err();
    assert!(matches!(err, Error::Unfinished { .. }), "{err}");
    assert!(journal_left(&default));
    std::fs::rename(&unplugged, &found).unwrap();
    std::fs::remove_file(default.join("saves")).unwrap();
    recover(&default, &OTHER_DRIVE).unwrap().unwrap();
    all_moved(&default);
    assert!(default.join("only-here.json").is_file());
}

#[test]
fn a_cut_while_the_old_folder_of_a_move_is_deleted_loses_nothing() {
    let dir = temp("move-cut-delete");
    let (default, to) = (dir.join("Swofty"), dir.join("D/Data"));
    fill_with_moved(&default);
    let p = plan(&loc(&default), &to, &OTHER_DRIVE).unwrap();
    move_data(&p, &OTHER_DRIVE, &Quiet, &no_cancel()).unwrap();
    recover(&default, &OTHER_DRIVE).unwrap().unwrap();
    half_delete(&dir.join("Swofty.old")).unwrap();
    assert!(recover(&default, &OTHER_DRIVE).is_none());
    assert_eq!(finish_delete(&default), Some(None));
    all_moved(&default);
    all_moved(&to);
}

#[test]
fn the_old_folder_is_not_deleted_while_the_move_is_still_recorded() {
    let (default, to, old) = copied_move("delete-while-recorded");
    let journal = read(&Journal::path(&default));
    recover(&default, &OTHER_DRIVE).unwrap().unwrap();
    write(&Journal::path(&default), &journal);
    assert_eq!(finish_delete(&default), None);
    assert!(old.exists());
    recover(&default, &OTHER_DRIVE).unwrap().unwrap();
    assert_eq!(finish_delete(&default), Some(None));
    assert!(!old.exists());
    whole(&to);
}

#[test]
fn a_file_changed_since_the_cut_is_never_replaced_by_the_older_one() {
    for (fresh, linked) in [(false, false), (true, false), (false, true)] {
        let (dir, default, found, _) = moving_out("relocate-old-used", false);
        let aside = dir.join("Local/Swofty.fresh-old");
        if fresh {
            write(&aside.join("config.json"), "{\"fresh\":true}");
        }
        fill_with_moved(&default);
        write(&default.join("profiles/default.json"), "{\"edited\":true}");
        write(&default.join("saves/career/one.bin"), "a newer career");
        half_delete(&found).unwrap();
        journal_of_an_older_launcher(&default, &found, &aside, linked);
        let done = recover(&default, &OTHER_DRIVE).unwrap().unwrap();
        assert_eq!(done.leftover, Some(found.clone()), "{fresh} {linked}");
        assert!(done.differs, "{fresh} {linked}");
        assert_eq!(read(&default.join("profiles/default.json")), "{\"edited\":true}");
        assert_eq!(read(&default.join("saves/career/one.bin")), "a newer career");
        assert!(default.join("addons/mine.progressive/swofty.json").is_file());
        assert_eq!(read(&found.join("saves/career/one.bin")), "a career");
        assert!(!journal_left(&default), "{fresh} {linked}");
    }
}

#[test]
fn a_copy_cut_in_the_middle_of_a_file_is_copied_again() {
    let whole = "a career";
    for cut in ["a ca", "a ca\0\0\0\0", "\0\0\0\0\0\0\0\0", "a ca\0\0", ""] {
        for stamped in [false, true] {
            let (dir, default, found, _) = moving_out("relocate-zero-tail", false);
            let aside = dir.join("Local/Swofty.fresh-old");
            write(&aside.join("config.json"), "{}");
            write(&default.join("saves/career/one.bin"), cut);
            if stamped {
                stamp(&default.join("saves/career/one.bin"));
            }
            journal_of_an_older_launcher(&default, &found, &aside, false);
            let done = recover(&default, &OTHER_DRIVE).unwrap().unwrap();
            assert_eq!((done.leftover, done.differs), (None, false), "{cut:?} {stamped}");
            assert_eq!(read(&default.join("saves/career/one.bin")), whole);
            all_moved(&default);
        }
    }
}

#[test]
fn a_copy_cut_before_or_after_a_file_takes_its_name_is_finished() {
    for renamed in [false, true] {
        let (_dir, default, found, _) = moving_out("relocate-rename-cut", false);
        write(&default.join("profiles/default.json"), "{}");
        stamp(&default.join("profiles/default.json"));
        let name = if renamed {
            "one.bin"
        } else {
            "one.bin.swofty-copying"
        };
        write(&default.join("saves/career").join(name), "a career");
        stamp(&default.join("saves/career").join(name));
        let aside = default.with_file_name("Swofty.fresh-old");
        journal_of_an_older_launcher(&default, &found, &aside, false);
        let done = recover(&default, &OTHER_DRIVE).unwrap().unwrap();
        assert_eq!(done.leftover, None, "{renamed}");
        all_moved(&default);
        assert!(!default.join("saves/career/one.bin.swofty-copying").exists());
        assert!(!aside.exists() && !found.exists(), "{renamed}");
    }
}

#[test]
fn a_used_default_folder_is_neither_set_aside_nor_filled_again() {
    let (_dir, default, found, _) = moving_out("relocate-used", false);
    fill_with_moved(&default);
    std::fs::remove_file(default.join("saves/career/one.bin")).unwrap();
    write(&default.join("saves/career/two.bin"), "made since");
    half_delete(&found).unwrap();
    let aside = default.with_file_name("Swofty.fresh-old");
    journal_of_an_older_launcher(&default, &found, &aside, false);
    let done = recover(&default, &OTHER_DRIVE).unwrap().unwrap();
    assert_eq!((done.leftover, done.differs), (Some(found.clone()), true));
    assert!(!aside.exists());
    assert_eq!(read(&default.join("saves/career/two.bin")), "made since");
    assert!(default.join("addons/mine.progressive/swofty.json").is_file());
    assert!(!default.join("saves/career/one.bin").exists(), "not brought back");
    assert_eq!(read(&found.join("saves/career/one.bin")), "a career");
}

#[test]
fn an_unfinished_file_with_no_file_of_its_name_stays_as_it_is() {
    let (_dir, default, found, _) = moving_out("relocate-unfinished-only", false);
    fill_with_moved(&default);
    let left = default.join("saves/career/two.bin.swofty-copying");
    write(&left, "half of on");
    let aside = default.with_file_name("Swofty.fresh-old");
    write(&aside.join("config.json"), "{}");
    journal_of_an_older_launcher(&default, &found, &aside, false);
    recover(&default, &OTHER_DRIVE).unwrap().unwrap();
    assert_eq!(read(&left), "half of on");
    assert!(!default.join("saves/career/two.bin").exists());
}

#[test]
fn a_file_emptied_since_a_synced_copy_is_not_filled_again() {
    let (_dir, default, found, _) = moving_out("relocate-synced-emptied", false);
    fill_with_moved(&default);
    write(&default.join("saves/career/one.bin"), "");
    let aside = default.with_file_name("Swofty.fresh-old");
    write(&aside.join("config.json"), "{}");
    journal_of_an_older_launcher(&default, &found, &aside, false);
    let path = Journal::path(&default);
    let mut journal: serde_json::Value = serde_json::from_str(&read(&path)).unwrap();
    journal["synced"] = true.into();
    write(&path, &journal.to_string());
    let done = recover(&default, &OTHER_DRIVE).unwrap().unwrap();
    assert_eq!((done.leftover, done.differs), (Some(found.clone()), true));
    assert_eq!(read(&default.join("saves/career/one.bin")), "");
    assert_eq!(read(&found.join("saves/career/one.bin")), "a career");
}

fn dies_after_the_saves(at: &Path) -> std::io::Result<()> {
    std::fs::remove_dir_all(at.join("saves"))?;
    panic!("power cut");
}

#[test]
fn what_a_cut_leaves_of_a_found_folder_is_never_offered_and_changes_after_it_stay() {
    let (dir, default, found, l) = moving_out("relocate-cut-linked", false);
    let empty = dir.join("E/Empty");
    write(&empty.join("config.json"), "{}");
    link::create(&empty, &default).unwrap();
    adopt(&l, &found, &[], BUNDLED).unwrap();
    let ops = Ops {
        remove: dies_after_the_saves,
        ..OTHER_DRIVE
    };
    std::panic::catch_unwind(|| recover(&default, &ops)).unwrap_err();
    write(&default.join("profiles/default.json"), "{\"since\":true}");
    assert!(recover(&default, &OTHER_DRIVE).is_none());
    finish_delete(&default);
    let offered = crate::data::relocate::find::candidates_on(&l, &[], BUNDLED, &[]);
    assert!(offered.iter().all(|f| !same_path(&f.path, &found)), "{offered:?}");
    assert_eq!(read(&default.join("profiles/default.json")), "{\"since\":true}");
    assert_eq!(read(&default.join("saves/career/one.bin")), "a career");
}

fn dies_writing() {
    panic!("power cut");
}

/// A move out that the launcher died in, at the first bytes of the copy.
fn killed_mid_copy(name: &str) -> (PathBuf, PathBuf, PathBuf, Location) {
    let (dir, default, found, l) = moving_out(name, true);
    adopt(&l, &found, &[], BUNDLED).unwrap();
    let ops = Ops {
        wrote: dies_writing,
        ..OTHER_DRIVE
    };
    std::panic::catch_unwind(|| recover(&default, &ops)).unwrap_err();
    (dir, default, found, l)
}

fn unfinished_at_the_next_start(default: &Path) {
    let err = recover(default, &OTHER_DRIVE).unwrap().unwrap_err();
    assert!(matches!(err, Error::Unfinished { .. }), "{err}");
    assert!(journal_left(default));
}

#[test]
fn a_launcher_that_dies_mid_copy_never_reports_them_back_over_the_partial_folder() {
    let (_dir, default, found, _) = killed_mid_copy("relocate-killed");
    let journal: serde_json::Value = serde_json::from_str(&read(&Journal::path(&default))).unwrap();
    assert_eq!(journal["unfinished"], true);
    let unplugged = found.with_file_name("unplugged");
    std::fs::rename(&found, &unplugged).unwrap();
    unfinished_at_the_next_start(&default);
    std::fs::rename(&unplugged, &found).unwrap();
    recover(&default, &OTHER_DRIVE).unwrap().unwrap();
    all_moved(&default);
}

#[test]
fn a_missing_old_folder_keeps_the_record_of_any_move_with_nothing_set_aside() {
    for synced in [false, true] {
        let (_dir, default, found, _) = moving_out("relocate-unreachable", false);
        write(&default.join("config.json"), "{}");
        let aside = default.with_file_name("Swofty.fresh-old");
        journal_of_an_older_launcher(&default, &found, &aside, false);
        let path = Journal::path(&default);
        let mut journal: serde_json::Value = serde_json::from_str(&read(&path)).unwrap();
        journal["synced"] = synced.into();
        write(&path, &journal.to_string());
        std::fs::remove_dir_all(&found).unwrap();
        unfinished_at_the_next_start(&default);
    }
}

#[test]
fn no_copy_starts_when_it_cannot_be_marked_and_a_marked_one_needs_no_second_save() {
    let (_dir, default, found, l) = moving_out("relocate-mark-fails", true);
    adopt(&l, &found, &[], BUNDLED).unwrap();
    let blocked = Journal::path(&default).with_extension("json.tmp");
    std::fs::create_dir_all(&blocked).unwrap();
    unfinished_at_the_next_start(&default);
    assert_eq!(read(&default.join("config.json")), "{\"fresh\":true}");
    assert!(!default.join("saves").exists());
    all_moved(&found);

    let (_dir, default, _, _) = killed_mid_copy("relocate-mark-fails-later");
    std::fs::create_dir_all(Journal::path(&default).with_extension("json.tmp")).unwrap();
    recover(&default, &OTHER_DRIVE).unwrap().unwrap();
    all_moved(&default);
}

#[test]
fn giving_up_deletes_nothing_and_lets_another_move_start() {
    let (dir, default, found, _) = killed_mid_copy("relocate-give-up");
    let unplugged = found.with_file_name("unplugged");
    std::fs::rename(&found, &unplugged).unwrap();
    unfinished_at_the_next_start(&default);
    write(&default.join("config.json"), "{\"kept\":true}");
    give_up(&default).unwrap();
    assert!(!journal_left(&default));
    assert_eq!(read(&default.join("config.json")), "{\"kept\":true}");
    all_moved(&unplugged);
    assert!(recover(&default, &OTHER_DRIVE).is_none());
    plan(&loc(&default), &dir.join("E/Elsewhere"), &OTHER_DRIVE).unwrap();
}
