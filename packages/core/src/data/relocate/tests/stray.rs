//! A power cut while the link is made: on Windows it leaves an empty folder at the default place, which is not the
//! data folder and must never be taken for it.

use super::*;

/// Makes the folder a junction starts as and gets no further.
fn cut_short(_: &Path, at: &Path) -> std::io::Result<()> {
    std::fs::create_dir(at)?;
    panic!("power cut");
}

fn no_link_to_the_new_place(to: &Path, at: &Path) -> std::io::Result<()> {
    if to.ends_with("New") {
        Err(std::io::Error::other("no permission"))
    } else {
        link::create(to, at)
    }
}

#[derive(Debug, Clone, Copy)]
struct Case {
    linked: bool,
    renames: bool,
}

const CASES: [Case; 4] = [
    Case {
        linked: false,
        renames: false,
    },
    Case {
        linked: true,
        renames: false,
    },
    Case {
        linked: false,
        renames: true,
    },
    Case {
        linked: true,
        renames: true,
    },
];

struct Cut {
    default: PathBuf,
    first: PathBuf,
    to: PathBuf,
    ops: Ops,
}

impl Case {
    fn ops(self) -> Ops {
        if self.renames { SAME_VOLUME } else { OTHER_DRIVE }
    }

    /// A move the power went out on while it made the link.
    fn cut(self) -> Cut {
        let dir = temp(&format!("cut-{}-{}", self.linked, self.renames));
        let (default, to) = (dir.join("Swofty"), dir.join("D/New"));
        let first = if self.linked {
            dir.join("D/First")
        } else {
            default.clone()
        };
        seed(&first);
        if self.linked {
            link::create(&first, &default).unwrap();
        }
        let ops = Ops {
            link: cut_short,
            ..self.ops()
        };
        let p = plan(&loc(&default), &to, &ops).unwrap();
        let ended = std::panic::catch_unwind(|| {
            move_data(&p, &ops, &Quiet, &no_cancel()).unwrap();
            recover(&default, &ops)
        });
        assert!(ended.is_err(), "{self:?}: the power stays on");
        assert!(spot_is_folder(&default) && journal_left(&default), "{self:?}");
        whole(&to);
        Cut {
            default,
            first,
            to,
            ops: self.ops(),
        }
    }
}

#[test]
fn an_empty_folder_left_at_the_default_place_never_empties_the_new_folder() {
    for case in CASES {
        let cut = case.cut();
        let done = recover(&cut.default, &cut.ops).unwrap();
        assert!(done.is_ok(), "{case:?}: {done:?}");
        assert_eq!(link::target(&cut.default), Some(cut.to.clone()), "{case:?}");
        whole(&cut.to);
        finish_delete(&cut.default);
        whole(&cut.default);
        assert!(!cut.default.with_file_name("Swofty.old").exists(), "{case:?}");
        assert!(!cut.first.exists() || !case.linked, "{case:?}");
    }
}

#[test]
fn an_empty_folder_left_at_the_default_place_is_no_reason_to_delete_the_new_folder() {
    for case in CASES {
        let cut = case.cut();
        let failing = Ops {
            link: no_link_to_the_new_place,
            ..case.ops()
        };
        recover_trying(&cut.default, &failing, 2).unwrap().unwrap_err();
        assert_eq!(
            link::target(&cut.default),
            case.linked.then(|| cut.first.clone()),
            "{case:?}"
        );
        whole(&cut.default);
        assert!(!cut.to.exists(), "{case:?}");
        assert!(!journal_left(&cut.default), "{case:?}");
    }
}

#[test]
fn what_a_program_wrote_at_the_default_place_after_the_cut_is_kept_beside_it() {
    for case in CASES.into_iter().filter(|c| !c.renames) {
        let cut = case.cut();
        write(&cut.default.join("config.json"), "{\"fresh\":true}");
        let done = recover(&cut.default, &cut.ops).unwrap();
        assert!(done.is_ok(), "{case:?}: {done:?}");
        assert_eq!(link::target(&cut.default), Some(cut.to.clone()), "{case:?}");
        finish_delete(&cut.default);
        whole(&cut.to);
        assert!(!cut.to.join("config.json").exists(), "{case:?}");
        let kept = ["Swofty.old", "Swofty.old-2"].map(|n| cut.default.with_file_name(n).join("config.json"));
        assert_eq!(kept.iter().filter(|p| p.exists()).count(), 1, "{case:?}");
    }
}

#[test]
fn what_a_program_wrote_after_the_cut_doesnt_stop_the_old_folder_from_coming_back() {
    for case in CASES.into_iter().filter(|c| !c.renames) {
        let cut = case.cut();
        write(&cut.default.join("config.json"), "{\"fresh\":true}");
        let failing = Ops {
            link: no_link_to_the_new_place,
            ..case.ops()
        };
        recover_trying(&cut.default, &failing, 2).unwrap().unwrap_err();
        whole(&cut.default);
        assert!(!cut.default.join("config.json").exists(), "{case:?}");
    }
}

#[test]
fn an_old_folder_found_empty_is_never_mirrored() {
    let case = CASES[1];
    let cut = case.cut();
    std::fs::remove_dir_all(&cut.first).unwrap();
    std::fs::create_dir(&cut.first).unwrap();
    recover_trying(&cut.default, &cut.ops, 2).unwrap().unwrap_err();
    whole(&cut.to);
}

#[test]
fn an_empty_data_folder_still_moves() {
    for ops in [OTHER_DRIVE, SAME_VOLUME] {
        let dir = temp("empty-data");
        let (default, to) = (dir.join("Swofty"), dir.join("D/New"));
        std::fs::create_dir(&default).unwrap();
        let p = plan(&loc(&default), &to, &ops).unwrap();
        move_data(&p, &ops, &Quiet, &no_cancel()).unwrap();
        recover(&default, &ops);
        assert_eq!(link::target(&default), Some(to.clone()));
        assert!(to.is_dir());
    }
}

#[test]
fn a_found_folder_is_still_used_after_a_cut() {
    for linked in [false, true] {
        let dir = temp("cut-adopt");
        let (default, found) = (dir.join("Swofty"), dir.join("D/New"));
        seed(&found);
        let own = if linked {
            dir.join("E/Own")
        } else {
            default.clone()
        };
        write(&own.join("config.json"), "{}");
        if linked {
            link::create(&own, &default).unwrap();
        }
        adopt(&loc(&default), &found, &[], &[]).unwrap();
        let ops = Ops {
            link: cut_short,
            ..SAME_VOLUME
        };
        std::panic::catch_unwind(|| recover(&default, &ops)).unwrap_err();
        recover_trying(&default, &SAME_VOLUME, 2).unwrap().unwrap();
        assert_eq!(link::target(&default), Some(found), "linked: {linked}");
        whole(&default);
    }
}

/// What the journal says of a rename, at the moment it runs.
fn rename_recorded(from: &Path, to: &Path) -> std::io::Result<()> {
    let default = from.with_file_name("Swofty");
    let journal: Journal = serde_json::from_str(&read(&Journal::path(&default))).unwrap();
    assert!(journal.rename);
    std::fs::rename(from, to)
}

#[test]
fn a_rename_is_recorded_before_it_runs_and_a_copy_as_one() {
    let dir = temp("rename-recorded");
    let (default, to) = (dir.join("Swofty"), dir.join("D/New"));
    seed(&default);
    let ops = Ops {
        rename: rename_recorded,
        link: cut_short,
        ..SAME_VOLUME
    };
    let p = plan(&loc(&default), &to, &ops).unwrap();
    std::panic::catch_unwind(|| move_data(&p, &ops, &Quiet, &no_cancel())).unwrap_err();
    whole(&to);

    let dir = temp("copy-recorded");
    let (default, to) = (dir.join("Swofty"), dir.join("D/New"));
    seed(&default);
    let no_rename = Ops {
        rename: |_, _| Err(std::io::Error::from(ErrorKind::Unsupported)),
        ..SAME_VOLUME
    };
    let p = plan(&loc(&default), &to, &no_rename).unwrap();
    let moved = move_data(&p, &no_rename, &Quiet, &no_cancel()).unwrap();
    assert_eq!(moved.method, Method::Copied);
    let journal: Journal = serde_json::from_str(&read(&Journal::path(&default))).unwrap();
    assert!(!journal.rename);
}

#[test]
fn after_a_rename_nothing_a_program_wrote_at_the_old_place_reaches_or_removes_the_new_folder() {
    for case in CASES.into_iter().filter(|c| c.renames) {
        let cut = case.cut();
        write(&cut.default.join("config.json"), "{\"fresh\":true}");
        let done = recover(&cut.default, &cut.ops).unwrap();
        // With a link, that folder can't be the old one. Without one, nothing tells which of the two is, so both stay.
        assert_eq!(done.is_ok(), case.linked, "{case:?}: {done:?}");
        finish_delete(&cut.default);
        whole(&cut.to);
        assert!(!cut.to.join("config.json").exists(), "{case:?}");
        let at = if case.linked { "Swofty.old" } else { "Swofty" };
        assert!(
            cut.default.with_file_name(at).join("config.json").exists(),
            "{case:?}"
        );
    }
}

/// The launcher opens the old folder again, which has nothing of the player's, so it has to say where the rest is.
#[test]
fn when_the_old_folder_is_made_again_after_the_rename_the_launcher_finds_the_new_one() {
    for linked in [false, true] {
        let case = Case {
            linked,
            renames: true,
        };
        let cut = case.cut();
        write(&cut.first.join("config.json"), "{\"fresh\":true}");
        let e = recover(&cut.default, &cut.ops).unwrap().unwrap_err();
        assert_eq!(
            e,
            Error::BothThere {
                from: cut.first.clone(),
                to: cut.to.clone()
            },
            "{case:?}"
        );
        assert!(
            e.to_string()
                .ends_with(&format!("they are in {}.", cut.to.display()))
        );
        whole(&cut.to);
        assert!(cut.first.join("config.json").exists() && !journal_left(&cut.default));
        let found = super::super::find::candidates_on(&loc(&cut.default), &[], &[], &[]);
        assert_eq!(
            found.into_iter().map(|f| f.path).collect::<Vec<_>>(),
            std::slice::from_ref(&cut.to),
            "{case:?}"
        );
    }
}
