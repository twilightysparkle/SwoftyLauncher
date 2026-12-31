use swofty_formats::erp::{Erp, ErpFile, Fragment, HEADER_LEN, MAGIC, Resource, STORED, ZSTD, refit_stamp};

use super::*;
use crate::build::ahead::Ahead;
use crate::build::frames::{
    Budget, Owner, Side, fit_frames, fit_frames_ahead, fit_frames_as, frames_key, in_track,
};
use crate::cache::archive_entry::ArchiveEntry;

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

/// The records and use marks the archive cache of `rig` holds, by their extension.
fn entries(rig: &Rig, extension: &str) -> usize {
    std::fs::read_dir(rig.cache().join(crate::cache::ARCHIVES_DIR))
        .into_iter()
        .flatten()
        .flatten()
        .flat_map(|sub| std::fs::read_dir(sub.path()).into_iter().flatten().flatten())
        .filter(|e| e.path().extension().is_some_and(|x| x == extension))
        .count()
}

/// Words picked by a fixed generator, as a zstd frame of raw blocks with an 8 MiB window: enough of them
/// that the level and the window both decide the bytes a refit writes.
fn fixed_wide_archive() -> Vec<u8> {
    const WORDS: [&[u8]; 8] = [
        b"kerb ",
        b"apex ",
        b"gravel ",
        b"barrier ",
        b"asphalt ",
        b"marshal ",
        b"pit ",
        b"grid ",
    ];
    let mut state = 1u32;
    let mut data = Vec::new();
    while data.len() < 3 << 20 {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        data.extend_from_slice(WORDS[(state >> 29) as usize]);
    }
    let mut raw = vec![0x28, 0xb5, 0x2f, 0xfd, 0, 0x68];
    let blocks = data.chunks(128 << 10).count();
    for (at, block) in data.chunks(128 << 10).enumerate() {
        let head = (block.len() as u32) << 3 | u32::from(at + 1 == blocks);
        raw.extend_from_slice(&head.to_le_bytes()[..3]);
        raw.extend_from_slice(block);
    }
    archive(Fragment::new(*b"mesh", data.len() as u64, 0, ZSTD, raw))
}

#[test]
fn the_key_holds_the_file_and_the_refit_and_nothing_of_the_launcher() {
    assert_eq!(
        frames_key("id", "mod.ring: tracks/ring.ERP"),
        "6402f2980d5db492aac50b6c98e71f27fb99545f718b5123bbea110b66c50966"
    );
}

/// A kept refit outlives launcher updates, so other bytes from the same archive need another
/// `REFIT_VERSION`: raise it and pin both again.
#[test]
fn a_refit_writes_the_bytes_its_version_stands_for() {
    let rig = Rig::new("golden");
    let src = rig.root.join("addon/fixed.erp");
    std::fs::write(&src, fixed_wide_archive()).unwrap();
    let mut built = rig.built(1, &src);
    fit_frames(&mut built, &rig.cache(), true, &nothing, &|| Ok(())).unwrap();
    let out = std::fs::read(&built.plan.added["tracks/ring.ERP"]).unwrap();
    let written = crate::game_folder::baseline::hex(&<sha2::Sha256 as sha2::Digest>::digest(&out));
    assert_eq!(
        (swofty_formats::erp::REFIT_VERSION, written.as_str()),
        (
            1,
            "4651d5d9ed42d3c2354cd3ba18cf91bf3e0174c7c176ff08ae4eba4cc46dc7e1"
        )
    );
}

/// A frame of one raw block behind the header `head`, the part after the magic.
fn headed_frame(head: &[u8]) -> Vec<u8> {
    let mut raw = vec![0x28, 0xb5, 0x2f, 0xfd];
    raw.extend_from_slice(head);
    raw.extend_from_slice(&[0x19, 0, 0, b'a', b'b', b'c']);
    raw
}

/// What counts as nothing to pack is kept like a refit is, so a change of it needs another
/// `REFIT_VERSION` too. The limit is a reach of 1 MiB, told by a window or by a content size.
#[test]
fn a_frame_is_packed_again_only_past_the_reach_its_version_stands_for() {
    let rig = Rig::new("reach");
    let sized = |size: u32| [&[0xa0][..], &size.to_le_bytes()].concat();
    let zstd = |head: &[u8]| Fragment::new(*b"mesh", 3, 0, ZSTD, headed_frame(head));
    let found: Vec<bool> = [
        Fragment::new(*b"mesh", 3, 0, STORED, b"abc".to_vec()),
        zstd(&[0, 0x50]),
        zstd(&[0, 0x51]),
        zstd(&sized(1 << 20)),
        zstd(&sized((1 << 20) + 1)),
    ]
    .into_iter()
    .enumerate()
    .map(|(at, fragment)| {
        let src = rig.root.join(format!("addon/{at}.erp"));
        std::fs::write(&src, archive(fragment)).unwrap();
        ErpFile::open(&src).unwrap().needs_refit().unwrap()
    })
    .collect();
    assert_eq!(
        (swofty_formats::erp::REFIT_VERSION, found),
        (1, vec![false, false, true, false, true])
    );
}

#[test]
fn a_small_file_replaced_with_its_size_and_write_time_kept_is_packed_again() {
    let rig = Rig::new("replaced");
    let src = rig.root.join("addon/car.erp");
    let placed: Vec<Vec<u8>> = [b"kerb ".repeat(900), b"apex ".repeat(900)]
        .iter()
        .enumerate()
        .map(|(n, data)| {
            let written = std::fs::metadata(&src).and_then(|m| m.modified()).ok();
            let fragment = Fragment::new(*b"mesh", data.len() as u64, 0, ZSTD, wide_frame(data));
            std::fs::write(&src, archive(fragment)).unwrap();
            if let Some(written) = written {
                let file = std::fs::File::options().write(true).open(&src).unwrap();
                file.set_modified(written).unwrap();
            }
            let mut built = rig.built(n, &src);
            fit_frames(&mut built, &rig.cache(), true, &nothing, &|| Ok(())).unwrap();
            std::fs::read(&built.plan.added["tracks/ring.ERP"]).unwrap()
        })
        .collect();
    assert_ne!(placed[0], placed[1]);
}

/// Writes an archive with a wide frame of `data` over the start of the file at `path`, made `len` bytes long,
/// and puts its write time back when it had one.
fn replace_keeping_size_and_time(path: &Path, data: &[u8], len: u64) {
    use std::io::Write;
    let written = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let fragment = Fragment::new(*b"mesh", data.len() as u64, 0, ZSTD, wide_frame(data));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut file = std::fs::File::create(path).unwrap();
    file.write_all(&archive(fragment)).unwrap();
    file.set_len(len).unwrap();
    if let Some(written) = written {
        file.set_modified(written).unwrap();
    }
}

#[test]
fn a_hook_written_file_is_known_by_its_data_up_to_64_mib() {
    let rig = Rig::new("hook");
    let mut builds = 0;
    for (folder, large_by_data) in [
        (rig.root.join("addon-data/t.a"), false),
        (rig.cache().join("addons/t.a"), true),
    ] {
        for (len, by_data) in [(64 << 20, true), ((64 << 20) + 1, large_by_data)] {
            let src = folder.join(format!("{len}.erp"));
            let placed: Vec<Vec<u8>> = [b"kerb ".repeat(900), b"apex ".repeat(900)]
                .iter()
                .map(|data| {
                    replace_keeping_size_and_time(&src, data, len);
                    builds += 1;
                    let mut built = rig.built(builds, &src);
                    fit_frames(&mut built, &rig.cache(), true, &nothing, &|| Ok(())).unwrap();
                    std::fs::read(&built.plan.added["tracks/ring.ERP"]).unwrap()
                })
                .collect();
            assert_eq!(placed[0] != placed[1], by_data, "{}", src.display());
        }
    }
}

/// The launcher and hooks write files in their cache folders again on every build, the same bytes or not.
#[test]
fn a_large_cache_file_written_again_with_the_same_bytes_takes_the_kept_refit() {
    let rig = Rig::new("rewritten");
    let src = rig.cache().join("addons/t.a/hud.erp");
    for (n, used) in [(1, 0), (2, 1)] {
        replace_keeping_size_and_time(&src, &b"kerb ".repeat(900), (64 << 20) + 1);
        let file = std::fs::File::options().write(true).open(&src).unwrap();
        file.set_modified(std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(n * 1000))
            .unwrap();
        let mut built = rig.built(n as usize, &src);
        fit_frames(&mut built, &rig.cache(), true, &nothing, &|| Ok(())).unwrap();
        assert_ne!(built.plan.added["tracks/ring.ERP"], src);
        assert_eq!(entries(&rig, "used"), used);
    }
}

/// The digests of files read before that the archive cache of `rig` holds.
fn digests_kept(rig: &Rig) -> Vec<PathBuf> {
    let dir = rig.cache().join(crate::cache::ARCHIVES_DIR);
    let subs = std::fs::read_dir(dir).unwrap().flatten();
    subs.flat_map(|sub| std::fs::read_dir(sub.path()).into_iter().flatten().flatten())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .filter(|p| std::fs::metadata(p).unwrap().len() == 64)
        .collect()
}

#[test]
fn a_cache_file_that_stays_is_read_once_until_it_is_written_again() {
    let rig = Rig::new("read-once");
    let src = rig.cache().join("vp-tables/ring/stamp/ring.erp");
    let len = 1 << 20;
    replace_keeping_size_and_time(&src, &b"kerb ".repeat(900), len);
    let build = |n: usize| {
        let mut built = rig.built(n, &src);
        fit_frames(&mut built, &rig.cache(), true, &nothing, &|| Ok(())).unwrap();
        std::fs::read(&built.plan.added["tracks/ring.ERP"]).unwrap()
    };
    let first = build(1);
    assert!(digests_kept(&rig).is_empty(), "written a moment ago");
    std::thread::sleep(crate::build::digests::SETTLED + std::time::Duration::from_millis(200));
    assert_eq!(build(2), first);
    let kept = digests_kept(&rig);
    assert_eq!((kept.len(), rig.kept().len()), (1, 1));

    // Another digest in the record shows that a build goes by it: it takes the file for one it has no refit of.
    let digest = std::fs::read(&kept[0]).unwrap();
    std::fs::write(&kept[0], "0".repeat(64)).unwrap();
    assert_eq!(build(3), first);
    assert_eq!(rig.kept().len(), 2, "the file is not read");
    for torn in [&digest[..10], &[]] {
        std::fs::write(&kept[0], torn).unwrap();
        assert_eq!(build(4), first);
        assert_eq!(
            std::fs::read(&kept[0]).unwrap(),
            digest,
            "a torn record is made again"
        );
    }

    replace_keeping_size_and_time(&src, &b"apex ".repeat(900), len);
    assert_ne!(build(5), first, "written in place, its size and write time kept");
}

/// Every build links its archives again, which moves their change time, so that can't tell one from another.
#[test]
fn an_archive_linked_from_the_cache_is_read_by_one_build_and_no_later_one() {
    let rig = Rig::new("linked");
    let made = rig.cache().join("made.erp");
    std::fs::create_dir_all(rig.cache()).unwrap();
    std::fs::write(&made, &rig.wide).unwrap();
    let archives = rig.cache().join(crate::cache::ARCHIVES_DIR);
    let entry = ArchiveEntry::at(&archives, "abcdef");
    assert!(entry.keep(&made));
    let build = |n: usize, after: &dyn Fn(&Path)| {
        let src = rig.cache().join(format!("overlay/p/build{n}/ring.erp"));
        std::fs::create_dir_all(src.parent().unwrap()).unwrap();
        let linked = entry.link(&src).unwrap();
        after(&src);
        let mut built = rig.built(n, &src);
        built.linked.insert(src, linked);
        fit_frames(&mut built, &rig.cache(), true, &nothing, &|| Ok(())).unwrap();
        std::fs::read(&built.plan.added["tracks/ring.ERP"]).unwrap()
    };
    let first = build(1, &|_| ());
    let kept = digests_kept(&rig);
    assert_eq!((kept.len(), rig.kept().len()), (1, 2));
    assert_eq!(build(2, &|_| ()), first);
    assert_eq!((digests_kept(&rig).len(), rig.kept().len()), (1, 2));

    // Another digest in the record shows that a build goes by it: it takes the archive for one it has no refit of.
    let digest = std::fs::read(&kept[0]).unwrap();
    std::fs::write(&kept[0], "0".repeat(64)).unwrap();
    assert_eq!(build(3, &|_| ()), first);
    assert_eq!(rig.kept().len(), 3, "the archive is not read");

    // A later step of the build writes another archive in its place, of the same size and write time.
    let other = archive(Fragment::new(
        *b"mesh",
        rig.data.len() as u64,
        0,
        ZSTD,
        wide_frame(&b"track mash ".repeat(900)),
    ));
    let replace = |src: &Path| {
        let was = std::fs::metadata(src).unwrap().modified().unwrap();
        std::fs::remove_file(src).unwrap();
        std::fs::write(src, &other).unwrap();
        let file = std::fs::File::options().write(true).open(src).unwrap();
        file.set_modified(was).unwrap();
    };
    std::fs::write(&kept[0], &digest).unwrap();
    assert_ne!(
        build(4, &replace),
        first,
        "it is read, not taken for the linked one"
    );
    assert_eq!(build(5, &|_| ()), first);
}

#[test]
fn a_later_build_takes_nothing_to_pack_from_the_cache() {
    let rig = Rig::new("nothing");
    let plain = archive(Fragment::new(*b"mesh", 3, 0, STORED, b"abc".to_vec()));
    let addon = rig.root.join("addon/car.erp");
    std::fs::write(&addon, &plain).unwrap();
    let made = rig.cache().join("maps/ring/car.erp");
    std::fs::create_dir_all(made.parent().unwrap()).unwrap();
    std::fs::write(&made, &plain).unwrap();
    for src in [&addon, &made] {
        let before = (entries(&rig, "json"), entries(&rig, "used"));
        for (n, used) in [(1, 0), (2, 1)] {
            let mut built = rig.built(n, src);
            fit_frames(&mut built, &rig.cache(), true, &nothing, &|| Ok(())).unwrap();
            assert_eq!(&built.plan.added["tracks/ring.ERP"], src);
            assert_eq!(entries(&rig, "json"), before.0 + 1, "{}", src.display());
            assert_eq!(entries(&rig, "used"), before.1 + used, "{}", src.display());
        }
    }
}

#[test]
fn a_later_build_links_the_kept_refit() {
    let rig = Rig::new("linked");
    for (n, used) in [(1, 0), (2, 1)] {
        let mut built = rig.built(n, &rig.track);
        fit_frames(&mut built, &rig.cache(), true, &nothing, &|| Ok(())).unwrap();
        assert_eq!(entries(&rig, "used"), used);
        assert_eq!(entries(&rig, "frames"), 1, "kept for the age of frames");
    }
}

#[test]
fn a_result_with_a_frame_kept_as_it_is_is_not_reused() {
    let rig = Rig::new("partly");
    let short = archive(Fragment::new(*b"mesh", 4, 0, ZSTD, wide_frame(b"abc")));
    let src = rig.root.join("addon/short.erp");
    std::fs::write(&src, short).unwrap();
    let mut built = rig.built(1, &src);
    fit_frames(&mut built, &rig.cache(), true, &nothing, &|| Ok(())).unwrap();
    assert!(built.lines[0].contains("kept as it is"), "{:?}", built.lines);
    assert_eq!(entries(&rig, "json"), 0);
}

/// A plan of many archives of different sizes: ones to pack, ones with nothing to pack and broken ones.
fn many(rig: &Rig, n: usize) -> Built {
    let mut built = rig.built(n, &rig.track);
    for at in 0..24 {
        let data = format!("kerb {at} ").repeat(200 + 997 * (at % 5));
        let bytes = match at % 4 {
            3 => b"no archive".to_vec(),
            2 => archive(Fragment::new(*b"mesh", 3, 0, STORED, b"abc".to_vec())),
            _ => archive(Fragment::new(
                *b"mesh",
                data.len() as u64,
                0,
                ZSTD,
                wide_frame(data.as_bytes()),
            )),
        };
        let src = rig.root.join(format!("addon/{at:02}.erp"));
        std::fs::write(&src, bytes).unwrap();
        built.plan.added.insert(format!("tracks/{at:02}.erp"), src);
    }
    built
}

#[test]
fn archives_refitted_side_by_side_come_out_as_one_at_a_time_in_the_plans_order() {
    for seekless in [false, true] {
        side_by_side_as_alone(seekless);
    }
}

fn side(seekless: bool) -> Option<Side> {
    Some(Side {
        seekless,
        ..Side::default()
    })
}

fn side_by_side_as_alone(seekless: bool) {
    let together = Rig::new(&format!("together-{seekless}"));
    let mut built = many(&together, 1);
    let plan = built.plan.added.clone();
    fit_frames_as(
        &mut built,
        &together.cache(),
        true,
        side(seekless),
        &nothing,
        &|| Ok(()),
    )
    .unwrap();

    let alone = Rig::new(&format!("alone-{seekless}"));
    let mut lines = Vec::new();
    for (rel, src) in &plan {
        let mut one = alone.built(1, &alone.track);
        one.plan.added.clear();
        one.plan.added.insert(rel.clone(), src.clone());
        fit_frames(&mut one, &alone.cache(), true, &nothing, &|| Ok(())).unwrap();
        assert_eq!(
            std::fs::read(&one.plan.added[rel]).unwrap(),
            std::fs::read(&built.plan.added[rel]).unwrap(),
            "{rel}"
        );
        lines.extend(one.lines);
    }
    let shape = |lines: &[String]| {
        lines
            .iter()
            .map(|l| l.split(": ").take(3).collect::<Vec<_>>().join(": "))
            .collect::<Vec<_>>()
    };
    assert_eq!(shape(&built.lines), shape(&lines));
}

#[test]
fn a_path_both_replaced_and_added_is_written_to_two_files() {
    let rig = Rig::new("both");
    let other = rig.root.join("addon/other.erp");
    let data = b"pit wall ".repeat(900);
    let fragment = Fragment::new(*b"mesh", data.len() as u64, 0, ZSTD, wide_frame(&data));
    std::fs::write(&other, archive(fragment)).unwrap();
    let mut built = rig.built(1, &rig.track);
    built.plan.data.insert("tracks/RING.erp".into(), other);
    fit_frames(&mut built, &rig.cache(), true, &nothing, &|| Ok(())).unwrap();
    let held = |path: &Path| {
        let file = ErpFile::open(path).unwrap();
        let res = file.load(&file.erp.resources[0]).unwrap();
        res.fragments[0].data().unwrap()
    };
    assert_ne!(
        built.plan.data["tracks/RING.erp"],
        built.plan.added["tracks/ring.ERP"]
    );
    assert_eq!(held(&built.plan.data["tracks/RING.erp"]), data);
    assert_eq!(held(&built.plan.added["tracks/ring.ERP"]), rig.data);
}

#[test]
fn a_cancel_among_many_archives_stops_the_build_and_leaves_no_half_written_one() {
    for seekless in [false, true] {
        cancel_among_many(seekless);
    }
}

fn cancel_among_many(seekless: bool) {
    let rig = Rig::new(&format!("cancel-many-{seekless}"));
    let mut built = many(&rig, 1);
    let asked = std::cell::Cell::new(0);
    let stop = || {
        asked.set(asked.get() + 1);
        match asked.get() > 7 {
            true => Err(Error::Other("stopped".into())),
            false => Ok(()),
        }
    };
    let plan = built.plan.added.clone();
    let done = fit_frames_as(&mut built, &rig.cache(), true, side(seekless), &nothing, &stop);
    assert!(matches!(done, Err(Error::Other(e)) if e == "stopped"));
    assert_eq!(asked.get(), 8, "asked no more once cancelled");
    assert_eq!(built.plan.added, plan);
    let halves = std::fs::read_dir(built.overlay.join("frames/tracks"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "tmp"))
        .count();
    assert_eq!(halves, 0);
}

#[test]
fn a_second_large_archive_waits_for_the_first_and_a_small_one_does_not() {
    let budget = Budget::default();
    let large = budget.take(u64::MAX);
    drop(budget.take(1 << 20));
    let (entered, enters) = std::sync::mpsc::channel();
    std::thread::scope(|s| {
        s.spawn(|| {
            let _second = budget.take(u64::MAX);
            entered.send(()).unwrap();
        });
        assert!(
            enters
                .recv_timeout(std::time::Duration::from_millis(100))
                .is_err()
        );
        drop(large);
        enters.recv().unwrap();
    });
}

#[test]
fn on_a_drive_that_does_not_seek_a_kept_refit_is_taken_without_waiting_for_room() {
    let rig = Rig::new("no-room");
    fit_frames(
        &mut rig.built(1, &rig.track),
        &rig.cache(),
        true,
        &nothing,
        &|| Ok(()),
    )
    .unwrap();
    let full = Side {
        seekless: true,
        ..Side::default()
    };
    // Nothing gives this room back, so an archive that asked for some would wait forever.
    std::mem::forget((full.budget.take(u64::MAX), full.budget.take(32 << 20)));
    let mut later = rig.built(2, &rig.track);
    fit_frames_as(&mut later, &rig.cache(), true, Some(full), &nothing, &|| Ok(())).unwrap();
    assert!(later.plan.added["tracks/ring.ERP"].starts_with(&later.overlay));
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn a_refit_the_last_build_places_is_kept_past_the_cap() {
    let rig = Rig::new("past-the-cap");
    let archives = rig.cache().join(crate::cache::ARCHIVES_DIR);
    let week = std::time::Duration::from_secs(7 * 24 * 3600);
    let build = |n: usize| {
        let mut built = rig.built(n, &rig.track);
        fit_frames(&mut built, &rig.cache(), true, &nothing, &|| Ok(())).unwrap();
        built
    };
    let first = build(1);
    crate::cache::prune_archives(&archives, week, week, 0);
    assert_eq!(rig.kept().len(), 1);
    let kept = std::fs::metadata(&rig.kept()[0]).unwrap().modified().unwrap();
    std::fs::remove_dir_all(&first.overlay).unwrap();
    let second = build(2);
    let placed = std::fs::metadata(&second.plan.added["tracks/ring.ERP"]).unwrap();
    assert_eq!(placed.modified().unwrap(), kept, "linked, not packed again");

    std::fs::remove_dir_all(&second.overlay).unwrap();
    crate::cache::prune_archives(&archives, week, week, 0);
    assert!(rig.kept().is_empty(), "no build places it any more");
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
    let tmp = built
        .overlay
        .join(format!("frames/tracks/ring.erp.{}.tmp", std::process::id()));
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

/// The `refits`, every one read ahead, a file written a moment ago too.
fn all_read(rig: &Rig, refits: &[PathBuf]) -> Ahead {
    let mut ahead = Ahead::on(&rig.cache(), refits, 2, std::time::Duration::ZERO);
    ahead.finish();
    ahead
}

#[test]
fn a_refit_read_ahead_is_linked_unless_it_changed_since() {
    let rig = Rig::new("ahead");
    let build = |n: usize, ahead: &Ahead| {
        let mut built = rig.built(n, &rig.track);
        let refits = fit_frames_ahead(&mut built, &rig.cache(), true, None, ahead, &nothing, &|| Ok(()));
        let placed = built.plan.added["tracks/ring.ERP"].clone();
        assert_ne!(placed, rig.track);
        (refits.unwrap().refits, placed)
    };
    let (refits, first) = build(1, &Ahead::default());
    assert_eq!(refits.len(), 1);
    let good = std::fs::read(&first).unwrap();
    let kept = rig.kept().remove(0);

    let ahead = all_read(&rig, &refits);
    assert!(ahead.sum(&kept).is_some());
    let (again, second) = build(2, &ahead);
    assert_eq!(again, refits);
    assert_eq!(
        crate::platform::disk::file_id(&second),
        crate::platform::disk::file_id(&kept)
    );
    assert!(crate::platform::disk::file_id(&kept).is_some());

    // The change shows in no size and no write time, as one through a link in the game folder may not.
    let ahead = all_read(&rig, &refits);
    std::thread::sleep(std::time::Duration::from_millis(50));
    crate::cache::archive_entry::change_a_byte_in_place(&kept);
    assert!(ahead.sum(&kept).is_none());
    let (_, third) = build(3, &ahead);
    assert_eq!(std::fs::read(&third).unwrap(), good, "made again");

    // One already changed when it is read has another checksum than it was kept with.
    let kept = rig.kept().remove(0);
    crate::cache::archive_entry::change_a_byte_in_place(&kept);
    let ahead = all_read(&rig, &refits);
    assert!(ahead.sum(&kept).is_some());
    let (_, fourth) = build(4, &ahead);
    assert_eq!(std::fs::read(&fourth).unwrap(), good, "made again");
}

#[test]
fn only_a_settled_refit_on_the_list_is_read_ahead() {
    let rig = Rig::new("ahead-unsettled");
    let mut built = rig.built(1, &rig.track);
    let placed = fit_frames_ahead(
        &mut built,
        &rig.cache(),
        true,
        None,
        &Ahead::default(),
        &nothing,
        &|| Ok(()),
    )
    .unwrap();
    let kept = rig.kept().remove(0);
    let an_hour = std::time::Duration::from_secs(3600);
    let mut ahead = Ahead::on(&rig.cache(), &placed.refits, 1, an_hour);
    ahead.finish();
    assert!(ahead.sum(&kept).is_none(), "written within the hour");

    let from_root = kept.strip_prefix(&rig.root).unwrap();
    let odd = [
        PathBuf::new(),
        kept.clone(),
        Path::new("..").join(from_root),
        "archives/ab/none.erp".into(),
    ];
    assert!(all_read(&rig, &odd).sum(&kept).is_none());
    assert!(Ahead::default().sum(&kept).is_none());
}

#[test]
fn a_build_that_ends_early_stops_reading_ahead() {
    let rig = Rig::new("ahead-stop");
    let archives = rig.cache().join(crate::cache::ARCHIVES_DIR);
    std::fs::create_dir_all(&archives).unwrap();
    let refits: Vec<PathBuf> = (0..400).map(|n| format!("archives/{n}.erp").into()).collect();
    for refit in &refits {
        std::fs::write(rig.cache().join(refit), vec![7; 1 << 20]).unwrap();
    }
    let ahead = Ahead::on(&rig.cache(), &refits, 1, std::time::Duration::ZERO);
    ahead.enough();
    drop(ahead);
    // Nothing holds the files once it is dropped.
    std::fs::remove_dir_all(&archives).unwrap();
}

#[test]
fn a_placed_track_keeps_its_refit_alone_until_that_changes() {
    let rig = Rig::new("one-copy");
    let dir = rig.cache().join("maps/ring/stamp");
    let src = dir.join("tracks/ring.erp");
    std::fs::create_dir_all(src.parent().unwrap()).unwrap();
    std::fs::write(&src, &rig.wide).unwrap();
    let build = |n: usize, ahead: &Ahead| {
        let mut built = rig.built(n, &src);
        let placed = fit_frames_ahead(&mut built, &rig.cache(), true, None, ahead, &nothing, &|| Ok(()));
        assert_eq!(built.plan.added["tracks/ring.ERP"], src);
        assert!(!built.overlay.join("frames/tracks/ring.ERP").exists());
        (placed.unwrap(), built.lines)
    };
    let (first, lines) = build(1, &Ahead::default());
    assert_eq!(first.refits, [Path::new("maps/ring/stamp/tracks/ring.erp")]);
    assert!(first.damaged.is_empty());
    assert_eq!(lines.len(), 1, "{lines:?}");
    let file = ErpFile::open(&src).unwrap();
    assert!(!file.needs_refit().unwrap());
    let mesh = file.load(&file.erp.resources[0]).unwrap();
    assert_eq!(mesh.fragments[0].data().unwrap(), rig.data);
    drop(file);
    let same = crate::platform::disk::file_id(&src);
    assert!(same.is_some());
    assert_eq!(same, crate::platform::disk::file_id(&rig.kept()[0]));

    // It doesn't need the archive cache any more.
    std::fs::remove_dir_all(rig.cache().join(crate::cache::ARCHIVES_DIR)).unwrap();
    let ahead = all_read(&rig, &first.refits);
    assert!(ahead.sum(&src).is_some());
    for ahead in [&ahead, &Ahead::default()] {
        let (again, lines) = build(2, ahead);
        assert_eq!((again, lines), (first.clone(), vec![]));
    }

    // One a launcher with another refit made, and one whose record can't be read.
    let sum = src.with_extension("sum");
    let record = std::fs::read_to_string(&sum).unwrap();
    let older = record.replace(&refit_stamp(), "refit 0");
    assert_ne!(older, record);
    for other in [older.as_str(), "torn"] {
        std::fs::write(&sum, other).unwrap();
        let (left, _) = build(3, &ahead);
        assert_eq!(
            (left.refits, left.damaged),
            (vec![], vec![dir.clone()]),
            "{other}"
        );
    }
    std::fs::write(&sum, &record).unwrap();
    assert_eq!(build(3, &ahead).0, first);

    std::thread::sleep(std::time::Duration::from_millis(50));
    crate::cache::archive_entry::change_a_byte_in_place(&src);
    let (changed, _) = build(4, &ahead);
    assert_eq!((changed.refits, changed.damaged), (vec![], vec![dir]));
}

#[test]
fn a_placed_track_with_a_frame_kept_as_it_is_stays_beside_its_refit() {
    let rig = Rig::new("one-copy-partly");
    let src = rig.cache().join("maps/ring/stamp/ring.erp");
    std::fs::create_dir_all(src.parent().unwrap()).unwrap();
    let short = archive(Fragment::new(*b"mesh", 4, 0, ZSTD, wide_frame(b"abc")));
    std::fs::write(&src, &short).unwrap();
    let mut built = rig.built(1, &src);
    fit_frames(&mut built, &rig.cache(), true, &nothing, &|| Ok(())).unwrap();
    assert_eq!(std::fs::read(&src).unwrap(), short);
    assert!(!src.with_extension("sum").exists());
}

#[test]
fn a_build_places_a_track_again_whose_one_archive_changed() {
    use super::tracks::{add_track, tracks_in_groups};

    let (root, _pin, game, store) = tracks_in_groups("one-copy");
    add_track(&store, &root, "ring", &[], 0);
    let shipped = store.addons_dir().join("mod.ring/track/ring.erp");
    let mut erp = Erp::parse(&std::fs::read(&shipped).unwrap()).unwrap();
    let data = b"track mesh ".repeat(900);
    erp.resources.push(Resource {
        name: "eaid://environment_package/tracks/ring/wep/mesh.wep".into(),
        fragments: vec![Fragment::new(
            *b"temp",
            data.len() as u64,
            0x10,
            ZSTD,
            wide_frame(&data),
        )],
        ..erp.resources[0].clone()
    });
    std::fs::write(&shipped, erp.to_bytes().unwrap()).unwrap();

    let rel = crate::activation::place::track_file("ring");
    let maps = store.root.join("cache").join(crate::cache::MAPS_DIR);
    let build = || {
        // The build before isn't reused.
        std::fs::remove_dir_all(store.root.join("cache/overlay")).ok();
        let built = build(&store, "default", &game).unwrap();
        let src = built.plan.added[&rel].clone();
        assert!(src.starts_with(&maps), "{}", src.display());
        assert!(!ErpFile::open(&src).unwrap().needs_refit().unwrap());
        let bytes = std::fs::read(&src).unwrap();
        (src, bytes, built.lines)
    };
    let (src, good, _) = build();
    let (again, bytes, _) = build();
    assert!(again == src && bytes == good);

    let placed_again = || {
        let (healed, bytes, lines) = build();
        assert!(healed == src && bytes == good);
        let packed = |l: &&String| l.contains("zstd frame(s) packed again");
        assert_eq!(lines.iter().filter(packed).count(), 1, "{lines:?}");
    };
    crate::cache::archive_entry::change_a_byte_in_place(&src);
    assert!(std::fs::read(&src).unwrap() != good);
    placed_again();

    // A launcher with another refit put the one there.
    let sum = src.with_extension("sum");
    let record = std::fs::read_to_string(&sum).unwrap();
    std::fs::write(&sum, record.replace(&refit_stamp(), "refit 0")).unwrap();
    placed_again();
    assert_eq!(std::fs::read_to_string(&sum).unwrap(), record);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_placed_refit_is_not_read_again_until_its_times_move() {
    use crate::build::digests::times_of;
    use crate::cache::archive_entry::{change_a_byte_in_place, mark_seen, seen};

    let rig = Rig::new("seen");
    let dir = rig.cache().join("maps/ring/stamp");
    let src = dir.join("ring.erp");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(&src, &rig.wide).unwrap();
    let build = |n: usize| {
        let mut built = rig.built(n, &src);
        let ahead = Ahead::default();
        fit_frames_ahead(&mut built, &rig.cache(), true, None, &ahead, &nothing, &|| Ok(())).unwrap()
    };
    let intact = build(1);
    assert!(intact.damaged.is_empty());
    assert_eq!(build(2), intact);
    assert!(seen(&src).is_none(), "written a moment ago");

    mark_seen(&src, times_of(&src).unwrap());
    let sum = seen(&src);
    assert!(sum.is_some());
    assert_eq!(build(3), intact);
    assert_eq!(
        all_read(&rig, &intact.refits).sum(&src),
        None,
        "nothing to read ahead"
    );

    // The change shows in no size and no write time.
    std::thread::sleep(std::time::Duration::from_millis(50));
    let before = times_of(&src).unwrap();
    change_a_byte_in_place(&src);
    assert!(seen(&src).is_none());
    mark_seen(&src, before);
    assert!(seen(&src).is_none(), "it changed while it was read");
    let changed = build(4);
    assert_eq!((changed.refits, &changed.damaged), (vec![], &vec![dir.clone()]));

    // With the times of the changed one on record it is not read, which is what saves the time.
    mark_seen(&src, times_of(&src).unwrap());
    assert_eq!(seen(&src), sum);
    assert_eq!(build(5), intact);

    // Zeros a power loss leaves are found all the same.
    crate::durable::tests::zero_in_place(&src, 0);
    mark_seen(&src, times_of(&src).unwrap());
    assert_eq!(build(6).damaged, [dir]);
}
