use swofty_formats::erp::{Erp, ErpFile, Fragment, HEADER_LEN, MAGIC, Resource, STORED, ZSTD};

use super::*;
use crate::build::frames::{Owner, fit_frames, in_track};

/// A zstd frame of one raw block with an 8 MiB window and no content size.
fn wide_frame(data: &[u8]) -> Vec<u8> {
    let block = (data.len() as u32) << 3 | 1;
    let mut raw = vec![0x28, 0xb5, 0x2f, 0xfd, 0, 0x68];
    raw.extend_from_slice(&block.to_le_bytes()[..3]);
    raw.extend_from_slice(data);
    raw
}

fn archive(fragment: Fragment) -> Vec<u8> {
    let mut header = [0u8; HEADER_LEN];
    header[..4].copy_from_slice(MAGIC);
    header[4..8].copy_from_slice(&4u32.to_le_bytes());
    let mut erp = Erp {
        header,
        version: 4,
        resources: vec![Resource {
            name: "eaid://track/mesh".into(),
            kind: [0; 16],
            unk: vec![0; 6],
            fragments: vec![fragment],
            hash: [0; 16],
        }],
    };
    erp.to_bytes().unwrap()
}

fn nothing(_: &str, _: &Path) -> Option<Owner> {
    None
}

/// A folder of the test `name` with an addon's archive that has a wide frame, and that frame's data.
struct Rig {
    root: PathBuf,
    track: PathBuf,
    wide: Vec<u8>,
    data: Vec<u8>,
}

impl Rig {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("swofty-frames-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        std::fs::create_dir_all(root.join("addon")).unwrap();
        let data = b"track mesh ".repeat(900);
        let wide = archive(Fragment::new(
            *b"mesh",
            data.len() as u64,
            0,
            ZSTD,
            wide_frame(&data),
        ));
        let track = root.join("addon/track.erp");
        std::fs::write(&track, &wide).unwrap();
        Self {
            root,
            track,
            wide,
            data,
        }
    }

    fn cache(&self) -> PathBuf {
        self.root.join("cache")
    }

    fn kept(&self) -> Vec<PathBuf> {
        crate::cache::archive_entry::kept_archives(&self.cache().join(crate::cache::ARCHIVES_DIR))
    }

    /// A build numbered `n` that places `src` as the track's archive.
    fn built(&self, n: usize, src: &Path) -> Built {
        let mut built = Built {
            overlay: self.cache().join(format!("overlay/p/build{n}")),
            ..Built::default()
        };
        built.plan.added.insert("tracks/ring.ERP".into(), src.into());
        built
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.root).ok();
    }
}

#[test]
fn wide_frames_are_packed_again_once_and_the_addon_file_stays() {
    let rig = Rig::new("once");
    let plain = archive(Fragment::new(*b"mesh", 3, 0, STORED, b"abc".to_vec()));
    let write = |name: &str, bytes: &[u8]| {
        let path = rig.root.join("addon").join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    };
    let car = write("car.erp", &plain);
    let broken = write("broken.erp", b"no archive");
    let mips = write("a.mipmaps", b"mips");
    let build = |n: usize| {
        let mut built = rig.built(n, &rig.track);
        built
            .plan
            .added
            .insert("tracks/broken.erp".into(), broken.clone());
        built.plan.added.insert("tracks/a.mipmaps".into(), mips.clone());
        built.plan.data.insert("cars/car.erp".into(), car.clone());
        let owner = |_: &str, src: &Path| {
            (src == rig.track).then(|| Owner {
                addon: "mod.ring".to_owned(),
                shown: "Ring".to_owned(),
            })
        };
        fit_frames(&mut built, &rig.cache(), true, &owner, &|| Ok(())).unwrap();
        built
    };
    let first = build(1);
    let placed = &first.plan.added["tracks/ring.ERP"];
    assert!(placed.starts_with(&first.overlay), "{}", placed.display());
    let file = ErpFile::open(placed).unwrap();
    let res = file.load(&file.erp.resources[0]).unwrap();
    assert_eq!(res.fragments[0].data().unwrap(), rig.data);
    assert_ne!(res.fragments[0].raw().unwrap(), wide_frame(&rig.data));
    assert_eq!(std::fs::read(&rig.track).unwrap(), rig.wide);
    assert_eq!(first.plan.added["tracks/broken.erp"], broken);
    assert_eq!(first.plan.added["tracks/a.mipmaps"], mips);
    assert_eq!(first.plan.data["cars/car.erp"], car);
    let told = "frames: mod.ring: tracks/ring.ERP: 1 zstd frame(s) packed again";
    assert!(first.lines.iter().any(|l| l == told), "{:?}", first.lines);
    assert!(
        first
            .lines
            .iter()
            .any(|l| l.starts_with("frames: tracks/broken.erp: left as it is: ")),
        "{:?}",
        first.lines
    );

    let second = build(2);
    assert_eq!(first.lines, second.lines);
    let again = &second.plan.added["tracks/ring.ERP"];
    assert_eq!(std::fs::read(again).unwrap(), std::fs::read(placed).unwrap());
    assert_eq!(rig.kept().len(), 1);
}

#[test]
fn an_archive_builds_make_in_folders_of_their_own_is_kept_once() {
    let rig = Rig::new("made");
    let mut placed = Vec::new();
    for n in [1, 2] {
        let made = rig.cache().join(format!("overlay/p/build{n}/erp/ring.erp"));
        std::fs::create_dir_all(made.parent().unwrap()).unwrap();
        std::fs::write(&made, &rig.wide).unwrap();
        let mut built = rig.built(n, &made);
        fit_frames(&mut built, &rig.cache(), true, &nothing, &|| Ok(())).unwrap();
        assert_ne!(built.plan.added["tracks/ring.ERP"], made);
        placed.push(std::fs::read(&built.plan.added["tracks/ring.ERP"]).unwrap());
    }
    assert_eq!(placed[0], placed[1]);
    assert_eq!(rig.kept().len(), 1, "both builds use one kept archive");
}

#[test]
fn switched_off_every_archive_stays() {
    let rig = Rig::new("off");
    let mut built = rig.built(1, &rig.track);
    fit_frames(&mut built, &rig.cache(), false, &nothing, &|| Ok(())).unwrap();
    assert_eq!(built.plan.added["tracks/ring.ERP"], rig.track);
    assert_eq!(built.lines, ["frames: left as they are, SWOFTY_FRAME_FIT=0"]);
    assert!(rig.kept().is_empty() && !built.overlay.exists());
}

#[cfg(target_os = "linux")]
#[test]
fn a_write_that_fails_leaves_the_addon_file_placed_and_nothing_kept() {
    let rig = Rig::new("full");
    let mut built = rig.built(1, &rig.track);
    let tmp = built.overlay.join("frames/tracks/ring.erp.tmp");
    std::fs::create_dir_all(tmp.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink("/dev/full", &tmp).unwrap();
    fit_frames(&mut built, &rig.cache(), true, &nothing, &|| Ok(())).unwrap();
    assert_eq!(built.plan.added["tracks/ring.ERP"], rig.track);
    assert!(
        built.lines[0].starts_with("frames: tracks/ring.ERP: left as it is: "),
        "{:?}",
        built.lines
    );
    assert!(rig.kept().is_empty());
    assert!(!built.overlay.join("frames/tracks/ring.ERP").exists());
}

#[test]
fn a_cancelled_build_stops_before_the_next_archive_and_inside_one() {
    let rig = Rig::new("cancel");
    for after in [0, 1] {
        let asked = std::cell::Cell::new(0);
        let stop = || {
            asked.set(asked.get() + 1);
            match asked.get() > after {
                true => Err(Error::Other("stopped".into())),
                false => Ok(()),
            }
        };
        let mut built = rig.built(after, &rig.track);
        let done = fit_frames(&mut built, &rig.cache(), true, &nothing, &stop);
        assert!(matches!(done, Err(Error::Other(e)) if e == "stopped"));
        assert!(rig.kept().is_empty());
    }
}

#[test]
fn a_game_file_belongs_to_the_track_its_name_or_folder_carries() {
    assert!(in_track(
        "2025_asset_groups/tracks/sepang/wep/Sepang.erp",
        "sepang"
    ));
    assert!(in_track("a/ring.common.erp", "ring"));
    assert!(!in_track("a/ringer/wep/ringer.erp", "ring"));
}
