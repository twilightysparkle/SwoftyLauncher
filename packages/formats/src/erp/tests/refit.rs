use super::*;

use crate::erp::refit::reach;

/// Data that packs to about a third, `n` bytes of it.
fn noisy(n: usize) -> Vec<u8> {
    let mut seed = n as u64 | 1;
    (0..n)
        .map(|i| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            match i % 4 {
                0 => (seed >> 56) as u8,
                _ => b"track__"[i % 7],
            }
        })
        .collect()
}

fn frame(data: &[u8], window_log: u32, sized: bool) -> Vec<u8> {
    let mut enc = zstd::Encoder::new(Vec::new(), 3).unwrap();
    enc.window_log(window_log).unwrap();
    enc.include_contentsize(sized).unwrap();
    if sized {
        enc.set_pledged_src_size(Some(data.len() as u64)).unwrap();
    }
    std::io::Write::write_all(&mut enc, data).unwrap();
    enc.finish().unwrap()
}

fn archive(frames: &[(&str, u8, u64, Vec<u8>)]) -> Erp {
    let mut erp = sample();
    let like = erp.resources[0].clone();
    for (name, compression, size, raw) in frames {
        let mut res = like.clone();
        res.name = format!("eaid://track/{name}");
        res.fragments = vec![
            Fragment::new(*b"mesh", *size, 7, *compression, raw.clone()),
            Fragment::new(*b"syst", 3, 0, STORED, b"abc".to_vec()),
        ];
        res.hash = [9; 16];
        erp.resources.push(res);
    }
    erp
}

fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("swofty-refit-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn temp(dst: &std::path::Path) -> std::path::PathBuf {
    dst.with_extension(format!("erp.{}.tmp", std::process::id()))
}

#[test]
fn a_frame_reaches_back_its_window_or_its_whole_content() {
    let data = noisy(3 << 20);
    for (log, sized, want) in [
        (23, false, 8 << 20),
        (21, false, 2 << 20),
        (20, false, 1 << 20),
        (23, true, 3 << 20),
        (21, true, 2 << 20),
        (20, true, 1 << 20),
    ] {
        assert_eq!(
            reach(&frame(&data, log, sized)),
            Some(want),
            "2^{log}, sized {sized}"
        );
    }
    assert_eq!(reach(&frame(&noisy(300), 23, true)), Some(300));
    assert_eq!(reach(b"abc"), None);
    assert_eq!(reach(&ZSTD_MAGIC), None);
    assert_eq!(
        reach(&[0x28, 0xb5, 0x2f, 0xfd, 0x80, 0x68, 1]),
        None,
        "cut inside its size"
    );
    assert_eq!(
        reach(&[0x28, 0xb5, 0x2f, 0xfd, 0x01, 0x68, 5]),
        None,
        "needs a dictionary"
    );
}

#[test]
fn only_frames_past_the_window_are_packed_again_and_all_data_stays() {
    let dir = folder("mixed");
    let data = noisy(3 << 20);
    let size = data.len() as u64;
    let small = noisy(70 << 10);
    let erp_in = archive(&[
        ("w8", ZSTD, size, frame(&data, 23, false)),
        ("w8-sized", ZSTD, size, frame(&data, 23, true)),
        ("w2", 0x10, size, frame(&data, 21, false)),
        ("w8-small", ZSTD, small.len() as u64, frame(&small, 23, false)),
        (
            "w8-small-sized",
            ZSTD,
            small.len() as u64,
            frame(&small, 23, true),
        ),
        ("w1", ZSTD, size, frame(&data, 20, false)),
        ("w1-sized", ZSTD, size, frame(&data, 20, true)),
    ])
    .to_bytes()
    .unwrap();
    let (src, dst) = (dir.join("track.erp"), dir.join("fit.erp"));
    std::fs::write(&src, &erp_in).unwrap();
    let did = ErpFile::open(&src)
        .unwrap()
        .refit(&dst, &mut |_, _| true)
        .unwrap();
    assert_eq!(
        did,
        Refit {
            fitted: 4,
            kept: vec![]
        }
    );
    assert_eq!(std::fs::read(&src).unwrap(), erp_in, "the source stays as it is");

    let (old, new) = (
        Erp::parse(&erp_in).unwrap(),
        Erp::parse(&std::fs::read(&dst).unwrap()).unwrap(),
    );
    assert_eq!(
        (old.header[..0x10].to_vec(), old.version),
        (new.header[..0x10].to_vec(), new.version)
    );
    assert_eq!(old.resources.len(), new.resources.len());
    for (a, b) in old.resources.iter().zip(&new.resources) {
        assert_eq!(
            (&a.name, a.kind, &a.unk, a.hash),
            (&b.name, b.kind, &b.unk, b.hash)
        );
        assert_eq!(a.fragments.len(), b.fragments.len());
        for (f, g) in a.fragments.iter().zip(&b.fragments) {
            assert_eq!(
                (f.name, f.size, f.flags, f.compression),
                (g.name, g.size, g.flags, g.compression)
            );
            assert_eq!(f.data().unwrap(), g.data().unwrap(), "{}", a.name);
            if g.is_zstd() {
                assert!(
                    reach(g.raw().unwrap()).unwrap() <= 1 << ZSTD_WINDOW_LOG,
                    "{}",
                    a.name
                );
            }
            let packed_again = f.is_zstd() && reach(f.raw().unwrap()).unwrap() > 1 << ZSTD_WINDOW_LOG;
            assert_eq!(f.raw() == g.raw(), !packed_again, "{}", a.name);
        }
    }

    let again = dir.join("again.erp");
    assert_eq!(
        ErpFile::open(&dst)
            .unwrap()
            .refit(&again, &mut |_, _| true)
            .unwrap(),
        Refit::default()
    );
    assert!(!again.exists(), "nothing to pack, nothing written");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_frame_that_cannot_be_packed_again_stays_and_is_named() {
    let dir = folder("kept");
    let data = noisy(3 << 20);
    let size = data.len() as u64;
    let mut cut = frame(&data, 23, false);
    cut.truncate(cut.len() / 2);
    let erp_in = archive(&[
        ("cut", ZSTD, size, cut),
        ("wrong-size", ZSTD, size - 1, frame(&data, 23, false)),
        ("good", ZSTD, size, frame(&data, 23, false)),
    ])
    .to_bytes()
    .unwrap();
    let (src, dst) = (dir.join("track.erp"), dir.join("fit.erp"));
    std::fs::write(&src, &erp_in).unwrap();
    let did = ErpFile::open(&src)
        .unwrap()
        .refit(&dst, &mut |_, _| true)
        .unwrap();
    assert_eq!((did.fitted, did.kept.len()), (1, 2));
    assert!(
        did.kept[0].starts_with("eaid://track/cut: fragment mesh: "),
        "{:?}",
        did.kept
    );
    assert!(
        did.kept[1].starts_with("eaid://track/wrong-size: fragment mesh: "),
        "{:?}",
        did.kept
    );
    let (old, new) = (
        Erp::parse(&erp_in).unwrap(),
        Erp::parse(&std::fs::read(&dst).unwrap()).unwrap(),
    );
    for i in [1, 2] {
        assert_eq!(
            old.resources[i].fragments[0].raw(),
            new.resources[i].fragments[0].raw()
        );
    }
    assert_eq!(new.resources[3].fragments[0].data().unwrap(), data);

    let bad = archive(&[("wrong-size", ZSTD, size - 1, frame(&data, 23, false))])
        .to_bytes()
        .unwrap();
    let (src, dst) = (dir.join("bad.erp"), dir.join("bad-fit.erp"));
    std::fs::write(&src, bad).unwrap();
    let did = ErpFile::open(&src)
        .unwrap()
        .refit(&dst, &mut |_, _| true)
        .unwrap();
    assert_eq!((did.fitted, did.kept.len()), (0, 1));
    assert!(!dst.exists() && !temp(&dst).exists());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_refit_that_is_stopped_or_cannot_write_leaves_no_file() {
    let dir = folder("stopped");
    let data = noisy(3 << 20);
    let size = data.len() as u64;
    let bytes = archive(&[("w8", ZSTD, size, frame(&data, 23, false))])
        .to_bytes()
        .unwrap();
    let (src, dst) = (dir.join("track.erp"), dir.join("fit.erp"));
    std::fs::write(&src, &bytes).unwrap();
    let file = ErpFile::open(&src).unwrap();
    assert!(file.needs_refit().unwrap());
    let mut told = Vec::new();
    let stopped = file.refit(&dst, &mut |done, of| {
        told.push((done, of));
        false
    });
    assert!(stopped.is_err());
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].0, 0);
    let tmp = temp(&dst);
    assert!(!dst.exists() && !tmp.exists());
    #[cfg(target_os = "linux")]
    {
        std::os::unix::fs::symlink("/dev/full", &tmp).unwrap();
        assert!(file.refit(&dst, &mut |_, _| true).is_err(), "the disk is full");
        assert!(!dst.exists() && std::fs::symlink_metadata(&tmp).is_err());
    }
    assert_eq!(std::fs::read(&src).unwrap(), bytes);
    std::fs::remove_dir_all(&dir).ok();
}
